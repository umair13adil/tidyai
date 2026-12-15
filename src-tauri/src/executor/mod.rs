//! Applies approved, policy-checked steps to the file system.

use crate::{agent::Step, policy::Policy};
use std::{fs, io};

/// Apply a single step. Never overwrites an existing file.
///
/// The policy is checked again here because earlier steps may have changed the
/// disk since the plan was validated, for example by moving a symlink into place.
pub fn apply(policy: &Policy, step: &Step) -> io::Result<()> {
    policy
        .check_step(step)
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
    match step {
        Step::CreateFolder { path } => fs::create_dir_all(path),
        Step::Move { from, to } => {
            refuse_if_exists(to)?;
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            // TODO: fall back to copy + remove for moves across drives.
            fs::rename(from, to)
        }
        Step::Rename { path, new_name } => {
            let to = path.with_file_name(new_name);
            refuse_if_exists(&to)?;
            fs::rename(path, to)
        }
    }
}

fn refuse_if_exists(path: &std::path::Path) -> io::Result<()> {
    // `symlink_metadata` also sees broken links, which `Path::exists` reports as missing.
    match path.symlink_metadata() {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", path.display()),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn setup(name: &str) -> (PathBuf, Policy) {
        let root = std::env::temp_dir().join(format!("tidy-exec-{name}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let policy = Policy::new(vec![root.clone()]);
        (root, policy)
    }

    #[test]
    fn moves_and_renames() {
        let (root, policy) = setup("move");
        fs::write(root.join("a"), b"1").unwrap();
        let moved = apply(
            &policy,
            &Step::Move {
                from: root.join("a"),
                to: root.join("d").join("a"),
            },
        );
        let renamed = apply(
            &policy,
            &Step::Rename {
                path: root.join("d").join("a"),
                new_name: "b".into(),
            },
        );
        let content = fs::read(root.join("d").join("b"));
        fs::remove_dir_all(&root).unwrap();
        moved.unwrap();
        renamed.unwrap();
        assert_eq!(content.unwrap(), b"1");
    }

    #[test]
    fn never_overwrites() {
        let (root, policy) = setup("overwrite");
        fs::write(root.join("a"), b"1").unwrap();
        fs::write(root.join("b"), b"2").unwrap();
        let result = apply(
            &policy,
            &Step::Move {
                from: root.join("a"),
                to: root.join("b"),
            },
        );
        let content = fs::read(root.join("b")).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(content, b"2");
    }

    #[cfg(unix)]
    #[test]
    fn rechecks_links_moved_by_an_earlier_step() {
        let (base, _) = setup("recheck");
        let (allowed, outside) = (base.join("allowed"), base.join("outside"));
        fs::create_dir_all(&allowed).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, allowed.join("link")).unwrap();
        let policy = Policy::new(vec![allowed.clone()]);
        let first = Step::Rename {
            path: allowed.join("link"),
            new_name: "d".into(),
        };
        let second = Step::CreateFolder {
            path: allowed.join("d").join("x"),
        };
        // Both look safe up front, because `d` does not exist yet.
        let before = (policy.check_step(&first), policy.check_step(&second));
        let first_result = apply(&policy, &first);
        let second_result = apply(&policy, &second);
        let escaped = outside.join("x").exists();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(before, (Ok(()), Ok(())));
        first_result.unwrap();
        assert_eq!(
            second_result.unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!escaped);
    }
}
