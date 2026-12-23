//! Opens pictures in a second copy of TidyAI (`tidy --picture-worker`).
//!
//! Pictures come from anywhere, and a damaged one can crash or hang a decoder. In
//! a separate process that only costs one picture, not the app or a run halfway.

use super::{
    edit::{self, Details, Edit, Measure},
    faces::{self, Portrait},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Mutex,
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    time::Duration,
};

pub const FLAG: &str = "--picture-worker";
const TIME_LIMIT: Duration = Duration::from_secs(60);
/// Workers kept ready for the next picture.
const KEEP: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "job", rename_all = "snake_case")]
pub enum Job {
    /// A small JPG, in base64.
    Thumb {
        path: PathBuf,
        max: u32,
    },
    Size {
        path: PathBuf,
    },
    Measure {
        path: PathBuf,
    },
    Details {
        path: PathBuf,
    },
    Portrait {
        path: PathBuf,
    },
    SaveCopy {
        from: PathBuf,
        to: PathBuf,
        edit: Edit,
    },
    SavePdf {
        pages: Vec<PathBuf>,
        to: PathBuf,
    },
}

struct Worker {
    child: Child,
    jobs: ChildStdin,
    answers: Receiver<String>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static IDLE: Mutex<Vec<Worker>> = Mutex::new(Vec::new());

impl Worker {
    fn start() -> io::Result<Self> {
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        crate::llm::server::hide_window(&mut cmd);
        let mut child = cmd.spawn()?;
        let (Some(jobs), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let (send, answers) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            jobs,
            answers,
        })
    }

    fn ask(&mut self, job: &str, limit: Duration) -> io::Result<String> {
        writeln!(self.jobs, "{job}")?;
        self.jobs.flush()?;
        self.answers.recv_timeout(limit).map_err(|e| match e {
            RecvTimeoutError::Timeout => io::Error::other("it took too long to open"),
            RecvTimeoutError::Disconnected => io::Error::other("the picture is damaged"),
        })
    }
}

/// Does one job and waits for the answer. Call it off the main thread.
pub fn run<T: DeserializeOwned>(job: &Job) -> io::Result<T> {
    let answer = if cfg!(test) {
        // The test program has no worker mode.
        answer(job)
    } else {
        let limit = match job {
            Job::SavePdf { pages, .. } => TIME_LIMIT + Duration::from_secs(5) * pages.len() as u32,
            _ => TIME_LIMIT,
        };
        let idle = IDLE.lock().unwrap().pop();
        let mut worker = match idle {
            Some(w) => w,
            None => Worker::start()?,
        };
        // After an error the worker is dropped, which also stops it.
        let line = worker.ask(&serde_json::to_string(job)?, limit)?;
        let mut idle = IDLE.lock().unwrap();
        if idle.len() < KEEP {
            idle.push(worker);
        }
        serde_json::from_str(&line)?
    };
    let value: Result<serde_json::Value, String> = answer;
    Ok(serde_json::from_value(value.map_err(io::Error::other)?)?)
}

pub fn thumb(path: PathBuf, max: u32) -> io::Result<String> {
    run(&Job::Thumb { path, max })
}

/// Width and height the right way up, without reading the pixels where possible.
pub fn details(path: PathBuf) -> Details {
    run(&Job::Details { path }).unwrap_or_default()
}

pub fn measure(path: PathBuf) -> io::Result<Measure> {
    run(&Job::Measure { path })
}

pub fn portrait(path: PathBuf) -> io::Result<Portrait> {
    run(&Job::Portrait { path })
}

/// Closes the workers when TidyAI exits.
pub fn stop() {
    IDLE.lock().unwrap().clear();
}

/// The other side: answers one job per line until TidyAI closes the pipe.
pub fn serve() {
    #[cfg(windows)]
    {
        use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
        // SAFETY: called once, at the start of the process's only thread.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let reply = match serde_json::from_str::<Job>(&line) {
            Ok(job) => answer(&job),
            Err(e) => Err(e.to_string()),
        };
        let Ok(reply) = serde_json::to_string(&reply) else {
            break;
        };
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            break;
        }
    }
}

fn answer(job: &Job) -> Result<serde_json::Value, String> {
    use serde_json::to_value;
    let done = match job {
        Job::Thumb { path, max } => edit::open(path)
            .and_then(|p| edit::jpeg(&edit::shrink(&p.image, *max), 85))
            .map(|b| to_value(BASE64_STANDARD.encode(b))),
        Job::Size { path } => {
            edit::open(path).map(|p| to_value((p.image.width(), p.image.height())))
        }
        Job::Measure { path } => edit::measure(path).map(to_value),
        Job::Portrait { path } => faces::portrait(path).map(to_value),
        Job::Details { path } => Ok(to_value(edit::details(path))),
        Job::SaveCopy { from, to, edit } => edit::save_copy(from, to, *edit).map(to_value),
        Job::SavePdf { pages, to } => edit::save_pdf(pages, to).map(to_value),
    };
    done.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}
