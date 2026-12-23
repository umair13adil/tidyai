//! Finds, starts and stops the llama-server process.

use std::{
    env, fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub struct Server {
    child: Child,
    pub port: u16,
    pub log: PathBuf,
    /// Random per start, so other programs and web pages can't use the server.
    key: String,
    #[cfg(windows)]
    _job: Option<job::Job>,
}

/// Where to reach a running server.
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub url: String,
    pub key: String,
}

impl Server {
    pub fn endpoint(&self) -> Endpoint {
        Endpoint {
            url: format!("http://127.0.0.1:{}", self.port),
            key: self.key.clone(),
        }
    }

    /// True while the process is still running.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

fn target_triple() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", _) => "x86_64-apple-darwin",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        ("windows", _) => "x86_64-pc-windows-msvc",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        _ => "x86_64-unknown-linux-gnu",
    }
}

/// Where llama-server can be: in the `engine` folder that ships with TidyAI, fetched
/// into `src-tauri/engine` for development, or installed on the system.
///
/// The installed Windows app only ever runs the copy it came with.
pub fn find_binary(resources: Option<&Path>) -> Option<PathBuf> {
    let engine = |dir: &Path| dir.join("engine").join(exe_name("llama-server"));
    let mut candidates: Vec<PathBuf> = resources.map(engine).into_iter().collect();
    let sidecar = exe_name(&format!("llama-server-{}", target_triple()));
    if let Some(dir) = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        candidates.push(engine(&dir));
        candidates.push(dir.join(exe_name("llama-server")));
        candidates.push(dir.join(&sidecar));
    }
    if cfg!(debug_assertions) {
        candidates.push(engine(Path::new(env!("CARGO_MANIFEST_DIR"))));
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("binaries")
                .join(&sidecar),
        );
    }
    if cfg!(any(debug_assertions, not(windows))) {
        if let Some(path) = env::var_os("PATH") {
            candidates.extend(env::split_paths(&path).map(|d| d.join(exe_name("llama-server"))));
        }
        // Apps opened from the Dock don't get the shell's PATH.
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            candidates.push(Path::new(dir).join("llama-server"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// Start llama-server on 127.0.0.1 and a free port. Output goes to `log`.
///
/// With `gpu` off, the processor does all the work. `eyes` is the file that lets a
/// model look at pictures.
pub fn start(
    binary: &Path,
    model: &Path,
    eyes: Option<&Path>,
    context: u32,
    gpu: bool,
    log: &Path,
) -> std::io::Result<Server> {
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir)?;
    }
    let out = fs::File::create(log)?;
    let err = out.try_clone()?;
    let port = free_port()?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
    let key: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut cmd = Command::new(binary);
    cmd.arg("--model")
        .arg(model)
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .args(["--ctx-size", &context.to_string()])
        // One request at a time, and no cache of old prompts: it can grow to 8 GB.
        .args(["--parallel", "1", "--cache-ram", "0"])
        .args(["--cors-origins", "localhost", "--jinja", "--offline"])
        // Enough detail to tell what runs the model. Requests are not logged.
        .args(["--log-verbosity", "4"])
        // Passed in the environment because other users can read a command line.
        .env("LLAMA_API_KEY", &key)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    if let Some(eyes) = eyes {
        cmd.arg("--mmproj").arg(eyes);
    }
    if !gpu {
        cmd.args(["--device", "none"]);
    }
    hide_window(&mut cmd);
    let child = cmd.spawn()?;
    Ok(Server {
        #[cfg(windows)]
        _job: job::Job::holding(&child),
        child,
        key,
        port,
        log: log.to_path_buf(),
    })
}

/// llama-server is a console program. Without this, Windows opens a window for it.
pub fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// True if the log says that at least part of the model runs on the graphics card.
pub fn on_gpu(log: &Path) -> bool {
    layers_on_gpu(&fs::read_to_string(log).unwrap_or_default()) > 0
}

/// Reads "load_tensors: offloaded 29/37 layers to GPU".
fn layers_on_gpu(log: &str) -> u32 {
    log.lines()
        .filter_map(|l| {
            l.split_once("offloaded ")?
                .1
                .split_once('/')?
                .0
                .parse()
                .ok()
        })
        .next_back()
        .unwrap_or(0)
}

/// The last few lines of the server log, to explain a failed start.
pub fn log_tail(log: &Path) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join("\n")
}

/// Poll /health until the model is loaded. `alive` reports whether the process
/// is still running, so a crash fails fast instead of waiting for the timeout.
pub async fn wait_ready(
    base_url: &str,
    timeout: Duration,
    mut alive: impl FnMut() -> bool,
) -> Result<(), String> {
    let client = reqwest::Client::new();
    let start = Instant::now();
    while start.elapsed() < timeout {
        if !alive() {
            return Err("llama-server stopped while loading the model".into());
        }
        if let Ok(resp) = client
            .get(format!("{base_url}/health"))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            && resp.status().is_success()
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err("the model took too long to load".into())
}

/// A Windows job closes everything in it when TidyAI exits, even after a crash, so
/// llama-server never keeps running in the background.
#[cfg(windows)]
mod job {
    use std::{mem::size_of, os::windows::io::AsRawHandle, process::Child, ptr::null};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    };

    pub struct Job(HANDLE);

    // SAFETY: a job handle can be used and closed from any thread.
    unsafe impl Send for Job {}

    impl Job {
        /// None if Windows refuses. The server still stops when TidyAI exits normally.
        pub fn holding(child: &Child) -> Option<Self> {
            // SAFETY: the pointers are valid for the calls, and the sizes match.
            unsafe {
                let handle = CreateJobObjectW(null(), null());
                if handle.is_null() {
                    return None;
                }
                let job = Self(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                (set != 0 && AssignProcessToJobObject(handle, child.as_raw_handle()) != 0)
                    .then_some(job)
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_runs_the_model() {
        let log = "0.01 I load_tensors: offloading output layer to GPU\n0.02 I load_tensors: offloaded 29/37 layers to GPU\n";
        assert_eq!(layers_on_gpu(log), 29);
        assert_eq!(
            layers_on_gpu("load_tensors: offloaded 0/37 layers to GPU"),
            0
        );
        assert_eq!(
            layers_on_gpu("load_tensors: CPU_Mapped model buffer size"),
            0
        );
    }
}
