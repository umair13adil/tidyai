//! What TidyAI remembers about how someone works: the tasks they repeat in each
//! folder and how they word them. Kept in `memory.json` on this computer. People
//! can see it, switch it off and clear it in Settings.

use crate::skills::Skill;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Oldest entries are dropped after this many.
const MAX_TASKS: usize = 60;
const MAX_REQUESTS: usize = 40;
/// A task counts as a habit from this many times on.
const HABIT: u32 = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Memory {
    pub off: bool,
    pub tasks: Vec<Task>,
    pub requests: Vec<Request>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Task {
    pub folder: PathBuf,
    pub skill: Skill,
    pub count: u32,
    /// Seconds since 1970.
    pub last: u64,
}

/// Something the user typed that led to a result they used.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub folder: PathBuf,
    pub text: String,
    pub last: u64,
}

impl Memory {
    pub fn load(file: &Path) -> Self {
        fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        crate::settings::write_json(self, file)
    }

    /// Notes a task the user went through with.
    pub fn note(&mut self, folder: &Path, skill: Skill, request: Option<&str>, now: u64) {
        if self.off {
            return;
        }
        match self
            .tasks
            .iter_mut()
            .find(|t| t.folder == folder && t.skill == skill)
        {
            Some(t) => {
                t.count += 1;
                t.last = now;
            }
            None => self.tasks.push(Task {
                folder: folder.to_path_buf(),
                skill,
                count: 1,
                last: now,
            }),
        }
        if let Some(text) = request.map(str::trim).filter(|t| !t.is_empty()) {
            self.requests
                .retain(|r| r.folder != folder || !r.text.eq_ignore_ascii_case(text));
            self.requests.push(Request {
                folder: folder.to_path_buf(),
                text: text.to_string(),
                last: now,
            });
        }
        self.tasks.sort_by_key(|t| std::cmp::Reverse(t.last));
        self.tasks.truncate(MAX_TASKS);
        self.requests.sort_by_key(|r| std::cmp::Reverse(r.last));
        self.requests.truncate(MAX_REQUESTS);
    }

    /// The tasks this user repeats in this folder, most used first.
    pub fn habits(&self, folder: &Path) -> Vec<Skill> {
        let mut tasks: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| !self.off && t.folder == folder && t.count >= HABIT)
            .collect();
        tasks.sort_by_key(|t| std::cmp::Reverse((t.count, t.last)));
        tasks.into_iter().map(|t| t.skill).collect()
    }

    /// The latest requests typed for this folder, newest first.
    pub fn recent_requests(&self, folder: &Path) -> Vec<String> {
        self.requests
            .iter()
            .filter(|r| !self.off && r.folder == folder)
            .take(3)
            .map(|r| r.text.clone())
            .collect()
    }

    pub fn clear(&mut self) {
        *self = Self {
            off: self.off,
            ..Self::default()
        };
    }

    pub fn forget_folder(&mut self, folder: &Path) {
        self.tasks.retain(|t| t.folder != folder);
        self.requests.retain(|r| r.folder != folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_repeated_tasks_per_folder() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let mut m = Memory::default();
        m.note(a, Skill::SortByType, None, 1);
        assert!(m.habits(a).is_empty(), "once is not a habit");
        m.note(a, Skill::SortByType, Some("tidy up "), 2);
        for t in 3..6 {
            m.note(a, Skill::RenameScreenshots, Some("Tidy up"), t);
        }
        assert_eq!(m.habits(a), [Skill::RenameScreenshots, Skill::SortByType]);
        assert!(m.habits(b).is_empty());
        assert_eq!(m.recent_requests(a), ["Tidy up"], "same words once");

        m.off = true;
        m.note(b, Skill::SortByType, None, 7);
        assert!(m.habits(a).is_empty());
        assert!(m.tasks.iter().all(|t| t.folder == a));
        m.clear();
        assert!(m.off && m.tasks.is_empty() && m.requests.is_empty());
    }

    #[test]
    fn stays_small_and_forgets_removed_folders() {
        let mut m = Memory::default();
        for i in 0..200 {
            let f = PathBuf::from(format!("/f{i}"));
            m.note(&f, Skill::SortByType, Some("sort"), i);
        }
        assert_eq!(m.tasks.len(), MAX_TASKS);
        assert_eq!(m.requests.len(), MAX_REQUESTS);
        m.forget_folder(Path::new("/f199"));
        assert_eq!(m.tasks.len(), MAX_TASKS - 1);
    }
}
