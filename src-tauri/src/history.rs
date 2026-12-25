//! Persistent record of every run, used for History and Undo.
//!
//! Each run is a folder under `journal/` in the app data folder:
//!
//! - `run.json` holds what the run was (title, folder, the request and the
//!   model's choice for typed requests, the trace of what happened) and its status.
//! - `steps.jsonl` is append-only. A step is written as `pending` *before* it runs
//!   and as `done`, `skipped` or `undone` after, so a crash mid-run still leaves
//!   enough on disk to undo what was done.

use crate::{
    agent::Step,
    empty, executor, journal,
    pictures::plan::{COPIES, is_picture},
    policy::Policy,
    report::is_online_only,
    skills::{self, Skill},
    videos::list::is_video,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Done,
    Undone,
    ReadOnly,
}

/// One line in a run's trace: what happened, in order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEntry {
    pub label: String,
    pub detail: String,
    pub at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunMeta {
    pub id: String,
    pub title: String,
    pub kind: Skill,
    pub folder: PathBuf,
    pub folder_name: String,
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub undone_at: Option<u64>,
    /// The text the user typed, for runs that came from Ask TidyAI.
    pub request: Option<String>,
    pub status: RunStatus,
    pub moved: u64,
    pub skipped: u64,
    pub new_folders: u64,
    pub trace: Vec<TraceEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Pending,
    Done,
    Skipped,
    Undone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StepLine {
    i: usize,
    state: StepState,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// The folders this step has to make first. None in records made before 1.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<Vec<PathBuf>>,
}

/// A step with its latest state.
struct Recorded {
    /// Its number in the journal.
    i: usize,
    step: Step,
    state: StepState,
    error: Option<String>,
    created: Option<Vec<PathBuf>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Move,
    Rename,
    /// A file that wasn't there before.
    New,
}

/// One file of a run, before and after.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: ChangeKind,
    /// Where the file was. For a new file, what it was made from, if that is one file.
    pub from: Option<PathBuf>,
    pub to: PathBuf,
    pub state: StepState,
    pub error: Option<String>,
    /// Where the file is now. None if it isn't there anymore.
    pub now: Option<PathBuf>,
    /// It can be shown as a small picture without downloading it.
    pub thumb: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunChanges {
    pub folder: PathBuf,
    pub undone: bool,
    /// The first changes, in the order they were made. New folders are left out.
    pub changes: Vec<Change>,
    pub total: usize,
    /// Folders the run left without files, which are in the backup folder now.
    pub folders_aside: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub run_id: String,
    pub moved: u64,
    pub new_folders: u64,
    pub skipped_in_use: u64,
    pub folder_name: String,
    /// The user stopped the run before every step was done.
    pub stopped: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub restored: u64,
    /// Files that are still where the run put them.
    pub failed: u64,
}

/// Whether a step that was journaled but not confirmed did take place: the file
/// is gone from the old path and there is one at the new path.
fn pending_step_ran(step: &Step) -> bool {
    let exists = |p: &Path| p.symlink_metadata().is_ok();
    match step {
        Step::CreateFolder { path } => exists(path),
        Step::Move { from, to } | Step::SetFolderAside { from, to } => !exists(from) && exists(to),
        Step::Rename { path, new_name } => !exists(path) && exists(&path.with_file_name(new_name)),
        Step::SaveCopy { to, .. }
        | Step::CleanVideo { to, .. }
        | Step::SavePdf { to, .. }
        | Step::SaveText { to, .. } => exists(to),
        Step::SaveMade { part, to } => !exists(part) && exists(to),
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

pub fn trace(label: &str, detail: impl Into<String>) -> TraceEntry {
    TraceEntry {
        label: label.into(),
        detail: detail.into(),
        at: now(),
    }
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    fn new_id(&self) -> String {
        format!("run-{}", now_nanos())
    }

    fn write_meta(&self, meta: &RunMeta) -> io::Result<()> {
        let dir = self.dir(&meta.id);
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("run.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(meta)?)?;
        fs::rename(tmp, dir.join("run.json"))
    }

    fn read_meta(&self, id: &str) -> io::Result<RunMeta> {
        let bytes = fs::read(self.dir(id).join("run.json"))?;
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }

    /// The folder a run was for.
    pub fn folder(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.read_meta(id)?.folder)
    }

    fn append(&self, id: &str, line: &StepLine) -> io::Result<()> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir(id).join("steps.jsonl"))?;
        let mut bytes = serde_json::to_vec(line)?;
        bytes.push(b'\n');
        f.write_all(&bytes)?;
        // Only the record made before a step has to be on disk for undo to work;
        // the outcome can be worked out from the files themselves.
        if line.state == StepState::Pending {
            f.sync_data()?;
        }
        Ok(())
    }

    fn append_state(
        &self,
        id: &str,
        i: usize,
        state: StepState,
        error: Option<String>,
    ) -> io::Result<()> {
        let line = StepLine {
            i,
            state,
            step: None,
            error,
            created: None,
        };
        self.append(id, &line)
    }

    /// A crash can cut the last line short. End it, so the next line stays readable.
    fn end_cut_off_line(&self, id: &str) -> io::Result<()> {
        let file = self.dir(id).join("steps.jsonl");
        if !file.exists() {
            return Ok(());
        }
        OpenOptions::new().append(true).open(file)?.write_all(b"\n")
    }

    /// Each step with its latest state, in plan order.
    fn steps(&self, id: &str) -> io::Result<Vec<Recorded>> {
        let file = match fs::File::open(self.dir(id).join("steps.jsonl")) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut steps: BTreeMap<usize, Recorded> = BTreeMap::new();
        for line in io::BufReader::new(file).lines() {
            // A crash can cut the last line short; everything before it still counts.
            let Ok(line) = serde_json::from_str::<StepLine>(&line?) else {
                continue;
            };
            match (line.step, steps.get_mut(&line.i)) {
                (Some(step), _) => {
                    let recorded = Recorded {
                        i: line.i,
                        step,
                        state: line.state,
                        error: line.error,
                        created: line.created,
                    };
                    steps.insert(line.i, recorded);
                }
                (None, Some(entry)) => {
                    entry.state = line.state;
                    entry.error = line.error;
                }
                (None, None) => {}
            }
        }
        Ok(steps.into_values().collect())
    }

    /// Record a read-only result, such as "Largest files", so History shows it.
    pub fn record_read_only(&self, mut meta: RunMeta) -> io::Result<String> {
        meta.id = self.new_id();
        meta.status = RunStatus::ReadOnly;
        meta.finished_at = Some(now());
        self.write_meta(&meta)?;
        Ok(meta.id)
    }

    /// Run `steps` one by one, journaling each before it runs. A step that fails
    /// (a file in use, a name taken since the preview) is skipped and the rest go on.
    ///
    /// `on_step` gets the number of steps done so far. The run stops cleanly when it
    /// returns false: what was done stays done, and can be undone like any run.
    pub fn apply(
        &self,
        policy: &Policy,
        mut meta: RunMeta,
        steps: &[Step],
        mut on_step: impl FnMut(usize) -> bool,
    ) -> io::Result<RunResult> {
        meta.id = self.new_id();
        meta.status = RunStatus::Running;
        self.write_meta(&meta)?;

        let (mut moved, mut skipped, mut folders) = (0, 0, 0);
        let mut left = BTreeSet::new();
        let mut stopped = false;
        for (i, step) in steps.iter().enumerate() {
            if !on_step(i) {
                stopped = true;
                break;
            }
            let done = self.run_step(policy, &meta, i, step)?;
            match step {
                _ if !done => skipped += 1,
                Step::CreateFolder { .. } => folders += 1,
                Step::Move { from, .. } => {
                    moved += 1;
                    left.extend(from.parent());
                }
                _ => moved += 1,
            }
        }
        // The files are in place, so a folder that can't be cleaned up is no reason
        // to report the run as failed.
        let aside = self
            .set_folders_aside(policy, &meta, steps.len(), left)
            .unwrap_or(0);

        meta.status = RunStatus::Done;
        meta.finished_at = Some(now());
        meta.moved = moved;
        meta.skipped = skipped;
        meta.new_folders = folders;
        let mut summary = format!("{moved} done");
        if skipped > 0 {
            summary.push_str(&format!(", {skipped} skipped"));
        }
        let label = if stopped { "Stopped" } else { "Applied" };
        meta.trace.push(trace(label, summary));
        if aside > 0 {
            let folders = skills::count_of(aside, "empty folder");
            let moved = format!("{folders} moved to {}", empty::BACKUP);
            meta.trace.push(trace("Cleaned up", moved));
        }
        self.write_meta(&meta)?;
        Ok(RunResult {
            run_id: meta.id.clone(),
            moved,
            new_folders: folders,
            skipped_in_use: skipped,
            folder_name: meta.folder_name.clone(),
            stopped,
        })
    }

    /// Runs one step, recorded before and after. Returns whether it worked.
    fn run_step(&self, policy: &Policy, meta: &RunMeta, i: usize, step: &Step) -> io::Result<bool> {
        let folder = match step {
            Step::CreateFolder { path } => Some(path.as_path()),
            _ => step.target_folder(),
        };
        self.append(
            &meta.id,
            &StepLine {
                i,
                state: StepState::Pending,
                step: Some(step.clone()),
                error: None,
                created: folder.map(|f| empty::missing(&meta.folder, f)),
            },
        )?;
        let error = executor::apply(policy, step).err().map(|e| e.to_string());
        let done = error.is_none();
        let state = if done {
            StepState::Done
        } else {
            StepState::Skipped
        };
        self.append_state(&meta.id, i, state, error)?;
        Ok(done)
    }

    /// Moves the folders in `left` that have no files anymore to the backup folder.
    /// Returns how many. `next` is the number of the first of these steps.
    fn set_folders_aside(
        &self,
        policy: &Policy,
        meta: &RunMeta,
        next: usize,
        left: BTreeSet<&Path>,
    ) -> io::Result<u64> {
        let folders = empty::emptied(&meta.folder, left, |f| policy.may_set_aside(f));
        let mut aside = 0;
        for (n, from) in folders.into_iter().enumerate() {
            let Some(to) = empty::backup_place(&meta.folder, &from) else {
                continue;
            };
            let step = Step::SetFolderAside { from, to };
            aside += u64::from(self.run_step(policy, meta, next + n, &step)?);
        }
        Ok(aside)
    }

    /// Put files back, newest step first. Folders the run emptied come back, and
    /// folders it created are removed if nothing else is in them.
    ///
    /// The run only counts as undone once nothing is left to put back. If a file
    /// can't be restored now (it is open, or its old name is taken), the reason is
    /// recorded and Undo can be tried again.
    pub fn undo(&self, id: &str) -> io::Result<UndoResult> {
        let mut meta = self.read_meta(id)?;
        let mut result = UndoResult::default();
        if meta.status != RunStatus::Done && meta.status != RunStatus::Running {
            return Ok(result);
        }
        self.end_cut_off_line(id)?;
        let policy = Policy::for_undo(meta.folder.clone());
        let steps = self.steps(id)?;
        for Recorded { i, step, state, .. } in steps.iter().rev() {
            let i = *i;
            if let Step::SetFolderAside { from, to } = step {
                let ran = match state {
                    StepState::Done => true,
                    StepState::Pending => pending_step_ran(step),
                    StepState::Skipped | StepState::Undone => false,
                };
                if ran && policy.check_step(step).is_ok() {
                    // Putting files back makes the folders they need, so a problem
                    // here doesn't hold up the undo.
                    let (state, error) = match empty::bring_back(to, from) {
                        Ok(()) => (StepState::Undone, None),
                        Err(e) => (StepState::Done, Some(e.to_string())),
                    };
                    self.append_state(id, i, state, error)?;
                }
                continue;
            }
            let inverse = journal::inverse(step);
            if inverse.is_none() && step.new_file().is_none() {
                continue;
            }
            let ran = match state {
                StepState::Done => true,
                StepState::Pending => pending_step_ran(step),
                StepState::Skipped | StepState::Undone => false,
            };
            if !ran {
                continue;
            }
            // An earlier undo may have stopped right after putting this file back.
            // The user may also have deleted a new file.
            let already_back = *state == StepState::Done
                && match &inverse {
                    Some(inverse) => pending_step_ran(inverse),
                    None => !pending_step_ran(step),
                };
            let (state, error) = if already_back {
                (StepState::Undone, None)
            } else {
                let taken_back = match &inverse {
                    Some(inverse) => executor::apply(&policy, inverse),
                    None => executor::discard(&policy, step),
                };
                match taken_back {
                    Ok(()) => {
                        result.restored += 1;
                        (StepState::Undone, None)
                    }
                    Err(e) => {
                        result.failed += 1;
                        (StepState::Done, Some(format!("couldn't be put back: {e}")))
                    }
                }
            };
            self.append_state(id, i, state, error)?;
        }
        for folder in created_folders(&steps) {
            let path = folder.clone();
            if policy.check_step(&Step::CreateFolder { path }).is_ok() {
                empty::remove_if_empty(&folder);
            }
        }
        empty::remove_if_empty(&meta.folder.join(empty::BACKUP));
        let mut detail = format!("{} put back", result.restored);
        if result.failed > 0 {
            detail.push_str(&format!(", {} could not be put back", result.failed));
            meta.trace.push(trace("Undo incomplete", detail));
            meta.status = RunStatus::Done;
        } else {
            meta.trace.push(trace("Undone", detail));
            meta.status = RunStatus::Undone;
            meta.undone_at = Some(now());
        }
        self.write_meta(&meta)?;
        Ok(result)
    }

    /// Finish the records of runs that were cut off by a crash or power loss, so
    /// History shows what really happened. Call it at launch, before any new run.
    pub fn recover(&self) -> io::Result<()> {
        let entries = match fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            let Ok(mut meta) = self.read_meta(&id) else {
                continue;
            };
            if meta.status != RunStatus::Running {
                continue;
            }
            self.end_cut_off_line(&id)?;
            (meta.moved, meta.skipped, meta.new_folders) = (0, 0, 0);
            for Recorded { i, step, state, .. } in self.steps(&id)? {
                let mut state = state;
                if state == StepState::Pending {
                    let ran = pending_step_ran(&step);
                    state = if ran {
                        StepState::Done
                    } else {
                        StepState::Skipped
                    };
                    let error = (!ran).then(|| "TidyAI closed before this step".to_string());
                    self.append_state(&id, i, state, error)?;
                }
                match (state, step) {
                    (_, Step::SetFolderAside { .. }) => {}
                    (StepState::Done, Step::CreateFolder { .. }) => meta.new_folders += 1,
                    (StepState::Done, _) => meta.moved += 1,
                    (StepState::Skipped, _) => meta.skipped += 1,
                    _ => {}
                }
            }
            meta.status = RunStatus::Done;
            meta.finished_at = Some(now());
            meta.trace.push(trace(
                "Interrupted",
                format!("TidyAI closed during this run. {} done", meta.moved),
            ));
            self.write_meta(&meta)?;
        }
        Ok(())
    }

    /// Delete the records of runs older than `days`. Those runs can no longer be
    /// undone. Zero keeps everything.
    pub fn prune(&self, days: u32) -> io::Result<()> {
        if days == 0 {
            return Ok(());
        }
        let oldest = now().saturating_sub(u64::from(days) * 86_400);
        let entries = match fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            if self.read_meta(&id).is_ok_and(|m| m.started_at < oldest) {
                fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(())
    }

    /// All runs, newest first.
    pub fn list(&self) -> io::Result<Vec<RunMeta>> {
        let entries = match fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut runs: Vec<RunMeta> = entries
            .flatten()
            .filter_map(|e| self.read_meta(&e.file_name().to_string_lossy()).ok())
            .collect();
        runs.sort_by_key(|m| std::cmp::Reverse(m.started_at));
        Ok(runs)
    }

    /// What a run did to each file, up to `limit` files.
    pub fn changes(&self, id: &str, limit: usize) -> io::Result<RunChanges> {
        let meta = self.read_meta(id)?;
        let mut steps = self.steps(id)?;
        let aside = |r: &&Recorded| {
            r.state == StepState::Done && matches!(r.step, Step::SetFolderAside { .. })
        };
        let folders_aside = steps.iter().filter(aside).count();
        steps.retain(|r| {
            !matches!(
                r.step,
                Step::CreateFolder { .. } | Step::SetFolderAside { .. }
            )
        });
        Ok(RunChanges {
            folder: meta.folder,
            undone: meta.status == RunStatus::Undone,
            total: steps.len(),
            folders_aside,
            changes: steps
                .into_iter()
                .take(limit)
                .map(|r| change(r.step, r.state, r.error))
                .collect(),
        })
    }

    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.root) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn size_bytes(&self) -> u64 {
        fn walk(p: &Path) -> u64 {
            fs::read_dir(p)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| match e.metadata() {
                            Ok(m) if m.is_dir() => walk(&e.path()),
                            Ok(m) => m.len(),
                            Err(_) => 0,
                        })
                        .sum()
                })
                .unwrap_or(0)
        }
        walk(&self.root)
    }
}

/// The folders a run made, innermost first.
fn created_folders(steps: &[Recorded]) -> Vec<PathBuf> {
    let mut folders = BTreeSet::new();
    for r in steps {
        match (&r.created, &r.step) {
            (Some(created), _) => folders.extend(created.iter().cloned()),
            (None, Step::CreateFolder { path }) if r.state != StepState::Skipped => {
                folders.insert(path.clone());
            }
            _ => {}
        }
        // The folder for copies is always TidyAI's own. For a file the window made,
        // it is there before the run starts.
        if let Some(folder) = r.step.new_file().and_then(Path::parent)
            && let Some(copies) = folder.ancestors().find(|a| a.ends_with(COPIES))
        {
            let ours = folder.ancestors().take_while(|a| a.starts_with(copies));
            folders.extend(ours.map(Path::to_path_buf));
        }
    }
    // A folder sorts before what is in it.
    folders.into_iter().rev().collect()
}

fn change(step: Step, state: StepState, error: Option<String>) -> Change {
    let (kind, from, to) = match step {
        Step::Move { from, to } | Step::SetFolderAside { from, to } => {
            (ChangeKind::Move, Some(from), to)
        }
        Step::Rename { path, new_name } => {
            let to = path.with_file_name(new_name);
            (ChangeKind::Rename, Some(path), to)
        }
        Step::SaveCopy { from, to, .. } | Step::CleanVideo { from, to } => {
            (ChangeKind::New, Some(from), to)
        }
        Step::CreateFolder { path: to }
        | Step::SavePdf { to, .. }
        | Step::SaveText { to, .. }
        | Step::SaveMade { to, .. } => (ChangeKind::New, None, to),
    };
    let place = match state {
        StepState::Done => Some(&to),
        // A copy that wasn't made or was undone leaves only the original, which
        // isn't what this change is about.
        _ if kind == ChangeKind::New => None,
        _ => from.as_ref(),
    };
    let found = place.and_then(|p| Some((p.clone(), p.symlink_metadata().ok()?)));
    let thumb = found.as_ref().is_some_and(|(path, meta)| {
        let name = path.to_string_lossy();
        (is_picture(&name) || is_video(&name)) && !is_online_only(meta)
    });
    Change {
        kind,
        now: found.map(|(path, _)| path),
        from,
        to,
        state,
        error,
        thumb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(folder: &Path) -> RunMeta {
        RunMeta {
            id: String::new(),
            title: "Sort".into(),
            kind: Skill::SortByType,
            folder: folder.to_path_buf(),
            folder_name: "f".into(),
            started_at: now(),
            finished_at: None,
            undone_at: None,
            request: Some("sort my files".into()),
            status: RunStatus::Running,
            moved: 0,
            skipped: 0,
            new_folders: 0,
            trace: vec![trace("Request", "sort my files")],
        }
    }

    #[test]
    fn apply_persists_steps_and_undo_restores_files() {
        let base = std::env::temp_dir().join(format!("tidy-history-{}", std::process::id()));
        let folder = base.join("folder");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.pdf"), b"a").unwrap();
        fs::write(folder.join("b.pdf"), b"b").unwrap();
        let store = Store::new(base.join("journal"));
        let policy = Policy::new(vec![folder.clone()]);
        let steps = vec![
            Step::CreateFolder {
                path: folder.join("PDFs"),
            },
            Step::Move {
                from: folder.join("a.pdf"),
                to: folder.join("PDFs").join("a.pdf"),
            },
            // Missing source: skipped, and the run carries on.
            Step::Move {
                from: folder.join("gone.pdf"),
                to: folder.join("PDFs").join("gone.pdf"),
            },
            Step::Move {
                from: folder.join("b.pdf"),
                to: folder.join("PDFs").join("b.pdf"),
            },
        ];
        let result = store
            .apply(&policy, meta(&folder), &steps, |_| true)
            .unwrap();
        assert_eq!(
            (result.moved, result.skipped_in_use, result.new_folders),
            (2, 1, 1)
        );
        assert!(folder.join("PDFs").join("b.pdf").exists());

        // A fresh store reads everything back from disk.
        let store = Store::new(base.join("journal"));
        let runs = store.list().unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].request.as_deref(), Some("sort my files"));
        assert_eq!(runs[0].trace.last().unwrap().label, "Applied");
        // The new folder isn't a change to a file.
        let done = store.changes(&result.run_id, 2).unwrap();
        assert_eq!((done.total, done.changes.len(), done.undone), (3, 2, false));
        let a = &done.changes[0];
        assert_eq!(a.from.as_deref(), Some(&*folder.join("a.pdf")));
        assert_eq!(a.now.as_deref(), Some(&*folder.join("PDFs").join("a.pdf")));
        assert_eq!(done.changes[1].state, StepState::Skipped);
        assert_eq!(done.changes[1].now, None);

        assert_eq!(store.undo(&result.run_id).unwrap().restored, 2);
        let a_back = fs::read(folder.join("a.pdf")).unwrap();
        let after = store.changes(&result.run_id, 10).unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(a_back, b"a");
        assert!(after.undone);
        assert_eq!(after.changes[0].state, StepState::Undone);
        assert_eq!(after.changes[0].now, after.changes[0].from);
    }

    /// A folder with one sorted PDF, and the run that sorted it.
    fn sorted(name: &str) -> (PathBuf, PathBuf, Store, String) {
        let base = std::env::temp_dir().join(format!("tidy-undo-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let folder = base.join("folder");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.pdf"), b"a").unwrap();
        let store = Store::new(base.join("journal"));
        let steps = [
            Step::CreateFolder {
                path: folder.join("PDFs"),
            },
            Step::Move {
                from: folder.join("a.pdf"),
                to: folder.join("PDFs").join("a.pdf"),
            },
        ];
        let policy = Policy::new(vec![folder.clone()]);
        let run = store
            .apply(&policy, meta(&folder), &steps, |_| true)
            .unwrap();
        (base, folder, store, run.run_id)
    }

    /// Rewrite the journal as a crash would leave it: `drop` lines short, still running.
    fn crash(store: &Store, id: &str, drop: usize) {
        let file = store.dir(id).join("steps.jsonl");
        let text = fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let kept = lines[..lines.len() - drop].join("\n") + "\n";
        fs::write(&file, kept).unwrap();
        let mut meta = store.read_meta(id).unwrap();
        meta.status = RunStatus::Running;
        meta.moved = 0;
        store.write_meta(&meta).unwrap();
    }

    #[test]
    fn changes_tell_renamed_files_from_new_ones() {
        let photo = PathBuf::from("/x/IMG_1.jpg");
        let rename = Step::Rename {
            path: photo.clone(),
            new_name: "Two dogs.jpg".into(),
        };
        let c = change(rename, StepState::Done, None);
        assert_eq!(c.kind, ChangeKind::Rename);
        assert_eq!(c.to, Path::new("/x/Two dogs.jpg"));
        let clean = Step::CleanVideo {
            from: "/x/a.mp4".into(),
            to: "/x/TidyAI copies/a.mp4".into(),
        };
        let c = change(clean, StepState::Undone, None);
        assert_eq!((c.kind, c.now), (ChangeKind::New, None));
    }

    #[test]
    fn a_stopped_run_can_be_undone() {
        let (base, folder, store, id) = sorted("stop");
        store.undo(&id).unwrap();
        fs::write(folder.join("b.pdf"), b"b").unwrap();
        let steps = ["a.pdf", "b.pdf"].map(|n| Step::Move {
            from: folder.join(n),
            to: folder.join("PDFs").join(n),
        });
        let policy = Policy::new(vec![folder.clone()]);
        let run = store
            .apply(&policy, meta(&folder), &steps, |done| done < 1)
            .unwrap();
        let b_left = folder.join("b.pdf").exists();
        let undo = store.undo(&run.run_id).unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert!(run.stopped && b_left);
        assert_eq!((run.moved, undo.restored), (1, 1));
    }

    /// Every folder and file below `dir`, folders with a slash at the end.
    fn everything(dir: &Path) -> BTreeSet<String> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeSet<String>) {
            for e in fs::read_dir(dir).unwrap().map(Result::unwrap) {
                let path = e.path();
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                let name = name.replace('\\', "/");
                if path.is_dir() {
                    out.insert(name + "/");
                    walk(&path, root, out);
                } else {
                    out.insert(name);
                }
            }
        }
        let mut out = BTreeSet::new();
        walk(dir, dir, &mut out);
        out
    }

    /// Two subfolders that a run empties, one that keeps a file and one that was
    /// empty all along. Returns the steps that take the PDFs out.
    fn subfolders(name: &str) -> (PathBuf, PathBuf, Store, Vec<Step>) {
        let base = std::env::temp_dir().join(format!("tidy-aside-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let folder = base.join("folder");
        for f in ["old/deep/a.pdf", "old/b.pdf", "x/deep/c.pdf", "mixed/d.pdf"] {
            fs::create_dir_all(folder.join(f).parent().unwrap()).unwrap();
            fs::write(folder.join(f), f).unwrap();
        }
        fs::write(folder.join("x/keep.txt"), b"k").unwrap();
        fs::write(folder.join("mixed/keep.txt"), b"k").unwrap();
        fs::create_dir_all(folder.join("always empty")).unwrap();
        let pdfs = folder.join("Sorted").join("PDFs");
        let mut steps = vec![Step::CreateFolder { path: pdfs.clone() }];
        for f in ["old/deep/a.pdf", "old/b.pdf", "x/deep/c.pdf", "mixed/d.pdf"] {
            let from = folder.join(f);
            let to = pdfs.join(from.file_name().unwrap());
            steps.push(Step::Move { from, to });
        }
        let store = Store::new(base.join("journal"));
        (base, folder, store, steps)
    }

    #[test]
    fn emptied_folders_go_to_the_backup_and_undo_leaves_no_trace() {
        let (base, folder, store, steps) = subfolders("all");
        let before = everything(&folder);
        let policy = Policy::new(vec![folder.clone()]);
        let run = store
            .apply(&policy, meta(&folder), &steps, |_| true)
            .unwrap();
        let after = everything(&folder);
        let listed = store.changes(&run.run_id, 10).unwrap();
        let undo = store.undo(&run.run_id).unwrap();
        let end = everything(&folder);
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((run.moved, listed.total, listed.folders_aside), (4, 4, 2));
        let expected = [
            "Sorted/",
            "Sorted/PDFs/",
            "Sorted/PDFs/a.pdf",
            "Sorted/PDFs/b.pdf",
            "Sorted/PDFs/c.pdf",
            "Sorted/PDFs/d.pdf",
            "_tidyAI_backup/",
            "_tidyAI_backup/deep/",
            "_tidyAI_backup/old/",
            "_tidyAI_backup/old/deep/",
            "always empty/",
            "mixed/",
            "mixed/keep.txt",
            "x/",
            "x/keep.txt",
        ];
        assert_eq!(after, expected.map(String::from).into());
        assert_eq!((undo.restored, undo.failed), (4, 0));
        assert_eq!(end, before);
    }

    #[test]
    fn undo_keeps_what_the_user_added() {
        let (base, folder, store, steps) = subfolders("added");
        let policy = Policy::new(vec![folder.clone()]);
        let run = store
            .apply(&policy, meta(&folder), &steps, |_| true)
            .unwrap();
        // A new file in a new folder, a file in the backup, and the old folder again.
        fs::write(folder.join("Sorted/mine.txt"), b"1").unwrap();
        fs::write(folder.join("_tidyAI_backup/deep/mine.txt"), b"2").unwrap();
        fs::create_dir(folder.join("old")).unwrap();
        fs::write(folder.join("old/mine.txt"), b"3").unwrap();
        let undo = store.undo(&run.run_id).unwrap();
        let end = everything(&folder);
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((undo.restored, undo.failed), (4, 0));
        for f in [
            "Sorted/mine.txt",
            "x/deep/mine.txt",
            "x/deep/c.pdf",
            "old/mine.txt",
            "old/deep/a.pdf",
        ] {
            assert!(end.contains(f), "{f} is not in {end:?}");
        }
        assert!(!end.contains("Sorted/PDFs/") && !end.contains("_tidyAI_backup/"));
    }

    #[test]
    fn two_runs_share_the_backup_folder() {
        let (base, folder, store, steps) = subfolders("two");
        let policy = Policy::new(vec![folder.clone()]);
        let first = store
            .apply(&policy, meta(&folder), &steps, |_| true)
            .unwrap();
        // The same folder comes back and is emptied again.
        fs::create_dir(folder.join("old")).unwrap();
        fs::write(folder.join("old/e.pdf"), b"e").unwrap();
        let between = everything(&folder);
        let again = [Step::Move {
            from: folder.join("old/e.pdf"),
            to: folder.join("Sorted/PDFs/e.pdf"),
        }];
        let second = store
            .apply(&policy, meta(&folder), &again, |_| true)
            .unwrap();
        let numbered = folder.join("_tidyAI_backup/old (2)").is_dir();
        store.undo(&second.run_id).unwrap();
        let undone = everything(&folder);
        store.undo(&first.run_id).unwrap();
        let backup = folder.join("_tidyAI_backup").exists();
        let new = folder.join("Sorted").exists();
        fs::remove_dir_all(&base).unwrap();
        assert!(numbered);
        assert_eq!(undone, between);
        assert!(!backup && !new);
    }

    #[test]
    fn folders_that_others_rely_on_stay() {
        let (base, folder, store, steps) = subfolders("kept");
        // "old/deep" is also one of TidyAI's folders, and "x/deep" is like Documents.
        let policy = Policy::new(vec![folder.clone(), folder.join("old/deep")])
            .keeping(vec![folder.join("x/deep")]);
        let run = store
            .apply(&policy, meta(&folder), &steps, |_| true)
            .unwrap();
        let there = ["old/deep", "x/deep"].map(|f| folder.join(f).is_dir());
        let aside = store.changes(&run.run_id, 10).unwrap().folders_aside;
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((aside, there), (0, [true, true]));
    }

    #[test]
    fn undo_cleans_up_after_a_crash_and_after_older_versions() {
        let (base, folder, store, steps) = subfolders("crash");
        let before = everything(&folder);
        let policy = Policy::new(vec![folder.clone()]);
        let mut ends = Vec::new();
        for old in [false, true] {
            let run = store
                .apply(&policy, meta(&folder), &steps, |_| true)
                .unwrap();
            if old {
                // Version 1.4 didn't record which folders it made.
                let file = store.dir(&run.run_id).join("steps.jsonl");
                let text = fs::read_to_string(&file).unwrap();
                let mut lines = Vec::new();
                for line in text.lines() {
                    let mut line: serde_json::Value = serde_json::from_str(line).unwrap();
                    line.as_object_mut().unwrap().remove("created");
                    lines.push(line.to_string());
                }
                fs::write(&file, lines.join("\n") + "\n").unwrap();
            } else {
                crash(&store, &run.run_id, 1);
                store.recover().unwrap();
                assert_eq!(store.read_meta(&run.run_id).unwrap().moved, 4);
            }
            store.undo(&run.run_id).unwrap();
            ends.push(everything(&folder));
        }
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(ends[0], before);
        // Only the folder that was planned is known, not the one around it.
        let mut with_parent = before;
        with_parent.insert("Sorted/".into());
        assert_eq!(ends[1], with_parent);
    }

    #[test]
    fn prune_removes_only_old_runs() {
        let (base, _, store, old) = sorted("prune");
        let mut m = store.read_meta(&old).unwrap();
        m.started_at = now() - 91 * 86_400;
        store.write_meta(&m).unwrap();
        m.id = "run-new".into();
        m.started_at = now() - 89 * 86_400;
        store.write_meta(&m).unwrap();
        store.prune(0).unwrap();
        let all = store.list().unwrap().len();
        store.prune(90).unwrap();
        let left = store.list().unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((all, left.len()), (2, 1));
        assert_eq!(left[0].id, "run-new");
    }

    #[test]
    fn undo_that_fails_can_be_tried_again() {
        let (base, folder, store, id) = sorted("retry");
        // Something else took the old name.
        fs::write(folder.join("a.pdf"), b"new").unwrap();
        let first = store.undo(&id).unwrap();
        let status = store.read_meta(&id).unwrap().status;
        let error = store.changes(&id, 9).unwrap().changes[0].error.clone();
        fs::remove_file(folder.join("a.pdf")).unwrap();
        let second = store.undo(&id).unwrap();
        let content = fs::read(folder.join("a.pdf"));
        let end = store.read_meta(&id).unwrap().status;
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((first.restored, first.failed), (0, 1));
        assert_eq!(status, RunStatus::Done);
        assert!(error.unwrap().contains("already exists"));
        assert_eq!((second.restored, second.failed), (1, 0));
        assert_eq!(content.unwrap(), b"a");
        assert_eq!(end, RunStatus::Undone);
    }

    #[test]
    fn undo_includes_a_move_that_was_never_confirmed() {
        let (base, folder, store, id) = sorted("crash");
        crash(&store, &id, 1);
        let result = store.undo(&id).unwrap();
        let back = folder.join("a.pdf").exists();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((result.restored, result.failed, back), (1, 0, true));
    }

    #[test]
    fn recover_works_out_what_an_interrupted_run_did() {
        let (base, folder, store, id) = sorted("recover");
        crash(&store, &id, 1);
        store.recover().unwrap();
        let moved = store.read_meta(&id).unwrap();

        // The crash came before the move this time.
        crash(&store, &id, 1);
        fs::rename(folder.join("PDFs").join("a.pdf"), folder.join("a.pdf")).unwrap();
        store.recover().unwrap();
        let not_moved = store.read_meta(&id).unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((moved.status, moved.moved), (RunStatus::Done, 1));
        assert_eq!((not_moved.moved, not_moved.skipped), (0, 1));
    }

    #[test]
    fn undo_continues_after_an_undo_that_was_cut_off() {
        let (base, folder, store, id) = sorted("half");
        // The file was put back but the crash came before that was recorded.
        fs::rename(folder.join("PDFs").join("a.pdf"), folder.join("a.pdf")).unwrap();
        let result = store.undo(&id).unwrap();
        let status = store.read_meta(&id).unwrap().status;
        fs::remove_dir_all(&base).unwrap();
        assert_eq!((result.failed, status), (0, RunStatus::Undone));
    }
}
