//! Folder reports: read-only statistics about any folder, plus a file the user
//! can share. Nothing here moves, renames or changes a file, and no AI model is
//! involved. See [`render`] for what the shared file contains.

pub mod commands;
pub(crate) mod duplicates;
pub mod render;

pub use duplicates::Duplicates;

use crate::skills;
use std::{
    collections::HashMap,
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};

/// How many entries the "largest" lists keep.
const TOP: usize = 10;
const DAY: u64 = 86_400;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub files: u64,
    pub bytes: u64,
}

impl Tally {
    fn add(&mut self, bytes: u64) {
        self.files += 1;
        self.bytes += bytes;
    }
}

#[derive(Debug, Clone)]
pub struct Row {
    pub label: String,
    pub tally: Tally,
}

#[derive(Debug, Clone)]
pub struct FileRow {
    /// Path inside the analyzed folder. Never the full path.
    pub relative: PathBuf,
    pub kind: &'static str,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub folder_name: String,
    pub created: SystemTime,
    pub total: Tally,
    pub folders: u64,
    /// Levels of folders below the analyzed one.
    pub depth: usize,
    pub hidden_files: u64,
    pub empty_files: u64,
    pub empty_folders: u64,
    /// Files and folders the system wouldn't let TidyAI read.
    pub unreadable: u64,
    /// By kind of file, largest first.
    pub types: Vec<Row>,
    /// By time since the last change, newest first.
    pub ages: Vec<Row>,
    /// Folders directly inside the analyzed one, largest first.
    pub subfolders: Vec<Row>,
    /// Files directly inside the analyzed folder.
    pub loose: Tally,
    pub largest: Vec<FileRow>,
    pub oldest: Option<FileRow>,
    pub duplicates: Duplicates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Scanning,
    Comparing,
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub phase: Phase,
    pub files: u64,
    pub bytes: u64,
}

/// A file that may have a duplicate.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub path: PathBuf,
    pub size: u64,
}

/// The kind of a file. Adds a few kinds that matter outside Downloads to the
/// ones used for sorting.
fn kind(name: &str) -> &'static str {
    if let Some(c) = skills::category(name) {
        return c;
    }
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "java" | "kt" | "swift"
        | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "go" | "rb" | "php" | "dart" | "html"
        | "css" | "scss" | "json" | "xml" | "yaml" | "yml" | "toml" | "sql" | "sh" | "ps1"
        | "bat" | "ipynb" => "Code and data",
        "ttf" | "otf" | "woff" | "woff2" => "Fonts",
        "psd" | "ai" | "fig" | "sketch" | "xd" | "blend" | "dwg" | "dxf" | "stl" | "indd" => {
            "Design files"
        }
        "db" | "sqlite" | "sqlite3" | "mdb" | "accdb" | "pst" | "ost" | "bak" => {
            "Databases and backups"
        }
        "gguf" | "safetensors" | "onnx" | "pt" | "pth" => "AI models",
        "dll" | "so" | "dylib" | "sys" | "lib" | "o" | "a" | "pdb" | "class" | "jar" | "rlib"
        | "rmeta" => "Program files",
        _ => "Other",
    }
}

const AGES: [(&str, u64); 6] = [
    ("Last 30 days", 30),
    ("1 to 6 months ago", 182),
    ("6 to 12 months ago", 365),
    ("1 to 2 years ago", 730),
    ("2 to 5 years ago", 1826),
    ("More than 5 years ago", u64::MAX),
];

fn age_bucket(now: SystemTime, modified: SystemTime) -> usize {
    // A date in the future counts as new.
    let days = now
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
        .as_secs()
        / DAY;
    AGES.iter().position(|(_, max)| days < *max).unwrap_or(5)
}

fn is_hidden(name: &str, meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        if meta.file_attributes() & HIDDEN != 0 {
            return true;
        }
    }
    let _ = meta;
    name.starts_with('.')
}

/// True for files that only exist in the cloud (OneDrive and similar). Reading
/// one would download it, so they are counted but never opened.
pub(crate) fn is_online_only(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::darwin::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        meta.st_flags() & SF_DATALESS != 0
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = meta;
        false
    }
}

/// Files with more than one hard link share their data, so an extra link takes
/// no space. Returns an id only for those files.
pub(crate) fn hard_link_id(meta: &Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.nlink() > 1).then(|| (meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

fn keep_largest(files: &mut Vec<FileRow>, limit: usize) {
    files.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.relative.cmp(&b.relative))
    });
    files.truncate(limit);
}

fn cancelled() -> io::Error {
    io::ErrorKind::Interrupted.into()
}

/// Analyze everything below `root`. Links are not followed, so the walk stays
/// inside the folder and cannot loop. Fails with `Interrupted` when `cancel` is set.
pub fn analyze(
    root: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(Progress),
) -> io::Result<Report> {
    let created = SystemTime::now();
    let mut total = Tally::default();
    let mut loose = Tally::default();
    let (mut folders, mut depth) = (0, 0);
    let (mut hidden_files, mut empty_files, mut empty_folders, mut unreadable) = (0, 0, 0, 0);
    let mut types: HashMap<&'static str, Tally> = HashMap::new();
    let mut ages = [Tally::default(); AGES.len()];
    let mut subfolders: Vec<Row> = Vec::new();
    let mut largest: Vec<FileRow> = Vec::new();
    let mut oldest: Option<FileRow> = None;
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut linked = std::collections::HashSet::new();

    // (folder, its level, index of the top-level folder it belongs to)
    let mut stack: Vec<(PathBuf, usize, Option<usize>)> = vec![(root.to_path_buf(), 0, None)];
    while let Some((dir, level, top)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if level == 0 => return Err(e),
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        let mut is_empty = true;
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return Err(cancelled());
            }
            is_empty = false;
            let Ok(entry) = entry else {
                unreadable += 1;
                continue;
            };
            let path = entry.path();
            let Ok(meta) = path.symlink_metadata() else {
                unreadable += 1;
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_string();
            if meta.is_dir() {
                if crate::empty::is_backup(&name) {
                    continue;
                }
                folders += 1;
                depth = depth.max(level + 1);
                let top = top.unwrap_or_else(|| {
                    subfolders.push(Row {
                        label: name,
                        tally: Tally::default(),
                    });
                    subfolders.len() - 1
                });
                stack.push((path, level + 1, Some(top)));
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let size = meta.len();
            let modified = meta.modified().ok();
            total.add(size);
            match top {
                Some(i) => subfolders[i].tally.add(size),
                None => loose.add(size),
            }
            hidden_files += u64::from(is_hidden(&name, &meta));
            empty_files += u64::from(size == 0);
            let kind = kind(&name);
            types.entry(kind).or_default().add(size);
            if let Some(m) = modified {
                ages[age_bucket(created, m)].add(size);
            }

            let row = || FileRow {
                relative: path.strip_prefix(root).unwrap_or(&path).to_path_buf(),
                kind,
                bytes: size,
                modified,
            };
            // Some tools write 1970 or 1980 when they don't know the date.
            let known_date =
                modified.filter(|m| *m > SystemTime::UNIX_EPOCH + Duration::from_secs(4000 * DAY));
            if let Some(m) = known_date
                && oldest
                    .as_ref()
                    .and_then(|o| o.modified)
                    .is_none_or(|o| m < o)
            {
                oldest = Some(row());
            }
            if size > 0 {
                largest.push(row());
                if largest.len() >= 1000 {
                    keep_largest(&mut largest, TOP);
                }
            }
            if size >= duplicates::MIN_BYTES
                && !is_online_only(&meta)
                && hard_link_id(&meta).is_none_or(|id| linked.insert(id))
            {
                candidates.push(Candidate { path, size });
            }
            on_progress(Progress {
                phase: Phase::Scanning,
                files: total.files,
                bytes: total.bytes,
            });
        }
        empty_folders += u64::from(is_empty && level > 0);
    }
    keep_largest(&mut largest, TOP);

    let mut types: Vec<Row> = types
        .into_iter()
        .map(|(label, tally)| Row {
            label: label.into(),
            tally,
        })
        .collect();
    for rows in [&mut types, &mut subfolders] {
        rows.sort_by(|a, b| {
            (b.tally.bytes, b.tally.files)
                .cmp(&(a.tally.bytes, a.tally.files))
                .then_with(|| a.label.cmp(&b.label))
        });
    }

    let duplicates = duplicates::find(candidates, duplicates::READ_BUDGET, cancel, |bytes| {
        on_progress(Progress {
            phase: Phase::Comparing,
            files: total.files,
            bytes,
        })
    })?;

    Ok(Report {
        folder_name: skills::folder_name(root),
        created,
        total,
        folders,
        depth,
        hidden_files,
        empty_files,
        empty_folders,
        unreadable,
        types,
        ages: AGES
            .iter()
            .zip(ages)
            .map(|((label, _), tally)| Row {
                label: (*label).into(),
                tally,
            })
            .collect(),
        subfolders,
        loose,
        largest,
        oldest,
        duplicates,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A temporary folder that is removed when the test ends.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("tidy-report-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub fn file(&self, path: &str, data: &[u8]) {
            let p = self.0.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run(t: &Temp) -> Report {
        analyze(&t.0, &AtomicBool::new(false), |_| {}).unwrap()
    }

    fn set_age(t: &Temp, path: &str, days: u64) {
        let when = SystemTime::now() - Duration::from_secs(days * DAY);
        fs::File::options()
            .write(true)
            .open(t.0.join(path))
            .unwrap()
            .set_modified(when)
            .unwrap();
    }

    #[test]
    fn counts_everything_below_the_folder() {
        let t = Temp::new("counts");
        t.file("a.jpg", &[1; 300]);
        t.file("sub/b.pdf", &[2; 200]);
        t.file("sub/deep/c.rs", &[3; 50]);
        t.file(".hidden", b"");
        fs::create_dir(t.0.join("nothing")).unwrap();
        let r = run(&t);
        assert_eq!(
            r.total,
            Tally {
                files: 4,
                bytes: 550
            }
        );
        assert_eq!((r.folders, r.depth, r.empty_folders), (3, 2, 1));
        assert_eq!((r.hidden_files, r.empty_files, r.unreadable), (1, 1, 0));
        assert_eq!(
            r.loose,
            Tally {
                files: 2,
                bytes: 300
            }
        );
        assert_eq!(r.subfolders[0].label, "sub");
        assert_eq!(r.subfolders[0].tally.bytes, 250);
        let types: Vec<&str> = r.types.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(types, ["Images", "PDFs", "Code and data", "Other"]);
        assert_eq!(r.largest[0].relative, Path::new("a.jpg"));
        assert_eq!(r.largest.len(), 3);
    }

    #[test]
    fn groups_files_by_age() {
        let t = Temp::new("ages");
        for (name, days) in [("new", 1), ("half", 100), ("old", 800)] {
            t.file(name, b"x");
            set_age(&t, name, days);
        }
        let r = run(&t);
        let counts: Vec<u64> = r.ages.iter().map(|a| a.tally.files).collect();
        assert_eq!(counts, [1, 1, 0, 0, 1, 0]);
        assert_eq!(r.oldest.unwrap().relative, Path::new("old"));
    }

    #[test]
    fn future_dates_count_as_new() {
        let now = SystemTime::now();
        assert_eq!(age_bucket(now, now + Duration::from_secs(DAY)), 0);
    }

    #[test]
    fn stops_when_cancelled() {
        let t = Temp::new("cancel");
        t.file("a", b"x");
        let e = analyze(&t.0, &AtomicBool::new(true), |_| {}).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let t = Temp::new("missing");
        assert!(analyze(&t.0.join("gone"), &AtomicBool::new(false), |_| {}).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_links_or_count_hard_links_as_duplicates() {
        let t = Temp::new("links");
        t.file("real/a.bin", &[7; 8192]);
        std::os::unix::fs::symlink(&t.0, t.0.join("loop")).unwrap();
        fs::hard_link(t.0.join("real/a.bin"), t.0.join("b.bin")).unwrap();
        let r = run(&t);
        assert_eq!((r.total.files, r.folders), (2, 1));
        assert_eq!(r.duplicates.sets, 0);
    }
}
