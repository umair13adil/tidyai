//! Persistent record of every run, used for History and Undo.
//!
//! Each run is a folder under `journal/` in the app data folder:
//!
//! - `run.json` holds what the run was (title, folder, the request and the
//!   model's choice for typed requests, the trace of what happened) and its status.
//! - `steps.jsonl` is append-only. A step is written as `pending` *before* it runs
//!   and as `done`, `skipped` or `undone` after, so a crash mid-run still leaves
//!   enough on disk to undo what was done.

use crate::{agent::Step, executor, journal, policy::Policy, skills::Skill};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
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
    /// The text the user typed, for runs that came from Ask Tidy.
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub op: &'static str,
    pub detail: String,
    pub state: StepState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A run as History shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    #[serde(flatten)]
    pub meta: RunMeta,
    pub steps: Vec<StepView>,
    pub total_steps: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub run_id: String,
    pub moved: u64,
    pub new_folders: u64,
    pub skipped_in_use: u64,
    pub folder_name: String,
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

    fn append(&self, id: &str, line: &StepLine) -> io::Result<()> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir(id).join("steps.jsonl"))?;
        let mut bytes = serde_json::to_vec(line)?;
        bytes.push(b'\n');
        f.write_all(&bytes)?;
        f.sync_data()
    }

    /// Each step with its latest state, in plan order.
    fn steps(&self, id: &str) -> io::Result<Vec<(Step, StepState, Option<String>)>> {
        let file = match fs::File::open(self.dir(id).join("steps.jsonl")) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut steps: BTreeMap<usize, (Step, StepState, Option<String>)> = BTreeMap::new();
        for line in io::BufReader::new(file).lines() {
            // A crash can cut the last line short; everything before it still counts.
            let Ok(line) = serde_json::from_str::<StepLine>(&line?) else {
                continue;
            };
            match (line.step, steps.get_mut(&line.i)) {
                (Some(step), _) => {
                    steps.insert(line.i, (step, line.state, line.error));
                }
                (None, Some(entry)) => {
                    entry.1 = line.state;
                    entry.2 = line.error;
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
    pub fn apply(
        &self,
        policy: &Policy,
        mut meta: RunMeta,
        steps: &[Step],
    ) -> io::Result<RunResult> {
        meta.id = self.new_id();
        meta.status = RunStatus::Running;
        self.write_meta(&meta)?;

        let (mut moved, mut skipped, mut folders) = (0, 0, 0);
        for (i, step) in steps.iter().enumerate() {
            self.append(
                &meta.id,
                &StepLine {
                    i,
                    state: StepState::Pending,
                    step: Some(step.clone()),
                    error: None,
                },
            )?;
            let (state, error) = match executor::apply(policy, step) {
                Ok(()) => {
                    match step {
                        Step::CreateFolder { .. } => folders += 1,
                        _ => moved += 1,
                    }
                    (StepState::Done, None)
                }
                Err(e) => {
                    skipped += 1;
                    (StepState::Skipped, Some(e.to_string()))
                }
            };
            self.append(
                &meta.id,
                &StepLine {
                    i,
                    state,
                    step: None,
                    error,
                },
            )?;
        }

        meta.status = RunStatus::Done;
        meta.finished_at = Some(now());
        meta.moved = moved;
        meta.skipped = skipped;
        meta.new_folders = folders;
        let mut summary = format!("{moved} done");
        if skipped > 0 {
            summary.push_str(&format!(", {skipped} skipped"));
        }
        meta.trace.push(trace("Applied", summary));
        self.write_meta(&meta)?;
        Ok(RunResult {
            run_id: meta.id.clone(),
            moved,
            new_folders: folders,
            skipped_in_use: skipped,
            folder_name: meta.folder_name.clone(),
        })
    }

    /// Put files back, newest step first. Folders Tidy created are left in place.
    pub fn undo(&self, policy: &Policy, id: &str) -> io::Result<u64> {
        let mut meta = self.read_meta(id)?;
        if meta.status != RunStatus::Done && meta.status != RunStatus::Running {
            return Ok(0);
        }
        let steps = self.steps(id)?;
        let mut undone = 0;
        let mut failed = 0;
        for (i, (step, state, _)) in steps.iter().enumerate().rev() {
            if *state != StepState::Done {
                continue;
            }
            let Some(inverse) = journal::inverse(step) else {
                continue;
            };
            match executor::apply(policy, &inverse) {
                Ok(()) => {
                    undone += 1;
                    self.append(
                        id,
                        &StepLine {
                            i,
                            state: StepState::Undone,
                            step: None,
                            error: None,
                        },
                    )?;
                }
                Err(_) => failed += 1,
            }
        }
        meta.status = RunStatus::Undone;
        meta.undone_at = Some(now());
        let mut detail = format!("{undone} put back");
        if failed > 0 {
            detail.push_str(&format!(", {failed} could not be put back"));
        }
        meta.trace.push(trace("Undone", detail));
        self.write_meta(&meta)?;
        Ok(undone)
    }

    /// All runs, newest first, each with up to `step_limit` steps.
    pub fn list(&self, step_limit: usize) -> io::Result<Vec<RunView>> {
        let mut runs = Vec::new();
        let entries = match fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(runs),
            Err(e) => return Err(e),
        };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            let Ok(meta) = self.read_meta(&id) else {
                continue;
            };
            let steps = self.steps(&id).unwrap_or_default();
            runs.push(RunView {
                total_steps: steps.len(),
                steps: steps
                    .iter()
                    .take(step_limit)
                    .map(|(step, state, error)| view(step, *state, error.clone(), &meta.folder))
                    .collect(),
                meta,
            });
        }
        runs.sort_by_key(|b| std::cmp::Reverse(b.meta.started_at));
        Ok(runs)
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

fn rel(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn view(step: &Step, state: StepState, error: Option<String>, root: &Path) -> StepView {
    let (op, detail) = match step {
        Step::CreateFolder { path } => ("create folder", format!("{}/", rel(path, root))),
        Step::Move { from, to } => ("move", format!("{} → {}", rel(from, root), rel(to, root))),
        Step::Rename { path, new_name } => ("rename", format!("{} → {new_name}", rel(path, root))),
    };
    StepView {
        op,
        detail,
        state,
        error,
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
        let result = store.apply(&policy, meta(&folder), &steps).unwrap();
        assert_eq!(
            (result.moved, result.skipped_in_use, result.new_folders),
            (2, 1, 1)
        );
        assert!(folder.join("PDFs").join("b.pdf").exists());

        // A fresh store reads everything back from disk.
        let store = Store::new(base.join("journal"));
        let runs = store.list(10).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].total_steps, 4);
        assert_eq!(runs[0].steps[1].detail, "a.pdf → PDFs/a.pdf");
        assert_eq!(runs[0].steps[2].state, StepState::Skipped);
        assert_eq!(runs[0].meta.request.as_deref(), Some("sort my files"));
        assert_eq!(runs[0].meta.trace.last().unwrap().label, "Applied");

        assert_eq!(store.undo(&policy, &result.run_id).unwrap(), 2);
        let a_back = fs::read(folder.join("a.pdf")).unwrap();
        let runs = store.list(10).unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(a_back, b"a");
        assert_eq!(runs[0].meta.status, RunStatus::Undone);
        assert_eq!(runs[0].steps[1].state, StepState::Undone);
    }
}
