//! Built-in skills. Each one reads a folder and either expands into a concrete
//! [`Plan`] of file operations or returns a read-only list. They need no model,
//! so they work while the model is still downloading; the model only picks which
//! skill fits a typed request (see [`crate::llm`]).

use crate::{
    agent::{Plan, Step},
    content, naming,
    report::{Candidate, duplicates::MIN_BYTES, hard_link_id, is_online_only},
};
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    SortByType,
    GroupByMonth,
    RenameScreenshots,
    /// Needs the AI model, so its plan is built by `build_names`.
    RenameByContent,
    /// Reads files in full, so its plan is built by `build_duplicates`.
    FindDuplicates,
    LargestFiles,
    OldestFiles,
    /// Anything done on the Images screen. Planned in `pictures`, never suggested.
    Pictures,
}

impl Skill {
    pub const ALL: [Skill; 7] = [
        Skill::SortByType,
        Skill::GroupByMonth,
        Skill::LargestFiles,
        Skill::OldestFiles,
        Skill::RenameScreenshots,
        Skill::RenameByContent,
        Skill::FindDuplicates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Skill::SortByType => "Sort by file type",
            Skill::GroupByMonth => "Group by month",
            Skill::RenameScreenshots => "Rename screenshots by date",
            Skill::RenameByContent => "Rename documents by content",
            Skill::FindDuplicates => "Find duplicate files",
            Skill::LargestFiles => "Largest files",
            Skill::OldestFiles => "Oldest files",
            Skill::Pictures => "Images",
        }
    }

    pub fn read_only(self) -> bool {
        matches!(self, Skill::LargestFiles | Skill::OldestFiles)
    }
}

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: SystemTime,
}

/// Files directly inside `dir`. Hidden files, system files, shortcuts and files
/// that another app is still writing are skipped.
pub fn list_files(dir: &Path) -> io::Result<Vec<FileInfo>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        // The journal stores names as text, so a name that isn't text can't be undone.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || leave_alone(&name) {
            continue;
        }
        // Links are left alone: moving one is safe, but its size and date mislead.
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !meta.is_file() || hidden(&meta) {
            continue;
        }
        out.push(FileInfo {
            path: entry.path(),
            name,
            size: meta.len(),
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    // Firefox writes "a.pdf.part" next to an empty "a.pdf". Moving either one
    // breaks the download.
    out.retain(|f| {
        let mut part = f.path.clone().into_os_string();
        part.push(".part");
        !Path::new(&part).exists()
    });
    out.sort_by_key(|a| a.name.to_lowercase());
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

fn leave_alone(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_FILES.contains(&lower.as_str())
        // Office keeps "~$report.docx" next to a document that is open.
        || lower.starts_with("~$")
        || Path::new(&lower)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| LEAVE_EXTENSIONS.contains(&e))
}

const SYSTEM_FILES: &[&str] = &["desktop.ini", "thumbs.db", "icon\r"];

/// The folder a file goes to when sorting by type, or None to leave it.
pub fn category(name: &str) -> Option<&'static str> {
    let ext = Path::new(name)
        .extension()?
        .to_string_lossy()
        .to_lowercase();
    let c = match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "bmp" | "tif" | "tiff"
        | "svg" | "raw" | "cr2" | "nef" | "arw" | "dng" => "Images",
        "pdf" => "PDFs",
        "exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "msix" | "apk" => "Installers",
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "pages" | "xls" | "xlsx" | "ods"
        | "csv" | "numbers" | "ppt" | "pptx" | "odp" | "key" | "epub" => "Documents",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "iso" => "Archives",
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" => "Videos",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "wma" => "Audio",
        _ => return None,
    };
    Some(c)
}

const CATEGORY_ORDER: [&str; 7] = [
    "Images",
    "PDFs",
    "Installers",
    "Documents",
    "Archives",
    "Videos",
    "Audio",
];

/// The date and time in a screenshot's name, as "YYYY-MM-DD HH.MM.SS".
/// Handles "Screenshot 2026-12-01 at 09.14.22", "Screen Shot 2026-12-01 at
/// 9.14.22 PM" and "Screenshot_2026-12-01-09-14-22".
fn time_in_name(name: &str) -> Option<String> {
    let stem = Path::new(name).file_stem()?.to_string_lossy().to_string();
    let b = stem.as_bytes();
    let start = (0..b.len().saturating_sub(9)).find(|&i| {
        let w = &b[i..i + 10];
        w.iter().enumerate().all(|(j, c)| {
            if j == 4 || j == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    })?;
    let date = chrono::NaiveDate::parse_from_str(&stem[start..start + 10], "%Y-%m-%d").ok()?;
    let rest = &stem[start + 10..];
    let nums: Vec<u32> = rest
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .take(3)
        .filter_map(|p| p.parse().ok())
        .collect();
    let [mut h, m, sec] = nums[..] else {
        return None;
    };
    let upper = rest.to_uppercase();
    if upper.contains("PM") && h < 12 {
        h += 12;
    } else if upper.contains("AM") && h == 12 {
        h = 0;
    }
    let dt = date.and_hms_opt(h, m, sec)?;
    Some(dt.format("%Y-%m-%d %H.%M.%S").to_string())
}

fn is_screenshot(name: &str) -> bool {
    let lower = name.to_lowercase();
    let image = matches!(category(name), Some("Images"));
    image
        && (lower.starts_with("screenshot")
            || lower.starts_with("screen shot")
            || lower.starts_with("scr_")
            || lower.starts_with("capture"))
}

// ------------------------------------------------------------------ snapshot ---

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeCount {
    pub label: String,
    pub count: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSnapshot {
    pub name: String,
    pub path: PathBuf,
    pub files: u64,
    pub total_bytes: u64,
    pub oldest: Option<String>,
    pub summary: String,
    pub by_type: Vec<TypeCount>,
}

pub fn snapshot(dir: &Path) -> io::Result<FolderSnapshot> {
    let files = list_files(dir)?;
    let name = folder_name(dir);
    let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
    for f in &files {
        *counts
            .entry(category(&f.name).unwrap_or("Other"))
            .or_default() += 1;
    }
    let by_type: Vec<TypeCount> = CATEGORY_ORDER
        .iter()
        .chain(std::iter::once(&"Other"))
        .filter_map(|c| {
            counts.get(c).map(|n| TypeCount {
                label: (*c).to_string(),
                count: *n,
            })
        })
        .collect();
    let oldest = files.iter().map(|f| f.modified).min();

    let mut top: Vec<&TypeCount> = by_type.iter().filter(|t| t.label != "Other").collect();
    top.sort_by_key(|b| std::cmp::Reverse(b.count));
    let top: Vec<String> = top
        .iter()
        .take(3)
        .map(|t| match t.label.as_str() {
            "PDFs" => "PDFs".to_string(),
            l => l.to_lowercase(),
        })
        .collect();
    let summary = match (top.len(), oldest) {
        (0, _) => String::new(),
        (_, Some(t)) => format!(
            "Most are {}. The oldest is from {}.",
            join_and(&top),
            local(t).year()
        ),
        _ => format!("Most are {}.", join_and(&top)),
    };

    Ok(FolderSnapshot {
        name,
        path: dir.to_path_buf(),
        files: files.len() as u64,
        total_bytes: files.iter().map(|f| f.size).sum(),
        oldest: oldest.map(|t| local(t).format("%B %Y").to_string()),
        summary,
        by_type,
    })
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn local(t: SystemTime) -> DateTime<Local> {
    DateTime::<Local>::from(t)
}

pub fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| dir.display().to_string())
}

// ------------------------------------------------------------------ suggestions ---

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: Skill,
    pub title: String,
    pub detail: String,
    pub read_only: bool,
    /// The user does this often in this folder.
    pub habit: bool,
}

/// "1 file", "1,204 files".
pub fn count_of(n: u64, noun: &str) -> String {
    format!("{} {noun}{}", thousands(n), if n == 1 { "" } else { "s" })
}

/// Up to six suggestions that would actually do something in this folder. The
/// user's `habits` come first.
pub fn suggestions(dir: &Path, habits: &[Skill]) -> io::Result<Vec<Suggestion>> {
    let files = list_files(dir)?;
    let mut out = Vec::new();
    let sort = build(dir, Skill::SortByType, &files);
    if sort.moves > 0 {
        out.push(Suggestion {
            id: Skill::SortByType,
            title: "Sort by file type".into(),
            detail: format!(
                "{} into {}",
                count_of(sort.moves, "file"),
                count_of(sort.groups.len() as u64, "folder")
            ),
            read_only: false,
            habit: false,
        });
    }
    let shots = files.iter().filter(|f| is_screenshot(&f.name)).count() as u64;
    if shots > 0 {
        out.push(Suggestion {
            id: Skill::RenameScreenshots,
            title: "Rename screenshots by date".into(),
            detail: format!("{} screenshots", thousands(shots)),
            read_only: false,
            habit: false,
        });
    }
    let unclear = documents(&files)
        .iter()
        .filter(|f| naming::unclear(&f.name))
        .count() as u64;
    if unclear > 0 {
        out.push(Suggestion {
            id: Skill::RenameByContent,
            title: "Rename documents by content".into(),
            detail: format!(
                "{} with unclear {} · uses the AI model",
                thousands(unclear),
                if unclear == 1 { "name" } else { "names" }
            ),
            read_only: false,
            habit: false,
        });
    }
    let years: HashSet<i32> = files.iter().map(|f| local(f.modified).year()).collect();
    if files.len() > 20 && years.len() > 1 {
        let (lo, hi) = (years.iter().min().unwrap(), years.iter().max().unwrap());
        out.push(Suggestion {
            id: Skill::GroupByMonth,
            title: "Group by month".into(),
            detail: format!("Folders for {lo} to {hi}"),
            read_only: false,
            habit: false,
        });
    }
    if may_have_duplicates(dir, &files) {
        out.push(Suggestion {
            id: Skill::FindDuplicates,
            title: "Find duplicate files".into(),
            detail: "Exact copies only · includes subfolders".into(),
            read_only: false,
            habit: false,
        });
    }
    if !files.is_empty() {
        let mut sizes: Vec<u64> = files.iter().map(|f| f.size).collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        let n = sizes.len().min(20);
        out.push(Suggestion {
            id: Skill::LargestFiles,
            title: "Show the largest files".into(),
            detail: format!(
                "Top {n} use {} · read only",
                human_bytes(sizes[..n].iter().sum())
            ),
            read_only: true,
            habit: false,
        });
    }
    if habits.contains(&Skill::OldestFiles) && !files.is_empty() {
        out.push(Suggestion {
            id: Skill::OldestFiles,
            title: "Show the oldest files".into(),
            detail: "Read only".into(),
            read_only: true,
            habit: false,
        });
    }
    for s in &mut out {
        s.habit = habits.contains(&s.id);
    }
    out.sort_by_key(|s| {
        habits
            .iter()
            .position(|h| *h == s.id)
            .unwrap_or(habits.len())
    });
    out.truncate(6);
    Ok(out)
}

// ------------------------------------------------------------------ plans ---

/// One file in the preview.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Position of this change in the plan's steps. None in read-only lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The name it wanted was taken, so it gets a number.
    pub clash: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanGroup {
    pub folder: String,
    pub count: u64,
    /// Every file in the group, so nothing runs that the user could not see.
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BeforeFile {
    pub name: String,
    pub size: String,
}

/// What the preview screen shows. `plan` holds the real steps.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    pub skill: Skill,
    pub title: String,
    pub label: String,
    pub folder_name: String,
    pub moves: u64,
    pub new_folders: u64,
    pub unchanged: u64,
    pub before: Vec<BeforeFile>,
    pub before_total: u64,
    pub groups: Vec<PlanGroup>,
    #[serde(skip)]
    pub plan: Plan,
    /// Something the user should know about files that are not in the plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The style of the new names, when the user can change it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub naming: Option<naming::Style>,
}

pub fn build_for(dir: &Path, skill: Skill) -> io::Result<Built> {
    let files = list_files(dir)?;
    Ok(build(dir, skill, &files))
}

fn build(dir: &Path, skill: Skill, files: &[FileInfo]) -> Built {
    let folder_name = folder_name(dir);
    let mut built = Built {
        skill,
        title: String::new(),
        label: skill.label().to_string(),
        folder_name: folder_name.clone(),
        moves: 0,
        new_folders: 0,
        unchanged: files.len() as u64,
        before: files
            .iter()
            .take(7)
            .map(|f| BeforeFile {
                name: f.name.clone(),
                size: human_bytes(f.size),
            })
            .collect(),
        before_total: files.len() as u64,
        groups: Vec::new(),
        plan: Plan {
            summary: String::new(),
            steps: Vec::new(),
        },
        note: None,
        naming: None,
    };

    match skill {
        Skill::LargestFiles | Skill::OldestFiles => {
            let mut sorted: Vec<&FileInfo> = files.iter().collect();
            if skill == Skill::LargestFiles {
                sorted.sort_by_key(|b| std::cmp::Reverse(b.size));
            } else {
                sorted.sort_by_key(|a| a.modified);
            }
            sorted.truncate(20);
            let total: u64 = sorted.iter().map(|f| f.size).sum();
            built.title = format!("{} in {folder_name}", skill.label());
            let heading = if skill == Skill::LargestFiles {
                format!("Largest {} files, {}", sorted.len(), human_bytes(total))
            } else {
                format!("Oldest {} files", sorted.len())
            };
            built.groups.push(PlanGroup {
                folder: heading,
                count: sorted.len() as u64,
                items: sorted
                    .iter()
                    .map(|f| Item {
                        step: None,
                        clash: false,
                        name: f.name.clone(),
                        note: Some(if skill == Skill::LargestFiles {
                            human_bytes(f.size)
                        } else {
                            local(f.modified).format("%-d %b %Y").to_string()
                        }),
                    })
                    .collect(),
            });
            built.plan.summary = built.title.clone();
        }
        Skill::SortByType | Skill::GroupByMonth => {
            let mut planner = Planner::new(dir);
            let mut groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
            for f in files {
                let folder = match skill {
                    Skill::SortByType => match category(&f.name) {
                        Some(c) => c.to_string(),
                        None => continue,
                    },
                    _ => local(f.modified).format("%Y-%m").to_string(),
                };
                let target_dir = dir.join(&folder);
                planner.ensure_folder(&target_dir);
                let target = planner.free_name(&target_dir, &f.name);
                let new_name = target.file_name().unwrap().to_string_lossy().to_string();
                let clash = new_name != f.name;
                let item = Item {
                    step: Some(planner.steps.len()),
                    name: new_name,
                    note: clash.then(|| format!("was {}", f.name)),
                    clash,
                };
                planner.steps.push(Step::Move {
                    from: f.path.clone(),
                    to: target,
                });
                groups.entry(folder).or_default().push(item);
            }
            let mut ordered: Vec<(String, Vec<Item>)> = groups.into_iter().collect();
            if skill == Skill::SortByType {
                ordered.sort_by_key(|(k, _)| CATEGORY_ORDER.iter().position(|c| c == k));
            } else {
                ordered.reverse();
            }
            built.groups = ordered
                .into_iter()
                .map(|(folder, items)| PlanGroup {
                    count: items.len() as u64,
                    items,
                    folder,
                })
                .collect();
            built.moves = planner.moves();
            built.new_folders = planner.new_folders;
            built.unchanged = files.len() as u64 - built.moves;
            built.title = match skill {
                Skill::SortByType => format!("Sort {folder_name} by file type"),
                _ => format!("Group {folder_name} by month"),
            };
            built.plan = Plan {
                summary: built.title.clone(),
                steps: planner.steps,
            };
        }
        Skill::RenameByContent | Skill::FindDuplicates | Skill::Pictures => {}
        Skill::RenameScreenshots => {
            let mut planner = Planner::new(dir);
            let mut items = Vec::new();
            for f in files.iter().filter(|f| is_screenshot(&f.name)) {
                let ext = Path::new(&f.name)
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default();
                // Prefer the time already in the name: it is exact, while the
                // modified time changes when a file is copied or synced.
                let when = time_in_name(&f.name)
                    .unwrap_or_else(|| local(f.modified).format("%Y-%m-%d %H.%M.%S").to_string());
                let wanted = format!("Screenshot {when}{ext}");
                if wanted == f.name {
                    continue;
                }
                let target = planner.free_name(dir, &wanted);
                let new_name = target.file_name().unwrap().to_string_lossy().to_string();
                items.push(Item {
                    step: Some(planner.steps.len()),
                    clash: new_name != wanted,
                    name: new_name.clone(),
                    note: Some(format!("was {}", f.name)),
                });
                planner.steps.push(Step::Rename {
                    path: f.path.clone(),
                    new_name,
                });
            }
            built.moves = planner.moves();
            built.unchanged = files.len() as u64 - built.moves;
            built.title = format!("Rename screenshots in {folder_name} by date");
            if !items.is_empty() {
                built.groups.push(PlanGroup {
                    folder: "Screenshots".into(),
                    count: items.len() as u64,
                    items,
                });
            }
            built.plan = Plan {
                summary: built.title.clone(),
                steps: planner.steps,
            };
        }
    }
    built
}

/// Documents to name by content, unclear names first. If all names are clear, the
/// user asked for it, so all documents count.
pub fn documents(files: &[FileInfo]) -> Vec<FileInfo> {
    let docs = files.iter().filter(|f| content::readable(&f.name));
    let (unclear, clear): (Vec<_>, Vec<_>) = docs.cloned().partition(|f| naming::unclear(&f.name));
    if unclear.is_empty() { clear } else { unclear }
}

/// A rename plan from what the AI model found in each document.
pub fn build_names(
    dir: &Path,
    files: &[FileInfo],
    named: &[(FileInfo, naming::Facts)],
    style: naming::Style,
) -> Built {
    let mut built = build(dir, Skill::RenameByContent, files);
    let mut planner = Planner::new(dir);
    let mut items = Vec::new();
    for (f, facts) in named {
        let ext = Path::new(&f.name)
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        let wanted = naming::file_name(facts, style, &ext);
        if wanted == f.name {
            continue;
        }
        let target = planner.free_name(dir, &wanted);
        let new_name = target.file_name().unwrap().to_string_lossy().to_string();
        items.push(Item {
            step: Some(planner.steps.len()),
            clash: new_name != wanted,
            name: new_name.clone(),
            note: Some(format!("was {}", f.name)),
        });
        planner.steps.push(Step::Rename {
            path: f.path.clone(),
            new_name,
        });
    }
    built.moves = planner.moves();
    built.unchanged = files.len() as u64 - built.moves;
    built.title = format!("Rename documents in {} by content", built.folder_name);
    if !items.is_empty() {
        built.groups.push(PlanGroup {
            folder: "Documents".into(),
            count: items.len() as u64,
            items,
        });
    }
    built.plan = Plan {
        summary: built.title.clone(),
        steps: planner.steps,
    };
    built
}

/// Where extra copies go, so the user can look before deleting them.
pub const REVIEW_FOLDER: &str = "Duplicates to review";

/// Quick guess for the suggestions: two files of one size, or subfolders to check.
fn may_have_duplicates(dir: &Path, files: &[FileInfo]) -> bool {
    let mut sizes = HashSet::new();
    files
        .iter()
        .any(|f| f.size >= MIN_BYTES && !sizes.insert(f.size))
        || (!files.is_empty() && !subfolders(dir).is_empty())
}

/// Files below `dir` that may have copies. Links, hidden files, files only in the
/// cloud, and folders of apps and code projects are left out: moving one file out
/// of a program can break it.
pub(crate) fn duplicate_candidates(dir: &Path, cancel: &AtomicBool) -> io::Result<Vec<Candidate>> {
    let mut out = Vec::new();
    let mut linked = HashSet::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(d) = folders.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let files = match list_files(&d) {
            Ok(f) => f,
            Err(e) if d == dir => return Err(e),
            Err(_) => continue,
        };
        for f in files {
            let Ok(meta) = f.path.symlink_metadata() else {
                continue;
            };
            let same_data = hard_link_id(&meta).is_some_and(|id| !linked.insert(id));
            if f.size >= MIN_BYTES && !is_online_only(&meta) && !same_data {
                out.push(Candidate {
                    path: f.path,
                    size: f.size,
                });
            }
        }
        folders.extend(subfolders(&d));
    }
    Ok(out)
}

pub(crate) fn subfolders(dir: &Path) -> Vec<PathBuf> {
    const PROGRAM: &[&str] = &[
        ".git",
        "package.json",
        "cargo.toml",
        "node_modules",
        "pom.xml",
        "build.gradle",
        "pyvenv.cfg",
        "appxmanifest.xml",
    ];
    let program = |d: &Path| {
        fs::read_dir(d).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                PROGRAM.contains(&name.as_str())
                    || name.ends_with(".dll")
                    || name.ends_with(".sln")
                    || name.ends_with(".xcodeproj")
            })
        })
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // `metadata` of an entry doesn't follow links.
            e.metadata().is_ok_and(|m| m.is_dir() && !hidden(&m))
                && !name.starts_with('.')
                && !name.ends_with(".app")
                && name != REVIEW_FOLDER
        })
        .map(|e| e.path())
        .filter(|p| !program(p))
        .collect()
}

/// Moves every copy but one of each set to the review folder.
pub(crate) fn build_duplicates(dir: &Path, sets: Vec<Vec<Candidate>>, checked: u64) -> Built {
    let mut built = build(dir, Skill::FindDuplicates, &[]);
    let review = dir.join(REVIEW_FOLDER);
    let relative = |p: &Path| p.strip_prefix(dir).unwrap_or(p).display().to_string();
    let mut planner = Planner::new(dir);
    let mut wasted = 0;
    for mut set in sets {
        set.sort_by_cached_key(|c| keep_order(dir, &c.path));
        let Some((keep, extra)) = set.split_first() else {
            continue;
        };
        planner.ensure_folder(&review);
        let mut items = Vec::new();
        for c in extra {
            wasted += c.size;
            let name = c.path.file_name().unwrap_or_default().to_string_lossy();
            let to = planner.free_name(&review, &name);
            items.push(Item {
                step: Some(planner.steps.len()),
                name: relative(&c.path),
                note: Some(human_bytes(c.size)),
                // Copies often share a name. A number in the review folder is fine.
                clash: false,
            });
            planner.steps.push(Step::Move {
                from: c.path.clone(),
                to,
            });
        }
        built.groups.push(PlanGroup {
            folder: relative(&keep.path),
            count: items.len() as u64,
            items,
        });
    }
    built.moves = planner.moves();
    built.new_folders = planner.new_folders;
    built.before_total = checked;
    built.unchanged = checked.saturating_sub(built.moves);
    built.title = format!("Move duplicates in {} aside", built.folder_name);
    built.note = Some(format!(
        "The extra copies use {}. They go to the folder \u{201c}{REVIEW_FOLDER}\u{201d}, where you can check them and delete them yourself.",
        human_bytes(wasted)
    ));
    built.plan = Plan {
        summary: built.title.clone(),
        steps: planner.steps,
    };
    built
}

/// The copy to keep sorts first: not named like a copy, closest to the top, then
/// the oldest.
fn keep_order(dir: &Path, path: &Path) -> (bool, usize, SystemTime, PathBuf) {
    let modified = fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::now());
    let depth = path.strip_prefix(dir).unwrap_or(path).components().count();
    (named_like_a_copy(path), depth, modified, path.to_path_buf())
}

/// "photo (1).jpg", "photo - Copy.jpg", "Copy of photo.jpg", "photo copy 2.jpg".
fn named_like_a_copy(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let base = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let numbered = stem.ends_with(')')
        && stem.rsplit_once(" (").is_some_and(|(_, n)| {
            let n = n.trim_end_matches(')');
            !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
        });
    numbered || stem.starts_with("copy of ") || base.trim_end().ends_with(" copy")
}

/// The plan's steps minus the ones the user unticked, and minus folders that no
/// remaining step needs.
pub fn without(steps: &[Step], excluded: &HashSet<usize>) -> Vec<Step> {
    let kept: Vec<&Step> = steps
        .iter()
        .enumerate()
        .filter(|(i, _)| !excluded.contains(i))
        .map(|(_, s)| s)
        .collect();
    let used: HashSet<&Path> = kept.iter().filter_map(|s| s.target_folder()).collect();
    kept.into_iter()
        .filter(|s| !matches!(s, Step::CreateFolder { path } if !used.contains(path.as_path())))
        .cloned()
        .collect()
}

/// Tracks names already taken on disk or earlier in the plan, so no step ever
/// targets an existing file. Clashes get " (2)", " (3)" and so on.
pub(crate) struct Planner {
    taken: HashSet<PathBuf>,
    created: HashSet<PathBuf>,
    pub(crate) steps: Vec<Step>,
    pub(crate) new_folders: u64,
}

impl Planner {
    pub(crate) fn new(_dir: &Path) -> Self {
        Self {
            taken: HashSet::new(),
            created: HashSet::new(),
            steps: Vec::new(),
            new_folders: 0,
        }
    }

    pub(crate) fn ensure_folder(&mut self, path: &Path) {
        if self.created.insert(path.to_path_buf()) && !path.exists() {
            self.new_folders += 1;
            self.steps.push(Step::CreateFolder {
                path: path.to_path_buf(),
            });
        }
    }

    pub(crate) fn free_name(&mut self, dir: &Path, name: &str) -> PathBuf {
        let p = Path::new(name);
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let mut candidate = dir.join(name);
        let mut n = 2;
        while self.taken.contains(&key(&candidate)) || candidate.symlink_metadata().is_ok() {
            candidate = dir.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        self.taken.insert(key(&candidate));
        candidate
    }

    pub(crate) fn moves(&self) -> u64 {
        self.steps
            .iter()
            .filter(|s| !matches!(s, Step::CreateFolder { .. }))
            .count() as u64
    }
}

/// Windows and macOS file systems usually ignore case, so "A.pdf" and "a.pdf" clash.
fn key(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

pub fn human_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e7 {
        format!("{:.0} MB", b / 1e6)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tidy-skills-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for f in files {
            fs::write(dir.join(f), b"x").unwrap();
        }
        dir
    }

    #[test]
    fn sorts_by_type_and_avoids_clashes() {
        let dir = folder(
            "sort",
            &["a.pdf", "b.PNG", "notes", "setup.exe", ".hidden.pdf"],
        );
        fs::create_dir_all(dir.join("PDFs")).unwrap();
        fs::write(dir.join("PDFs").join("a.pdf"), b"old").unwrap();
        let built = build_for(&dir, Skill::SortByType).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(built.moves, 3);
        assert_eq!(built.unchanged, 1, "the file with no extension stays");
        assert_eq!(built.new_folders, 2, "PDFs already exists");
        let clashes: Vec<&Item> = built
            .groups
            .iter()
            .flat_map(|g| &g.items)
            .filter(|i| i.clash)
            .collect();
        assert_eq!(clashes.len(), 1);
        assert_eq!(clashes[0].name, "a (2).pdf");
        assert_eq!(clashes[0].note.as_deref(), Some("was a.pdf"));
        assert_eq!(built.groups[0].folder, "Images");
        assert!(built.plan.steps.iter().any(|s| matches!(
            s,
            Step::Move { to, .. } if to.ends_with("PDFs/a (2).pdf")
        )));
    }

    #[test]
    fn preview_lists_every_file_and_leaves_out_unticked_ones() {
        let names: Vec<String> = (0..50)
            .map(|i| format!("{i}.pdf"))
            .chain(["one.zip".to_string()])
            .collect();
        let dir = folder(
            "full",
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        let built = build_for(&dir, Skill::SortByType).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(built.groups[0].items.len(), 50);
        // Every item points at the step that moves that file.
        for g in &built.groups {
            for item in &g.items {
                let Step::Move { to, .. } = &built.plan.steps[item.step.unwrap()] else {
                    panic!("not a move");
                };
                assert!(to.ends_with(Path::new(&g.folder).join(&item.name)));
            }
        }
        let zip = built.groups[1].items[0].step.unwrap();
        let kept = without(&built.plan.steps, &HashSet::from([zip]));
        assert_eq!(kept.len(), 51, "one folder and 50 moves");
        assert!(
            !kept
                .iter()
                .any(|s| matches!(s, Step::CreateFolder { path } if path.ends_with("Archives")))
        );
    }

    #[test]
    fn leaves_unfinished_downloads_and_shortcuts() {
        let dir = folder(
            "leave",
            &[
                "movie.mkv.crdownload",
                "big.pdf",
                "big.pdf.part",
                "~$report.docx",
                "App.lnk",
                "report.docx",
            ],
        );
        let names: Vec<String> = list_files(&dir)
            .unwrap()
            .into_iter()
            .map(|f| f.name)
            .collect();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["report.docx"]);
    }

    #[test]
    fn renames_screenshots_only() {
        let dir = folder(
            "shots",
            &["Screenshot 1.png", "photo.jpg", "Screen Shot x.txt"],
        );
        let built = build_for(&dir, Skill::RenameScreenshots).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(built.moves, 1);
        match &built.plan.steps[0] {
            Step::Rename { new_name, .. } => assert!(new_name.starts_with("Screenshot 20")),
            s => panic!("unexpected {s:?}"),
        }
    }

    #[test]
    fn read_only_skills_have_no_steps() {
        let dir = folder("ro", &["a.zip", "b.txt"]);
        let largest = build_for(&dir, Skill::LargestFiles).unwrap();
        let oldest = build_for(&dir, Skill::OldestFiles).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!(largest.plan.steps.is_empty() && oldest.plan.steps.is_empty());
        assert_eq!(largest.groups[0].count, 2);
    }

    #[test]
    fn snapshot_counts_types() {
        let dir = folder("snap", &["a.pdf", "b.pdf", "c.jpg", "d.xyz"]);
        let s = snapshot(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.files, 4);
        assert_eq!(s.by_type[0].label, "Images");
        assert_eq!(s.by_type.last().unwrap().label, "Other");
        assert!(
            s.summary.starts_with("Most are PDFs and images"),
            "{}",
            s.summary
        );
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(thousands(1184), "1,184");
        assert_eq!(thousands(12), "12");
        assert_eq!(human_bytes(2_500_000_000), "2.5 GB");
    }

    #[test]
    fn reads_the_time_in_screenshot_names() {
        assert_eq!(
            time_in_name("Screenshot 2026-12-01 at 09.14.22.png").as_deref(),
            Some("2026-12-01 09.14.22")
        );
        assert_eq!(
            time_in_name("Screen Shot 2026-12-01 at 9.14.22 PM.png").as_deref(),
            Some("2026-12-01 21.14.22")
        );
        assert_eq!(
            time_in_name("Screenshot_2026-12-01-09-14-22.png").as_deref(),
            Some("2026-12-01 09.14.22")
        );
        assert_eq!(time_in_name("Screenshot 2026-12-01.png"), None);
        assert_eq!(time_in_name("Screenshot 1.png"), None);
    }

    #[test]
    fn moves_extra_copies_aside_and_keeps_the_best() {
        let dir = folder("dupes", &[]);
        let photo = vec![7; 9000];
        fs::create_dir_all(dir.join("Trips")).unwrap();
        fs::create_dir_all(dir.join("app")).unwrap();
        fs::write(dir.join("photo (1).jpg"), &photo).unwrap();
        fs::write(dir.join("photo.jpg"), &photo).unwrap();
        fs::write(dir.join("Trips/photo.jpg"), &photo).unwrap();
        fs::write(dir.join("other.jpg"), vec![8; 9000]).unwrap();
        // Part of a program, so it stays.
        fs::write(dir.join("app/core.dll"), b"x").unwrap();
        fs::write(dir.join("app/photo.jpg"), &photo).unwrap();

        let go = AtomicBool::new(false);
        let files = duplicate_candidates(&dir, &go).unwrap();
        assert_eq!(files.len(), 4);
        let (sets, _) = crate::report::duplicates::find_sets(files, u64::MAX, &go, |_| {}).unwrap();
        let built = build_duplicates(&dir, sets, 4);
        assert_eq!(built.groups.len(), 1);
        assert_eq!(built.groups[0].folder, "photo.jpg");
        assert_eq!((built.moves, built.new_folders), (2, 1));
        let review = dir.join(REVIEW_FOLDER);
        for s in &built.plan.steps {
            if let Step::Move { from, to } = s {
                assert_ne!(from, &dir.join("photo.jpg"));
                assert_eq!(to.parent(), Some(review.as_path()));
            }
        }
        crate::policy::Policy::new(vec![dir.clone()])
            .check_plan(&built.plan)
            .unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn knows_names_of_copies() {
        for n in ["a (1).jpg", "a - Copy.jpg", "Copy of a.jpg", "a copy 2.jpg"] {
            assert!(named_like_a_copy(Path::new(n)), "{n}");
        }
        for n in ["a.jpg", "Plan (draft).pdf", "photocopy.pdf", "2024.pdf"] {
            assert!(!named_like_a_copy(Path::new(n)), "{n}");
        }
    }
}
