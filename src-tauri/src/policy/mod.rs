//! Safety rules. Every step of every plan passes through [`Policy::check_plan`]
//! before it is previewed, and [`Policy::check_step`] runs again just before each
//! step is executed.
//!
//! Paths are checked twice: as written, and after resolving symlinks, so a link
//! inside an allowed folder cannot be used to reach a location outside it.

use crate::{
    agent::{Plan, Step},
    empty,
};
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
    KeptFolder(PathBuf),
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
            Self::KeptFolder(p) => write!(f, "folder has to stay where it is: {}", p.display()),
        }
    }
}

impl std::error::Error for PolicyError {}

pub struct Policy {
    allowed_roots: Vec<PathBuf>,
    max_steps: usize,
    /// True when putting files back: their old names are allowed as they were.
    restoring: bool,
    /// Folders that stay where they are even without files, such as Documents.
    standard_folders: Vec<PathBuf>,
}

impl Policy {
    pub fn new(allowed_roots: Vec<PathBuf>) -> Self {
        Self {
            allowed_roots,
            max_steps: 100_000,
            restoring: false,
            standard_folders: Vec::new(),
        }
    }

    /// Rules for undoing a run in `folder`. The user allowed that folder when the
    /// run was approved, so undo works even after it was removed from TidyAI. Old
    /// names are accepted even if TidyAI would not pick them itself.
    pub fn for_undo(folder: PathBuf) -> Self {
        Self {
            restoring: true,
            ..Self::new(vec![folder])
        }
    }

    pub fn with_max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps;
        self
    }

    pub fn keeping(mut self, standard_folders: Vec<PathBuf>) -> Self {
        self.standard_folders = standard_folders;
        self
    }

    /// Whether a folder without files may be moved. Not if the system or TidyAI's own
    /// settings refer to it or to a folder in it.
    pub fn may_set_aside(&self, folder: &Path) -> bool {
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let folder = real(folder);
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        !empty::is_backup(&name)
            && !self
                .allowed_roots
                .iter()
                .chain(&self.standard_folders)
                .any(|kept| real(kept).starts_with(&folder))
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
            Step::SetFolderAside { from, to } => {
                self.check_path(from)?;
                self.check_path(to)?;
                let backup = to.parent().and_then(Path::file_name).unwrap_or_default();
                if !empty::is_backup(&backup.to_string_lossy()) {
                    return Err(PolicyError::InvalidName(to.display().to_string()));
                }
                if !self.restoring && !self.may_set_aside(from) {
                    return Err(PolicyError::KeptFolder(from.clone()));
                }
                Ok(())
            }
            Step::SaveCopy { from, to, .. } | Step::CleanVideo { from, to } => {
                self.check_source(from)?;
                self.check_path(to)
            }
            Step::SavePdf { pages, to } => {
                pages.iter().try_for_each(|p| self.check_source(p))?;
                self.check_path(to)
            }
            Step::SaveText { to, .. } => self.check_path(to),
            Step::SaveMade { part, to } => {
                // Only a file TidyAI made itself, so this can't rename anything else.
                let name = part.file_name().unwrap_or_default().to_string_lossy();
                if !self.restoring && (!is_made_part(&name) || part.parent() != to.parent()) {
                    return Err(PolicyError::InvalidName(name.into_owned()));
                }
                self.check_path(part)?;
                self.check_path(to)
            }
            Step::Rename { path, new_name } => {
                self.check_path(path)?;
                if self.restoring {
                    check_one_component(new_name)
                } else {
                    check_file_name(new_name)
                }
            }
        }
    }

    /// A file that will be opened. Opening a link opens its target, so the target
    /// has to be in an allowed folder too.
    pub fn check_source(&self, path: &Path) -> Result<(), PolicyError> {
        self.check_path(path)?;
        self.check_resolved(path, path)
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

/// The least a name must satisfy: it stays in the same folder.
fn check_one_component(name: &str) -> Result<(), PolicyError> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(|c| c == '\0' || std::path::is_separator(c));
    if bad {
        Err(PolicyError::InvalidName(name.to_string()))
    } else {
        Ok(())
    }
}

/// The temporary name of a file the window is making. See [`crate::made`].
pub fn made_part_name(id: &str) -> String {
    format!("{MADE_PART}{id}.tmp")
}

pub fn is_made_part(name: &str) -> bool {
    name.starts_with(MADE_PART) && name.ends_with(".tmp")
}

const MADE_PART: &str = ".tidyai-made-";

/// Names TidyAI gives to files have to work on every system, because folders are
/// often synced. Windows is the strictest, so its rules apply everywhere.
pub fn check_file_name(name: &str) -> Result<(), PolicyError> {
    check_one_component(name)?;
    let bad_char = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    let base = name.split('.').next().unwrap_or_default().trim_end();
    if name.contains(bad_char) || name.ends_with(['.', ' ']) || is_reserved(base) {
        return Err(PolicyError::InvalidName(name.to_string()));
    }
    Ok(())
}

/// Device names that Windows does not allow as file names, with any extension.
fn is_reserved(base: &str) -> bool {
    let upper = base.to_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
        .is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
}

/// Folders that belong to the system or to installed apps. Tidying them could
/// break the computer, so they can't be added to TidyAI.
pub fn is_system_folder(path: &Path, home: &Path) -> bool {
    // A path that doesn't exist yet is resolved through its closest parent, so
    // both sides of each comparison are written the same way on Windows.
    let real = |p: &Path| {
        p.ancestors()
            .find_map(|a| {
                let found = a.canonicalize().ok()?;
                let rest = p.strip_prefix(a).ok()?;
                Some(if rest.as_os_str().is_empty() {
                    found
                } else {
                    found.join(rest)
                })
            })
            .unwrap_or_else(|| p.to_path_buf())
    };
    let (path, home) = (real(path), real(home));

    let app_data = if cfg!(windows) {
        "AppData"
    } else if cfg!(target_os = "macos") {
        "Library"
    } else {
        ".local"
    };
    if path.starts_with(home.join(app_data)) {
        return true;
    }
    // Checked first because on some systems home is inside a system folder.
    if path.starts_with(&home) {
        return false;
    }
    // The system drive, or the folder that holds every user's home.
    if home.starts_with(&path) {
        return true;
    }
    system_folders()
        .iter()
        .map(|s| real(s))
        .any(|s| path.starts_with(&s) || s.starts_with(&path))
}

#[cfg(windows)]
fn system_folders() -> Vec<PathBuf> {
    [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
    ]
    .iter()
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .filter(|p| p.is_absolute())
    .collect()
}

#[cfg(target_os = "macos")]
fn system_folders() -> Vec<PathBuf> {
    [
        "/System",
        "/Library",
        "/Applications",
        "/bin",
        "/sbin",
        "/usr",
        "/private/etc",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_folders() -> Vec<PathBuf> {
    [
        "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/opt", "/proc", "/sbin", "/sys",
        "/usr", "/var",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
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
    fn blocks_names_windows_cannot_store() {
        let try_name = |policy: &Policy, name: &str| {
            policy.check_step(&Step::Rename {
                path: root().join("a.txt"),
                new_name: name.into(),
            })
        };
        for bad in [
            "CON", "nul.txt", "com1.pdf", "a?.pdf", "a|b", "x.", "x ", "a\tb",
        ] {
            assert!(try_name(&policy(), bad).is_err(), "{bad:?}");
        }
        for good in [
            "Console.txt",
            "COM10.txt",
            "2026-11-03 Acme invoice.pdf",
            "Büro.pdf",
        ] {
            assert!(try_name(&policy(), good).is_ok(), "{good:?}");
        }
        // Undo has to give files back whatever name they had.
        let undo = Policy::for_undo(root());
        assert!(try_name(&undo, "a?.pdf").is_ok());
        assert!(try_name(&undo, "../a.pdf").is_err());
    }

    #[test]
    fn recognizes_system_folders() {
        let base = root().join("system-check");
        let home = base.join("home").join("me");
        let docs = home.join("Documents");
        std::fs::create_dir_all(&docs).unwrap();
        assert!(!is_system_folder(&docs, &home));
        assert!(!is_system_folder(&home, &home));
        assert!(is_system_folder(home.parent().unwrap(), &home));
        let system = if cfg!(windows) {
            PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        } else {
            PathBuf::from("/usr")
        };
        assert!(is_system_folder(&system, &home));
        assert!(is_system_folder(&system.join("bin"), &home));
        assert!(is_system_folder(system.ancestors().last().unwrap(), &home));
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
