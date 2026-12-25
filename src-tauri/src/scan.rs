//! Looks through a folder and everything below it. Every skill, the snapshot and
//! the recommendations work from one [`Scan`], so they all agree on what is there.
//!
//! Only names, sizes and dates are read. Links are never followed, so a scan can't
//! leave the folder or run in circles.

use crate::empty;
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A scan stops here, so a folder with millions of files can't use up the memory.
const MAX_FILES: usize = 200_000;

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// When it was made or put here. The modified date if the disk doesn't keep it.
    pub created: SystemTime,
    pub modified: SystemTime,
    /// 0 for a file directly in the scanned folder.
    pub depth: usize,
    /// Part of an app, a code project or a folder TidyAI set aside. It is counted,
    /// but never moved or renamed: one missing file can break a program.
    pub fixed: bool,
}

#[derive(Debug, Clone)]
pub struct Scan {
    pub dir: PathBuf,
    /// Loose files first, then by path.
    pub files: Vec<FileInfo>,
    /// Folders below `dir`, at any depth.
    pub folders: u64,
    /// The top folder of each app and code project.
    pub programs: Vec<PathBuf>,
    /// Folders the system wouldn't let TidyAI read.
    pub unreadable: u64,
    /// There were more files than TidyAI looks at.
    pub cut_off: bool,
}

impl Scan {
    /// Files directly in the folder.
    pub fn loose(&self) -> impl Iterator<Item = &FileInfo> {
        self.files.iter().filter(|f| f.depth == 0)
    }

    /// Files a plan may move or rename.
    pub fn movable(&self) -> impl Iterator<Item = &FileInfo> {
        self.files.iter().filter(|f| !f.fixed)
    }

    /// The path of a file inside the scanned folder.
    pub fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.dir)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// The folder directly inside the scanned one that holds this file.
    pub fn top_folder<'a>(&self, f: &'a FileInfo) -> Option<&'a str> {
        if f.depth == 0 {
            return None;
        }
        let rel = f.path.strip_prefix(&self.dir).ok()?;
        rel.components().next()?.as_os_str().to_str()
    }
}

/// `keep_going` gets the number of files so far. The scan ends with
/// [`io::ErrorKind::Interrupted`] when it returns false.
///
/// Files directly in folders named in `set_aside` count as fixed.
pub fn scan(
    dir: &Path,
    set_aside: &[&str],
    mut keep_going: impl FnMut(u64) -> bool,
) -> io::Result<Scan> {
    let mut out = Scan {
        dir: dir.to_path_buf(),
        files: Vec::new(),
        folders: 0,
        programs: Vec::new(),
        unreadable: 0,
        cut_off: false,
    };
    // Each folder with its depth and whether its files are fixed.
    let mut todo = vec![(dir.to_path_buf(), 0, false)];
    while let Some((folder, depth, mut fixed)) = todo.pop() {
        if !keep_going(out.files.len() as u64) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let listing = match list(&folder) {
            Ok(l) => l,
            Err(e) if depth == 0 => return Err(e),
            Err(_) => {
                out.unreadable += 1;
                continue;
            }
        };
        if depth > 0 && !fixed && (is_project(&listing.names) || is_app(&listing.names)) {
            fixed = true;
            out.programs.push(folder.clone());
        }
        // The user chose this folder, so its own files stay available even in a
        // project. The folders of the project are not.
        let below_fixed = fixed || (depth == 0 && is_project(&listing.names));
        for (name, meta) in listing.files {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.files.push(FileInfo {
                path: folder.join(&name),
                name,
                size: meta.len(),
                created: meta.created().unwrap_or(modified),
                modified,
                depth,
                fixed,
            });
        }
        if out.files.len() >= MAX_FILES {
            out.cut_off = true;
            break;
        }
        for name in listing.folders {
            if empty::is_backup(&name) {
                continue;
            }
            let bundle = is_bundle(&name) || is_saved_page(&name, &listing.names);
            let aside = depth == 0 && set_aside.contains(&name.as_str());
            let path = folder.join(&name);
            if bundle && !below_fixed {
                out.programs.push(path.clone());
            }
            out.folders += 1;
            todo.push((path, depth + 1, below_fixed || bundle || aside));
        }
    }
    out.files
        .sort_by_cached_key(|f| (f.depth > 0, f.path.to_string_lossy().to_lowercase()));
    Ok(out)
}

struct Listing {
    /// Every name in the folder, in lower case, also of what is left out below.
    names: HashSet<String>,
    files: Vec<(String, fs::Metadata)>,
    folders: Vec<String>,
}

/// What is directly inside `dir`, without hidden files, system files, shortcuts
/// and files that another app is still writing.
fn list(dir: &Path) -> io::Result<Listing> {
    let mut out = Listing {
        names: HashSet::new(),
        files: Vec::new(),
        folders: Vec::new(),
    };
    for entry in fs::read_dir(dir)? {
        // One unreadable entry shouldn't hide the rest.
        let Ok(entry) = entry else { continue };
        // The journal stores names as text, so a name that isn't text can't be undone.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        out.names.insert(name.to_lowercase());
        // `metadata` of an entry doesn't follow links. Links are left alone: moving
        // one is safe, but its size and date mislead.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if name.starts_with('.') || hidden(&meta) {
            continue;
        }
        if meta.is_dir() {
            out.folders.push(name);
        } else if meta.is_file() && !leave_alone(&name) {
            out.files.push((name, meta));
        }
    }
    // Firefox writes "a.pdf.part" next to an empty "a.pdf". Moving either one
    // breaks the download.
    let names = &out.names;
    out.files
        .retain(|(n, _)| !names.contains(&format!("{}.part", n.to_lowercase())));
    Ok(out)
}

#[cfg(windows)]
fn hidden(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) != 0
}

#[cfg(not(windows))]
fn hidden(_: &fs::Metadata) -> bool {
    false
}

/// Unfinished downloads and shortcuts, by extension.
const LEAVE_EXTENSIONS: &[&str] = &[
    "crdownload",
    "part",
    "partial",
    "download",
    "opdownload",
    "tmp",
    "lnk",
    "url",
    "desktop",
    "webloc",
];

const SYSTEM_FILES: &[&str] = &["desktop.ini", "thumbs.db", "icon\r"];

fn leave_alone(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_FILES.contains(&lower.as_str())
        // Office keeps "~$report.docx" next to a document that is open.
        || lower.starts_with("~$")
        || LEAVE_EXTENSIONS.contains(&extension(&lower))
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, e)| e)
}

/// A folder with source code. `names` are in lower case.
fn is_project(names: &HashSet<String>) -> bool {
    const FILES: &[&str] = &[
        ".git",
        ".svn",
        ".hg",
        "package.json",
        "cargo.toml",
        "node_modules",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "pyvenv.cfg",
        "pyproject.toml",
        "go.mod",
        "composer.json",
        "cmakelists.txt",
        "pubspec.yaml",
    ];
    FILES.iter().any(|f| names.contains(*f))
        || names
            .iter()
            .any(|n| matches!(extension(n), "sln" | "csproj" | "xcodeproj"))
}

/// A folder an app runs from: it has libraries, or a program next to its settings
/// or data. A folder with only downloaded installers is not one.
fn is_app(names: &HashSet<String>) -> bool {
    let has = |list: &[&str]| names.iter().any(|n| list.contains(&extension(n)));
    names.contains("appxmanifest.xml")
        || has(&["dll"])
        || (has(&["exe"]) && has(&["ini", "dat", "bin", "pak", "cfg", "config", "manifest"]))
}

/// Folders that a program or macOS treats as a single item.
fn is_bundle(name: &str) -> bool {
    matches!(
        extension(&name.to_lowercase()),
        "app" | "bundle" | "framework" | "photoslibrary" | "musiclibrary" | "xcodeproj" | "rtfd"
    )
}

/// Browsers save "Page.html" with its pictures in "Page_files".
fn is_saved_page(folder: &str, siblings: &HashSet<String>) -> bool {
    folder
        .to_lowercase()
        .strip_suffix("_files")
        .is_some_and(|page| {
            siblings.contains(&format!("{page}.html")) || siblings.contains(&format!("{page}.htm"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tidy-scan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for f in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        dir
    }

    #[test]
    fn finds_files_at_every_depth() {
        let dir = tree("deep", &["z.pdf", "a/b/c/d/deep.jpg", "a/one.txt"]);
        let s = scan(&dir, &[], |_| true).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let names: Vec<_> = s.files.iter().map(|f| (f.name.as_str(), f.depth)).collect();
        assert_eq!(names, [("z.pdf", 0), ("deep.jpg", 4), ("one.txt", 1)]);
        assert_eq!(s.folders, 4);
        assert_eq!(s.top_folder(&s.files[1]), Some("a"));
        assert_eq!(s.top_folder(&s.files[0]), None);
        assert_eq!(s.movable().count(), 3);
    }

    #[test]
    fn counts_programs_but_keeps_them_whole() {
        let dir = tree(
            "programs",
            &[
                "my-app/package.json",
                "my-app/src/logo.png",
                "Player/player.exe",
                "Player/settings.ini",
                "Player/skins/dark.png",
                "Setups/ChromeSetup.exe",
                "Page.html",
                "Page_files/photo.jpg",
                "Aside/copy.pdf",
                "Trip/photo.jpg",
            ],
        );
        let s = scan(&dir, &["Aside"], |_| true).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.files.len(), 10);
        let movable: Vec<_> = s.movable().map(|f| f.name.as_str()).collect();
        assert_eq!(movable, ["Page.html", "ChromeSetup.exe", "photo.jpg"]);
        assert_eq!(s.programs.len(), 3, "{:?}", s.programs);
    }

    #[test]
    fn keeps_the_folders_of_a_chosen_project_whole() {
        let dir = tree("project", &["package.json", "notes.pdf", "src/icon.png"]);
        let s = scan(&dir, &[], |_| true).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.movable().count(), 2, "only its own loose files");
    }

    #[test]
    fn leaves_unfinished_downloads_and_shortcuts() {
        let dir = tree(
            "leave",
            &[
                "in/movie.mkv.crdownload",
                "in/big.pdf",
                "in/big.pdf.part",
                "in/~$report.docx",
                "in/App.lnk",
                "in/report.docx",
                ".hidden/secret.pdf",
            ],
        );
        let s = scan(&dir, &[], |_| true).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let names: Vec<_> = s.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["report.docx"]);
    }

    #[test]
    fn can_be_stopped() {
        let dir = tree("stop", &["a.pdf"]);
        let e = scan(&dir, &[], |_| false).unwrap_err();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_links() {
        let dir = tree("links", &["real/a.pdf"]);
        std::os::unix::fs::symlink(&dir, dir.join("real/loop")).unwrap();
        let s = scan(&dir, &[], |_| true).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.files.len(), 1);
    }
}
