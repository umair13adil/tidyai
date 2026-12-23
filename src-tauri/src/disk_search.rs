//! Looks for model files outside the folders that other AI tools normally use, for
//! example a download on a second drive. It reads folder and file names only, skips
//! system folders, and stops after a set time.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Smaller GGUF files are parts of other apps, not models that can plan a task.
const MIN_BYTES: u64 = 200_000_000;
const MAX_DEPTH: usize = 9;
const SKIP: &[&str] = &[
    "$recycle.bin",
    "$windows.~bt",
    "system volume information",
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "node_modules",
    ".git",
    "temp",
];

#[derive(Debug, Default, PartialEq)]
pub struct Hits {
    pub gguf: Vec<PathBuf>,
    /// Folders where Ollama keeps its models.
    pub ollama: Vec<PathBuf>,
}

/// The user's folder first, then every built-in drive on Windows. Nothing on macOS,
/// where looking around would open permission questions.
pub fn roots(home: &Path) -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        return Vec::new();
    }
    let mut out = vec![home.to_path_buf()];
    if cfg!(windows)
        && let Ok(disks) = sysinfo::Disks::new_with_refreshed_list()
    {
        out.extend(
            disks
                .iter()
                .filter(|d| !d.is_removable())
                .map(|d| d.mount_point().to_path_buf()),
        );
    }
    out
}

/// Searches level by level, so files near the top of a drive are found first.
pub fn search(roots: &[PathBuf], limit: Duration) -> Hits {
    let start = Instant::now();
    let mut hits = Hits::default();
    let mut queue: VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, depth)) = queue.pop_front() {
        if start.elapsed() > limit {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let (mut has_blobs, mut has_manifests) = (false, false);
        let mut below = Vec::new();
        for entry in entries.flatten() {
            // Links are not followed, so no folder is searched twice.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if meta.is_dir() {
                has_blobs |= name == "blobs";
                has_manifests |= name == "manifests";
                if depth < MAX_DEPTH && !SKIP.contains(&name.as_str()) && !roots.contains(&path) {
                    below.push((path, depth + 1));
                }
            } else if meta.is_file()
                && name.ends_with(".gguf")
                && meta.len() >= MIN_BYTES
                && on_this_computer(&meta)
            {
                hits.gguf.push(path);
            }
        }
        if has_blobs && has_manifests {
            hits.ollama.push(dir);
        } else {
            queue.extend(below);
        }
    }
    hits
}

/// False for files that OneDrive and similar tools would download when opened.
#[cfg(windows)]
fn on_this_computer(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) == 0
}

#[cfg(not(windows))]
fn on_this_computer(_: &fs::Metadata) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with the right size that takes no space.
    fn model(path: &Path, bytes: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path).unwrap().set_len(bytes).unwrap();
    }

    #[test]
    fn finds_models_anywhere_but_skips_system_folders() {
        let root = std::env::temp_dir().join(format!("tidy-disk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let good = root.join("AI/llms/My-Model-Q4_K_M.GGUF");
        model(&good, 5);
        model(&root.join("Windows/hidden.gguf"), 5);
        fs::create_dir_all(root.join("apps/ollama/blobs")).unwrap();
        fs::create_dir_all(root.join("apps/ollama/manifests")).unwrap();

        let small = search(std::slice::from_ref(&root), Duration::from_secs(10));
        assert_eq!(small.gguf, Vec::<PathBuf>::new(), "too small to be a model");

        fs::File::options()
            .write(true)
            .open(&good)
            .unwrap()
            .set_len(MIN_BYTES)
            .unwrap();
        // The inner folder is searched as its own root, and not a second time.
        let roots = [root.join("AI"), root.clone()];
        let hits = search(&roots, Duration::from_secs(10));
        let none = search(&roots, Duration::ZERO);
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(hits.gguf, [good]);
        assert_eq!(hits.ollama, [root.join("apps/ollama")]);
        assert_eq!(none, Hits::default(), "stops when the time is up");
    }
}
