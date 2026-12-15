//! Safety rules. Every step of every plan passes through [`Policy::check_plan`]
//! before it is previewed, and [`Policy::check_step`] runs again just before each
//! step is executed.
//!
//! Paths are checked twice: as written, and after resolving symlinks, so a link
//! inside an allowed folder cannot be used to reach a location outside it.

use crate::agent::{Plan, Step};
use std::{
    io,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub enum PolicyError {
    TooManySteps { max: usize, got: usize },
    RelativePath(PathBuf),
    ParentTraversal(PathBuf),
    OutsideAllowedFolders(PathBuf),
    Unresolvable(PathBuf),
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
            Self::Unresolvable(p) => write!(f, "path could not be resolved: {}", p.display()),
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
            Step::CreateFolder { path } => {
                self.check_path(path)?;
                // Creating a folder follows a link in the last component too.
                self.check_resolved(path, path)
            }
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
        // Moving or renaming a link acts on the link itself, not its target, so
        // only the folder containing it has to resolve to an allowed location.
        self.check_resolved(path, path.parent().unwrap_or(path))
    }

    /// Check where `target` really is on disk. `shown` is the path used in errors.
    fn check_resolved(&self, shown: &Path, target: &Path) -> Result<(), PolicyError> {
        let real =
            resolve_existing(target).map_err(|_| PolicyError::Unresolvable(shown.to_path_buf()))?;
        let allowed = self
            .allowed_roots
            .iter()
            .filter_map(|root| root.canonicalize().ok())
            .any(|root| real.starts_with(root));
        if allowed {
            Ok(())
        } else {
            Err(PolicyError::OutsideAllowedFolders(shown.to_path_buf()))
        }
    }
}

/// Resolve the deepest part of `path` that exists. Anything below it is yet to be
/// created, so it cannot contain links. A broken link counts as existing and fails.
fn resolve_existing(path: &Path) -> io::Result<PathBuf> {
    for ancestor in path.ancestors() {
        match ancestor.symlink_metadata() {
            Ok(_) => return ancestor.canonicalize(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::NotFound.into())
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
        let dir = std::env::temp_dir().join(format!("tidy-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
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

    #[test]
    fn rejects_a_missing_root() {
        let missing = root().join("missing");
        let step = Step::CreateFolder {
            path: missing.join("a"),
        };
        assert!(Policy::new(vec![missing]).check_step(&step).is_err());
    }

    #[cfg(unix)]
    mod symlinks {
        use super::*;
        use std::{fs, os::unix::fs::symlink};

        /// Returns (base, allowed root, folder outside the root).
        fn setup(name: &str) -> (PathBuf, PathBuf, PathBuf) {
            let base =
                std::env::temp_dir().join(format!("tidy-link-{name}-{}", std::process::id()));
            let (allowed, outside) = (base.join("allowed"), base.join("outside"));
            fs::create_dir_all(&allowed).unwrap();
            fs::create_dir_all(&outside).unwrap();
            (base, allowed, outside)
        }

        #[test]
        fn blocks_every_operation_through_a_link() {
            let (base, allowed, outside) = setup("escape");
            symlink(&outside, allowed.join("link")).unwrap();
            let policy = Policy::new(vec![allowed.clone()]);
            let inside = allowed.join("a");
            let escaped = allowed.join("link").join("a");
            let steps = [
                Step::CreateFolder {
                    path: escaped.join("new"),
                },
                Step::CreateFolder {
                    path: allowed.join("link"),
                },
                Step::Move {
                    from: escaped.clone(),
                    to: inside.clone(),
                },
                Step::Move {
                    from: inside,
                    to: escaped.clone(),
                },
                Step::Rename {
                    path: escaped,
                    new_name: "b".into(),
                },
            ];
            let results: Vec<_> = steps.iter().map(|s| policy.check_step(s)).collect();
            fs::remove_dir_all(&base).unwrap();
            for r in results {
                assert!(matches!(r, Err(PolicyError::OutsideAllowedFolders(_))));
            }
        }

        #[test]
        fn blocks_broken_links() {
            let (base, allowed, outside) = setup("broken");
            symlink(outside.join("gone"), allowed.join("link")).unwrap();
            let result = Policy::new(vec![allowed.clone()]).check_step(&Step::CreateFolder {
                path: allowed.join("link").join("a"),
            });
            fs::remove_dir_all(&base).unwrap();
            assert!(matches!(result, Err(PolicyError::Unresolvable(_))));
        }

        #[test]
        fn allows_renaming_a_link_and_a_root_reached_through_a_link() {
            let (base, allowed, outside) = setup("ok");
            symlink(&outside, allowed.join("link")).unwrap();
            let alias = base.join("alias");
            symlink(&allowed, &alias).unwrap();
            let rename = Policy::new(vec![allowed.clone()]).check_step(&Step::Rename {
                path: allowed.join("link"),
                new_name: "renamed".into(),
            });
            let via_alias = Policy::new(vec![alias.clone()]).check_step(&Step::CreateFolder {
                path: alias.join("new"),
            });
            fs::remove_dir_all(&base).unwrap();
            assert_eq!((rename, via_alias), (Ok(()), Ok(())));
        }
    }
}
