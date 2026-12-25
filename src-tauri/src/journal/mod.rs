//! Append-only record of every executed operation, used for undo.
//!
//! Entries are written *before* an operation runs. A later version will persist
//! the journal to the app data folder as JSON Lines so undo survives restarts.

use crate::agent::Step;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub run_id: u64,
    pub step: Step,
    pub done: bool,
}

#[derive(Debug, Default)]
pub struct Journal {
    entries: Vec<Entry>,
}

impl Journal {
    pub fn record(&mut self, run_id: u64, step: Step) -> usize {
        self.entries.push(Entry {
            run_id,
            step,
            done: false,
        });
        self.entries.len() - 1
    }

    pub fn mark_done(&mut self, index: usize) {
        if let Some(e) = self.entries.get_mut(index) {
            e.done = true;
        }
    }

    /// The steps that undo a run, in reverse order. Created folders are left out.
    pub fn undo_steps(&self, run_id: u64) -> Vec<Step> {
        self.entries
            .iter()
            .rev()
            .filter(|e| e.run_id == run_id && e.done)
            .filter_map(|e| inverse(&e.step))
            .collect()
    }
}

pub fn inverse(step: &Step) -> Option<Step> {
    match step {
        // New files are taken back by `executor::discard`, and folders by
        // `history::Store::undo`, not by another step.
        Step::CreateFolder { .. }
        | Step::SaveCopy { .. }
        | Step::CleanVideo { .. }
        | Step::SavePdf { .. }
        | Step::SaveText { .. }
        | Step::SaveMade { .. }
        | Step::SetFolderAside { .. } => None,
        Step::Move { from, to } => Some(Step::Move {
            from: to.clone(),
            to: from.clone(),
        }),
        Step::Rename { path, new_name } => {
            let old_name = path.file_name()?.to_string_lossy().into_owned();
            Some(Step::Rename {
                path: path.with_file_name(new_name),
                new_name: old_name,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn undo_reverses_moves_and_renames() {
        let mut j = Journal::default();
        let a = j.record(
            1,
            Step::Move {
                from: PathBuf::from("/r/a"),
                to: PathBuf::from("/r/d/a"),
            },
        );
        let b = j.record(
            1,
            Step::Rename {
                path: PathBuf::from("/r/d/a"),
                new_name: "b".into(),
            },
        );
        j.mark_done(a);
        j.mark_done(b);
        let undo = j.undo_steps(1);
        assert_eq!(
            undo[0],
            Step::Rename {
                path: PathBuf::from("/r/d/b"),
                new_name: "a".into()
            }
        );
        assert_eq!(
            undo[1],
            Step::Move {
                from: PathBuf::from("/r/d/a"),
                to: PathBuf::from("/r/a")
            }
        );
    }
}
