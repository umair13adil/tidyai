//! Applies approved, policy-checked steps to the file system.

use crate::{
    agent::Step,
    empty,
    pictures::worker::{self, Job},
    policy::Policy,
};
use std::{fs, io, path::Path};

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
        Step::SaveCopy { from, to, edit } => write_new(to, |part| {
            worker::run(&Job::SaveCopy {
                from: from.clone(),
                to: part.to_path_buf(),
                edit: *edit,
            })
        }),
        Step::CleanVideo { from, to } => {
            write_new(to, |part| crate::videos::strip::save(from, part))
        }
        Step::SavePdf { pages, to } => write_new(to, |part| {
            worker::run(&Job::SavePdf {
                pages: pages.clone(),
                to: part.to_path_buf(),
            })
        }),
        Step::SaveMade { part, to } => {
            refuse_if_exists(to)?;
            fs::rename(part, to)
        }
        Step::SetFolderAside { from, to } => {
            // Something may have been saved there since the files were moved.
            if !empty::has_no_files(from) {
                return Err(io::ErrorKind::DirectoryNotEmpty.into());
            }
            refuse_if_exists(to)?;
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(from, to)
        }
        Step::SaveText { to, text } => write_new(to, |part| fs::write(part, text)),
    }
}

/// Lets `write` fill a temporary file, and gives it its real name only once it is
/// complete. A crash or a damaged picture never leaves half a file under that name.
fn write_new(to: &Path, write: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    refuse_if_exists(to)?;
    let folder = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let part = folder.join(format!(
        ".tidyai-{}-{}.tmp",
        std::process::id(),
        crate::history::now_nanos()
    ));
    let done = write(&part)
        .and_then(|()| refuse_if_exists(to))
        .and_then(|()| fs::rename(&part, to));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

/// Moves a file that TidyAI made to the recycle bin, so even an undo can be undone.
pub fn discard(policy: &Policy, step: &Step) -> io::Result<()> {
    policy
        .check_step(step)
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
    let Some(file) = step.new_file() else {
        return Ok(());
    };
    if !file.symlink_metadata()?.is_file() {
        return Err(io::Error::other("it is no longer the file TidyAI made"));
    }
    recycle(file)
}

/// Moves a file or folder to the recycle bin.
pub fn recycle(path: &Path) -> io::Result<()> {
    #[allow(unused_mut)]
    let mut bin = trash::TrashContext::default();
    // The other way asks Finder, which needs a permission prompt.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        bin.set_delete_method(DeleteMethod::NsFileManager);
    }
    bin.delete(path).map_err(io::Error::other)
}

fn refuse_if_exists(path: &Path) -> io::Result<()> {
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
