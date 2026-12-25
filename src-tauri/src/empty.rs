//! Folders without files: the ones a run leaves behind, and the ones an undo does.
//!
//! A folder that a run empties goes to [`BACKUP`], and undo brings it back. A folder
//! that a run created is removed by undo once nothing is in it. Nothing here deletes
//! a file: a folder is only removed while it is empty.

use std::{
    collections::{BTreeSet, HashMap},
    fs, io,
    path::{Path, PathBuf},
};

/// Holds the folders that runs emptied, directly inside the folder that was tidied.
pub const BACKUP: &str = "_tidyAI_backup";

/// Not every disk tells upper from lower case.
pub fn is_backup(name: &str) -> bool {
    name.eq_ignore_ascii_case(BACKUP)
}

/// Files the system keeps in folders that were looked at, and makes again. A
/// `desktop.ini` is not one of them: it marks folders such as Documents.
fn is_view_cache(name: &str) -> bool {
    [".ds_store", "thumbs.db"].contains(&name.to_lowercase().as_str())
}

/// What is directly in a folder.
struct Inside {
    folders: Vec<PathBuf>,
    /// Anything that isn't a folder or made by the system, also links.
    files: bool,
    view_cache: bool,
}

fn look(dir: &Path) -> io::Result<Inside> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let mut inside = Inside {
        folders: Vec::new(),
        files: false,
        view_cache: false,
    };
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.metadata()?.is_dir() {
            inside.folders.push(entry.path());
        } else if is_view_cache(&entry.file_name().to_string_lossy()) {
            inside.view_cache = true;
        } else {
            inside.files = true;
        }
    }
    Ok(inside)
}

/// Whether there are no files in `dir` at any depth. A folder that can't be read
/// doesn't count as empty.
pub fn has_no_files(dir: &Path) -> bool {
    no_files(dir, &mut HashMap::new())
}

/// `known` keeps the answers, so a folder is read once however often it is asked about.
fn no_files(dir: &Path, known: &mut HashMap<PathBuf, bool>) -> bool {
    if let Some(answer) = known.get(dir) {
        return *answer;
    }
    let answer =
        look(dir).is_ok_and(|i| !i.files && i.folders.iter().all(|folder| no_files(folder, known)));
    known.insert(dir.to_path_buf(), answer);
    answer
}

/// The folders below `root` that have no files left, given the folders that files
/// were moved out of. If everything in a parent is empty too, it is the parent.
pub fn emptied<'a>(
    root: &Path,
    left: impl IntoIterator<Item = &'a Path>,
    may_move: impl Fn(&Path) -> bool,
) -> BTreeSet<PathBuf> {
    let mut known = HashMap::new();
    let left: BTreeSet<&Path> = left.into_iter().collect();
    left.into_iter()
        .filter_map(|folder| {
            folder
                .ancestors()
                .take_while(|dir| {
                    dir.starts_with(root)
                        && *dir != root
                        && may_move(dir)
                        && no_files(dir, &mut known)
                })
                .last()
                .map(Path::to_path_buf)
        })
        .collect()
}

/// A free place in the backup folder of `root` for `folder`.
pub fn backup_place(root: &Path, folder: &Path) -> Option<PathBuf> {
    let name = folder.file_name()?.to_string_lossy();
    let backup = root.join(BACKUP);
    let mut place = backup.join(&*name);
    let mut n = 1;
    while place.symlink_metadata().is_ok() {
        n += 1;
        place = backup.join(format!("{name} ({n})"));
    }
    Some(place)
}

/// Brings a folder back from the backup folder. Files put in it meanwhile come along.
///
/// If the folder is there again, only the subfolders it lacks are made. If the backup
/// was deleted, the folder is made again.
pub fn bring_back(backup: &Path, folder: &Path) -> io::Result<()> {
    if folder.symlink_metadata().is_err() {
        if let Some(parent) = folder.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(backup, folder).is_ok() {
            return Ok(());
        }
    }
    fs::create_dir_all(folder)?;
    let Ok(inside) = look(backup) else {
        return Ok(());
    };
    for sub in &inside.folders {
        if let Some(name) = sub.file_name() {
            bring_back(sub, &folder.join(name))?;
        }
    }
    remove_if_empty(backup);
    Ok(())
}

/// Removes a folder that has nothing in it. Returns whether it did.
pub fn remove_if_empty(dir: &Path) -> bool {
    match look(dir) {
        Ok(i) if i.files || !i.folders.is_empty() => false,
        // With a file in it, even one the system made, it goes to the recycle bin.
        Ok(i) if i.view_cache => crate::executor::recycle(dir).is_ok(),
        // The system refuses this if something was added just now.
        Ok(_) => fs::remove_dir(dir).is_ok(),
        Err(_) => false,
    }
}

/// The folders that have to be made below `root` before `dir` exists.
pub fn missing(root: &Path, dir: &Path) -> Vec<PathBuf> {
    dir.ancestors()
        .take_while(|d| d.starts_with(root) && *d != root && d.symlink_metadata().is_err())
        .map(Path::to_path_buf)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str, folders: &[&str], files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tidy-empty-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for f in folders {
            fs::create_dir_all(dir.join(f)).unwrap();
        }
        for f in files {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), b"x").unwrap();
        }
        dir
    }

    #[test]
    fn finds_the_topmost_folder_without_files() {
        let d = tree(
            "top",
            &["a/b/c", "a/old", "mixed/x", "never", "kept/x"],
            &["mixed/y/.hidden", "a/b/Thumbs.db", "known/desktop.ini"],
        );
        let left = ["a/b/c", "a/b", "mixed/x", "known", "kept/x", "."].map(|f| d.join(f));
        let found = emptied(&d, left.iter().map(PathBuf::as_path), |f| {
            !f.ends_with("kept")
        });
        let expected: BTreeSet<PathBuf> = ["a", "mixed/x", "kept/x"]
            .iter()
            .map(|f| d.join(f))
            .collect();
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(found, expected);
    }

    #[test]
    fn never_removes_a_folder_with_something_in_it() {
        let d = tree("keep", &["empty", "sub/x"], &["file/desktop.ini"]);
        let removed = ["empty", "sub", "file", "missing"].map(|f| remove_if_empty(&d.join(f)));
        let left = ["empty", "sub/x", "file/desktop.ini"].map(|f| d.join(f).exists());
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(removed, [true, false, false, false]);
        assert_eq!(left, [false, true, true]);
    }

    #[test]
    fn brings_back_into_a_folder_that_is_there_again() {
        let d = tree(
            "merge",
            &["_tidyAI_backup/a/b/c", "_tidyAI_backup/a/d"],
            &["a/b/new.txt"],
        );
        bring_back(&d.join(BACKUP).join("a"), &d.join("a")).unwrap();
        // The backup of this one was deleted by hand.
        bring_back(&d.join(BACKUP).join("gone"), &d.join("gone")).unwrap();
        let there =
            ["a/b/new.txt", "a/b/c", "a/d", "gone", "_tidyAI_backup/a"].map(|f| d.join(f).exists());
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(there, [true, true, true, true, false]);
    }
}
