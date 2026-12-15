//! Plan types and the request -> plan -> preview loop.
//!
//! The model never touches files. It only returns a [`Plan`], which the core
//! validates with [`crate::policy`] and shows to the user before anything runs.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// One concrete file operation. There is deliberately no `Delete` variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Step {
    CreateFolder { path: PathBuf },
    Move { from: PathBuf, to: PathBuf },
    Rename { path: PathBuf, new_name: String },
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
