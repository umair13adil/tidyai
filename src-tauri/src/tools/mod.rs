//! Built-in tools. Each tool gathers facts from disk for the model or the UI.

use serde::Serialize;
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Debug, Default, Serialize)]
pub struct FolderSummary {
    pub files: u64,
    pub folders: u64,
    pub total_bytes: u64,
    /// File count per lowercase extension ("" for none).
    pub by_extension: BTreeMap<String, u64>,
}

/// Summarize the top level of a folder (not recursive).
pub fn summarize(dir: &Path) -> io::Result<FolderSummary> {
    let mut s = FolderSummary::default();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_dir() {
            s.folders += 1;
        } else if meta.is_file() {
            s.files += 1;
            s.total_bytes += meta.len();
            let ext = entry
                .path()
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            *s.by_extension.entry(ext).or_default() += 1;
        }
    }
    Ok(s)
}

// TODO: organize_by_type, organize_by_date, bulk_rename, find_duplicates, find_large_files.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_a_folder() {
        let dir = std::env::temp_dir().join(format!("tidy-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.PDF"), b"1234").unwrap();
        fs::write(dir.join("b.txt"), b"12").unwrap();
        let s = summarize(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((s.files, s.folders, s.total_bytes), (2, 1, 6));
        assert_eq!(s.by_extension.get("pdf"), Some(&1));
    }
}
