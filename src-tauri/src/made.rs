//! Saves files that the window makes itself, such as videos and collages.
//!
//! The window sends a file in chunks, each with its position, so a large video never
//! has to be in memory in full. The chunks go to a temporary file in the folder where
//! the result belongs. Saving is a normal run: it is checked by the policy, recorded
//! in History, and undo moves the files to the recycle bin.

use crate::{
    agent::{Plan, Step},
    app::{AppState, CmdResult},
    history::{self, RunMeta, RunResult, RunStatus, Store, trace},
    pictures::plan::COPIES,
    policy::{self, Policy},
    skills::{self, Skill},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{
    State,
    ipc::{InvokeBody, Request},
};

/// What the window may make. Nothing that can run.
const KINDS: &[&str] = &["mp4", "webm", "m4a", "gif", "jpg", "png"];

struct Part {
    file: Arc<fs::File>,
    part: PathBuf,
    to: PathBuf,
    folder: PathBuf,
}

/// The files being made, by id.
#[derive(Default)]
pub struct Made(Mutex<HashMap<String, Part>>);

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// `name.mp4`, or `name (2).mp4` if that is taken, also by another file of this run.
fn free_name(to: &Path, steps: &[Step]) -> PathBuf {
    let stem = to.file_stem().unwrap_or_default().to_string_lossy();
    let ext = to.extension().unwrap_or_default().to_string_lossy();
    let taken =
        |p: &Path| p.symlink_metadata().is_ok() || steps.iter().any(|s| s.new_file() == Some(p));
    let mut free = to.to_path_buf();
    let mut n = 1;
    while taken(&free) {
        n += 1;
        free = to.with_file_name(format!("{stem} ({n}).{ext}"));
    }
    free
}

/// Leftovers of a crash. Only files with TidyAI's own mark, and none that is in use.
fn clear_leftovers(dir: &Path, used: &HashMap<String, Part>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = policy::is_made_part(&name) && e.file_type().is_ok_and(|t| t.is_file());
        if ours && !used.values().any(|p| p.part == e.path()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

impl Made {
    /// Starts a file that will be `<folder>/TidyAI copies/<group>/<name>`.
    fn begin(&self, policy: &Policy, folder: &Path, group: &str, name: &str) -> CmdResult<String> {
        policy::check_file_name(group).map_err(err)?;
        policy::check_file_name(name).map_err(err)?;
        let ext = Path::new(name).extension().unwrap_or_default();
        if !KINDS.contains(&&*ext.to_string_lossy().to_lowercase()) {
            return Err("TidyAI can't save this kind of file.".into());
        }
        let dir = folder.join(COPIES).join(group);
        let id = history::now_nanos().to_string();
        let part = dir.join(policy::made_part_name(&id));
        let to = dir.join(name);
        let step = Step::SaveMade {
            part: part.clone(),
            to: to.clone(),
        };
        policy.check_step(&step).map_err(err)?;
        fs::create_dir_all(&dir).map_err(err)?;
        let mut files = self.0.lock().unwrap();
        clear_leftovers(&dir, &files);
        let file = fs::File::create_new(&part).map_err(err)?;
        files.insert(
            id.clone(),
            Part {
                file: Arc::new(file),
                part,
                to,
                folder: folder.to_path_buf(),
            },
        );
        Ok(id)
    }

    fn write(&self, id: &str, at: u64, bytes: &[u8]) -> CmdResult<()> {
        let file = {
            let files = self.0.lock().unwrap();
            files.get(id).ok_or(GONE)?.file.clone()
        };
        write_at(&file, at, bytes).map_err(|e| match e.kind() {
            io::ErrorKind::StorageFull => "There is not enough free space on this drive.".into(),
            _ => err(e),
        })
    }

    fn cancel(&self, id: &str) {
        if let Some(p) = self.0.lock().unwrap().remove(id) {
            drop(p.file);
            let _ = fs::remove_file(p.part);
        }
    }

    /// Takes finished files out, ready to get their real names. All of them have to
    /// be in one folder, so that one undo covers them.
    fn take(&self, ids: &[String]) -> CmdResult<(PathBuf, Vec<Step>)> {
        let mut files = self.0.lock().unwrap();
        let folder = ids.first().and_then(|id| files.get(id)).ok_or(GONE)?;
        let folder = folder.folder.clone();
        if !ids
            .iter()
            .all(|id| files.get(id).is_some_and(|p| p.folder == folder))
        {
            return Err(GONE.into());
        }
        let mut steps: Vec<Step> = Vec::new();
        for id in ids {
            let Some(p) = files.remove(id) else { continue };
            p.file.sync_all().map_err(err)?;
            let to = free_name(&p.to, &steps);
            steps.push(Step::SaveMade { part: p.part, to });
        }
        Ok((folder, steps))
    }
}

const GONE: &str = "This file is no longer being made. Try again.";

#[cfg(unix)]
fn write_at(file: &fs::File, at: u64, bytes: &[u8]) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, at)
}

#[cfg(windows)]
fn write_at(file: &fs::File, mut at: u64, mut bytes: &[u8]) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !bytes.is_empty() {
        let n = file.seek_write(bytes, at)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        at += n as u64;
        bytes = &bytes[n..];
    }
    Ok(())
}

// ------------------------------------------------------------------ commands ---

/// Returns the id that the other commands need.
#[tauri::command]
pub async fn made_begin(
    state: State<'_, AppState>,
    made: State<'_, Made>,
    folder: String,
    group: String,
    name: String,
) -> CmdResult<String> {
    let dir = state.allowed_folder(&folder)?;
    made.begin(&state.policy(), &dir, &group, &name)
}

/// The body is the bytes. The headers `made-id` and `made-at` say where they go.
#[tauri::command]
pub async fn made_write(made: State<'_, Made>, request: Request<'_>) -> CmdResult<()> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok());
    let id = header("made-id").ok_or(GONE)?;
    let at = header("made-at").and_then(|v| v.parse().ok()).ok_or(GONE)?;
    match request.body() {
        InvokeBody::Raw(bytes) => made.write(id, at, bytes),
        // Without the fast channel, Tauri sends the bytes as a list of numbers.
        InvokeBody::Json(v) => {
            let bytes: Vec<u8> = serde_json::from_value(v.clone()).map_err(err)?;
            made.write(id, at, &bytes)
        }
    }
}

#[tauri::command]
pub async fn made_cancel(made: State<'_, Made>, ids: Vec<String>) -> CmdResult<()> {
    ids.iter().for_each(|id| made.cancel(id));
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    #[serde(flatten)]
    result: RunResult,
    /// Where the files are now, in the order of the ids.
    files: Vec<PathBuf>,
}

/// Gives the finished files their real names, as one run in History. The user has
/// seen what is in them and chose to save.
#[tauri::command]
pub async fn made_save(
    state: State<'_, AppState>,
    made: State<'_, Made>,
    ids: Vec<String>,
    title: String,
    kind: Skill,
) -> CmdResult<Saved> {
    let (folder, steps) = made.take(&ids)?;
    let _changing = state.changing_in(&folder);
    let meta = RunMeta {
        id: String::new(),
        title: title.chars().take(120).collect(),
        kind,
        folder_name: skills::folder_name(&folder),
        folder,
        started_at: history::now(),
        finished_at: None,
        undone_at: None,
        request: None,
        status: RunStatus::Running,
        moved: 0,
        skipped: 0,
        new_folders: 0,
        trace: vec![trace("Approved", "You clicked Save")],
    };
    let (policy, journal, changing) = (
        state.policy(),
        state.paths.journal.clone(),
        state.changing.clone(),
    );
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = changing.lock().unwrap();
        save(&policy, &Store::new(journal), meta, steps)
    })
    .await
    .map_err(err)?
}

fn save(policy: &Policy, store: &Store, meta: RunMeta, steps: Vec<Step>) -> CmdResult<Saved> {
    let plan = Plan {
        summary: meta.title.clone(),
        steps,
    };
    let done = policy.check_plan(&plan).map_err(err).and_then(|()| {
        store
            .apply(policy, meta, &plan.steps, |_| true)
            .map_err(err)
    });
    // Whatever didn't get its name is of no use to anyone.
    for step in &plan.steps {
        if let Step::SaveMade { part, .. } = step {
            let _ = fs::remove_file(part);
        }
    }
    let result = done?;
    if result.moved == 0 {
        return Err("TidyAI couldn't save this. Check that the folder can be changed.".into());
    }
    let files = plan.steps.iter().filter_map(Step::new_file);
    Ok(Saved {
        files: files
            .filter(|f| f.is_file())
            .map(Path::to_path_buf)
            .collect(),
        result,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tidy-made-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("in")).unwrap();
        d.canonicalize().unwrap()
    }

    fn meta(folder: &Path) -> RunMeta {
        RunMeta {
            id: String::new(),
            title: "Memory".into(),
            kind: Skill::Pictures,
            folder: folder.into(),
            folder_name: "in".into(),
            started_at: 1,
            finished_at: None,
            undone_at: None,
            request: None,
            status: RunStatus::Running,
            moved: 0,
            skipped: 0,
            new_folders: 0,
            trace: Vec::new(),
        }
    }

    #[test]
    fn saves_chunks_in_any_order_and_never_overwrites() {
        let d = dir("save");
        let folder = d.join("in");
        let policy = Policy::new(vec![folder.clone()]);
        let made = Made::default();
        let group = folder.join(COPIES).join("Memories");
        fs::create_dir_all(&group).unwrap();
        fs::write(group.join("a.mp4"), b"old").unwrap();
        fs::write(group.join(policy::made_part_name("1")), b"crash").unwrap();

        let ids: Vec<String> = (0..2)
            .map(|_| made.begin(&policy, &folder, "Memories", "a.mp4").unwrap())
            .collect();
        for id in &ids {
            made.write(id, 5, b"world").unwrap();
            made.write(id, 0, b"hello").unwrap();
        }
        let (at, steps) = made.take(&ids).unwrap();
        let store = Store::new(d.join("journal"));
        let saved = save(&policy, &store, meta(&at), steps).unwrap();
        let mut names: Vec<String> = fs::read_dir(&group)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        let old = fs::read(group.join("a.mp4")).unwrap();
        let new = fs::read(&saved.files[0]).unwrap();
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(names.len(), 3, "{names:?}");
        assert_eq!((names[0].as_str(), saved.files.len()), ("a (2).mp4", 2));
        assert_eq!((old, new), (b"old".to_vec(), b"helloworld".to_vec()));
    }

    #[test]
    fn stays_in_its_folder_and_cleans_up() {
        let d = dir("safe");
        let folder = d.join("in");
        let policy = Policy::new(vec![folder.clone()]);
        let made = Made::default();
        let refused = [
            ("..", "a.mp4"),
            ("x", "../a.mp4"),
            ("x", "a.exe"),
            ("x", "a"),
            ("a/b", "a.mp4"),
        ]
        .map(|(g, n)| made.begin(&policy, &folder, g, n).is_err());
        let outside = made.begin(&policy, &d, "x", "a.mp4").is_err();
        let id = made.begin(&policy, &folder, "x", "a.mp4").unwrap();
        made.cancel(&id);
        let left = fs::read_dir(folder.join(COPIES).join("x")).unwrap().count();
        let gone = made.write(&id, 0, b"x").is_err() && made.take(&[id]).is_err();
        fs::remove_dir_all(&d).unwrap();
        assert_eq!((refused, outside, left, gone), ([true; 5], true, 0, true));
    }
}
