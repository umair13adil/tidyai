//! Safety rules. Every step of every plan passes through [`Policy::check_plan`]
//! before it is previewed or executed.

use crate::agent::{Plan, Step};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum PolicyError {
    TooManySteps { max: usize, got: usize },
    RelativePath(PathBuf),
    ParentTraversal(PathBuf),
    OutsideAllowedFolders(PathBuf),
    InvalidName(String),
}

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManySteps { max, got } => {
                write!(f, "plan has {got} steps; the limit is {max}")
            }
            Self::RelativePath(p) => write!(f, "path must be absolute: {}", p.display()),
            Self::ParentTraversal(p) => write!(f, "path may not contain '..': {}", p.display()),
            Self::OutsideAllowedFolders(p) => {
                write!(f, "path is outside the allowed folders: {}", p.display())
            }
            Self::InvalidName(n) => write!(f, "invalid file name: {n}"),
        }
    }
}

impl std::error::Error for PolicyError {}

pub struct Policy {
    allowed_roots: Vec<PathBuf>,
    max_steps: usize,
}

impl Policy {
    pub fn new(allowed_roots: Vec<PathBuf>) -> Self {
        Self {
            allowed_roots,
            max_steps: 5_000,
        }
    }

    pub fn with_max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps;
        self
    }

    pub fn check_plan(&self, plan: &Plan) -> Result<(), PolicyError> {
        if plan.steps.len() > self.max_steps {
            return Err(PolicyError::TooManySteps {
                max: self.max_steps,
                got: plan.steps.len(),
            });
        }
        plan.steps.iter().try_for_each(|s| self.check_step(s))
    }

    pub fn check_step(&self, step: &Step) -> Result<(), PolicyError> {
        match step {
            Step::CreateFolder { path } => self.check_path(path),
            Step::Move { from, to } => {
                self.check_path(from)?;
                self.check_path(to)
            }
            Step::Rename { path, new_name } => {
                self.check_path(path)?;
                check_file_name(new_name)
            }
        }
    }

    fn check_path(&self, path: &Path) -> Result<(), PolicyError> {
        if !path.is_absolute() {
            return Err(PolicyError::RelativePath(path.to_path_buf()));
        }
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(PolicyError::ParentTraversal(path.to_path_buf()));
        }
        if !self
            .allowed_roots
            .iter()
            .any(|root| path.starts_with(root) && path != root)
        {
            return Err(PolicyError::OutsideAllowedFolders(path.to_path_buf()));
        }
        Ok(())
    }
}

fn check_file_name(name: &str) -> Result<(), PolicyError> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '\0'));
    if bad {
        Err(PolicyError::InvalidName(name.to_string()))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\Users\u\Downloads")
        } else {
            PathBuf::from("/home/u/Downloads")
        }
    }

    fn policy() -> Policy {
        Policy::new(vec![root()])
    }

    #[test]
    fn allows_moves_inside_root() {
        let step = Step::Move {
            from: root().join("a.pdf"),
            to: root().join("PDFs").join("a.pdf"),
        };
        assert!(policy().check_step(&step).is_ok());
    }

    #[test]
    fn blocks_paths_outside_root() {
        let outside = if cfg!(windows) {
            PathBuf::from(r"C:\Windows\x.dll")
        } else {
            PathBuf::from("/etc/passwd")
        };
        let step = Step::Move {
            from: root().join("a"),
            to: outside,
        };
        assert!(matches!(
            policy().check_step(&step),
            Err(PolicyError::OutsideAllowedFolders(_))
        ));
    }

    #[test]
    fn blocks_parent_traversal() {
        let step = Step::CreateFolder {
            path: root().join("..").join("escape"),
        };
        assert!(matches!(
            policy().check_step(&step),
            Err(PolicyError::ParentTraversal(_))
        ));
    }

    #[test]
    fn blocks_acting_on_the_root_itself() {
        let step = Step::Rename {
            path: root(),
            new_name: "x".into(),
        };
        assert!(policy().check_step(&step).is_err());
    }

    #[test]
    fn blocks_names_with_separators() {
        let step = Step::Rename {
            path: root().join("a.txt"),
            new_name: "../b.txt".into(),
        };
        assert!(matches!(
            policy().check_step(&step),
            Err(PolicyError::InvalidName(_))
        ));
    }

    #[test]
    fn enforces_step_limit() {
        let plan = Plan {
            summary: "x".into(),
            steps: vec![
                Step::CreateFolder {
                    path: root().join("a")
                };
                3
            ],
        };
        assert!(policy().with_max_steps(2).check_plan(&plan).is_err());
    }
}
