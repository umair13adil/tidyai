//! Plan types and the request -> plan -> preview loop.
//!
//! The model never touches files. It only returns a [`Plan`], which the core
//! validates with [`crate::policy`] and shows to the user before anything runs.

use crate::pictures::edit::Edit;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One concrete file operation. There is deliberately no `Delete` variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Step {
    CreateFolder {
        path: PathBuf,
    },
    Move {
        from: PathBuf,
        to: PathBuf,
    },
    Rename {
        path: PathBuf,
        new_name: String,
    },
    /// An edited copy of a picture. The original is only read.
    SaveCopy {
        from: PathBuf,
        to: PathBuf,
        edit: Edit,
    },
    /// A copy of a video without the place, date and camera stored in it.
    CleanVideo {
        from: PathBuf,
        to: PathBuf,
    },
    /// One PDF with a page for each picture.
    SavePdf {
        pages: Vec<PathBuf>,
        to: PathBuf,
    },
    /// A new text file, such as descriptions of pictures.
    SaveText {
        to: PathBuf,
        text: String,
    },
    /// A file the window made, such as a video. It is complete in `part`, next to
    /// `to`, and gets its real name.
    SaveMade {
        part: PathBuf,
        to: PathBuf,
    },
    /// Moves a folder that this run left without files to the backup folder. Never
    /// part of a plan: it is added once the files have moved.
    SetFolderAside {
        from: PathBuf,
        to: PathBuf,
    },
}

impl Step {
    /// The new file this step makes. Undo moves it to the recycle bin.
    pub fn new_file(&self) -> Option<&Path> {
        match self {
            Step::SaveCopy { to, .. }
            | Step::CleanVideo { to, .. }
            | Step::SavePdf { to, .. }
            | Step::SaveText { to, .. }
            | Step::SaveMade { to, .. } => Some(to),
            _ => None,
        }
    }

    /// The folder this step puts a file in, if that isn't the folder it is in now.
    pub fn target_folder(&self) -> Option<&Path> {
        match self {
            Step::Move { to, .. } => to.parent(),
            _ => self.new_file()?.parent(),
        }
    }
}

/// A plan proposed by the model for one user request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// One-sentence description shown above the preview.
    pub summary: String,
    pub steps: Vec<Step>,
}

impl Plan {
    /// Parse a plan from the model's JSON output.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_output() {
        let json = r#"{"summary":"Group PDFs","steps":[
            {"op":"create_folder","path":"/home/u/Downloads/PDFs"},
            {"op":"move","from":"/home/u/Downloads/a.pdf","to":"/home/u/Downloads/PDFs/a.pdf"}
        ]}"#;
        let plan = Plan::from_json(json).unwrap();
        assert_eq!(plan.steps.len(), 2);
    }

    #[test]
    fn rejects_unknown_operations() {
        let json = r#"{"summary":"x","steps":[{"op":"delete","path":"/a"}]}"#;
        assert!(Plan::from_json(json).is_err());
    }
}
