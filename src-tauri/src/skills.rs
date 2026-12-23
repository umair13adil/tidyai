//! Built-in skills. Each one takes a [`Scan`] of a folder and its subfolders and
//! either expands into a concrete [`Plan`] of file operations or returns a
//! read-only list. They need no model, so they work while the model is still
//! downloading; the model only picks which skill fits a typed request, or which to
//! recommend for a folder (see [`crate::advice`] and [`crate::llm`]).

use crate::{
    agent::{Plan, Step},
    content, naming,
    pictures::plan as pictures,
    report::{Candidate, duplicates::MIN_BYTES, hard_link_id, is_online_only},
    scan::{self, FileInfo, Scan},
};
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    /// Files directly in the folder. Subfolders stay as they are.
    SortByType,
    /// Also takes files out of subfolders.
    SortAllByType,
    GroupByMonth,
    GroupAllByMonth,
    PhotosByMonth,
    RenameScreenshots,
    /// Needs the AI model, so its plan is built by `build_names`.
    RenameByContent,
    /// Reads files in full, so its plan is built by `build_duplicates`.
    FindDuplicates,
    InstallersAside,
    LargestFiles,
    OldestFiles,
    /// Anything done on the Images screen. Planned in `pictures`, never suggested.
    Pictures,
    /// Anything done on the Videos screen. Planned in `videos`, never suggested.
    Videos,
}

impl Skill {
    pub const ALL: [Skill; 11] = [
        Skill::SortByType,
        Skill::SortAllByType,
        Skill::GroupByMonth,
        Skill::GroupAllByMonth,
        Skill::PhotosByMonth,
        Skill::RenameScreenshots,
        Skill::RenameByContent,
        Skill::FindDuplicates,
        Skill::InstallersAside,
        Skill::LargestFiles,
        Skill::OldestFiles,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Skill::SortByType => "Sort loose files by type",
            Skill::SortAllByType => "Sort everything by type",
            Skill::GroupByMonth => "Group loose files by month",
            Skill::GroupAllByMonth => "Group everything by month",
            Skill::PhotosByMonth => "Sort photos by month",
            Skill::RenameScreenshots => "Rename screenshots by date",
            Skill::RenameByContent => "Rename documents by content",
            Skill::FindDuplicates => "Find duplicate files",
            Skill::InstallersAside => "Set installers aside",
            Skill::LargestFiles => "Largest files",
            Skill::OldestFiles => "Oldest files",
            Skill::Pictures => "Images",
            Skill::Videos => "Videos",
        }
    }

    /// The name used in saved files, in the UI and in the model's answers.
    pub fn id(self) -> &'static str {
        match self {
            Skill::SortByType => "sort_by_type",
            Skill::SortAllByType => "sort_all_by_type",
            Skill::GroupByMonth => "group_by_month",
            Skill::GroupAllByMonth => "group_all_by_month",
            Skill::PhotosByMonth => "photos_by_month",
            Skill::RenameScreenshots => "rename_screenshots",
            Skill::RenameByContent => "rename_by_content",
            Skill::FindDuplicates => "find_duplicates",
            Skill::InstallersAside => "installers_aside",
            Skill::LargestFiles => "largest_files",
            Skill::OldestFiles => "oldest_files",
            Skill::Pictures => "pictures",
            Skill::Videos => "videos",
        }
    }

    pub fn from_id(id: &str) -> Option<Skill> {
        Skill::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn read_only(self) -> bool {
        matches!(self, Skill::LargestFiles | Skill::OldestFiles)
    }
}

/// Folders where TidyAI puts files for the user to check, and its edited pictures.
/// Nothing in them is suggested again.
const SET_ASIDE: [&str; 6] = [
    REVIEW_FOLDER,
    INSTALLERS_FOLDER,
    pictures::COPIES,
    pictures::SIMILAR,
    pictures::BLURRY,
    crate::videos::SHORT,
];

/// Looks through a folder and all its subfolders.
pub fn scan(dir: &Path, keep_going: impl FnMut(u64) -> bool) -> io::Result<Scan> {
    scan::scan(dir, &SET_ASIDE, keep_going)
}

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

/// The label of a file's kind, also for files that have no folder of their own.
pub fn kind(name: &str) -> &'static str {
    category(name).unwrap_or("Other")
}

/// Where that kind comes in lists.
pub fn kind_position(name: &str) -> usize {
    let kind = kind(name);
    CATEGORY_ORDER
        .iter()
        .position(|c| *c == kind)
        .unwrap_or(CATEGORY_ORDER.len())
}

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

pub fn is_screenshot(name: &str) -> bool {
    let lower = name.to_lowercase();
    let image = matches!(category(name), Some("Images"));
    image
        && (lower.starts_with("screenshot")
            || lower.starts_with("screen shot")
            || lower.starts_with("scr_")
            || lower.starts_with("capture"))
}

/// Pictures from a camera or phone. PNG and SVG files are mostly graphics.
pub fn is_photo(name: &str) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "heic" | "heif" | "raw" | "cr2" | "nef" | "arw" | "dng"
    ) && !is_screenshot(name)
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
    /// Everything below counts the files in subfolders too.
    pub files: u64,
    /// Files directly in the folder.
    pub loose: u64,
    pub folders: u64,
    pub total_bytes: u64,
    pub oldest: Option<String>,
    pub summary: String,
    pub by_type: Vec<TypeCount>,
    /// Something the user should know about what was left out.
    pub note: Option<String>,
}

/// Files of apps and code projects, which are not sorted into kinds.
const PROGRAM_FILES: &str = "Apps and projects";

/// How many files there are of each kind, in a fixed order.
pub fn count_types<'a>(files: impl Iterator<Item = &'a FileInfo>) -> Vec<TypeCount> {
    let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
    for f in files {
        let kind = if f.fixed {
            PROGRAM_FILES
        } else {
            kind(&f.name)
        };
        *counts.entry(kind).or_default() += 1;
    }
    CATEGORY_ORDER
        .iter()
        .chain(&["Other", PROGRAM_FILES])
        .filter_map(|c| {
            counts.get(c).map(|n| TypeCount {
                label: (*c).to_string(),
                count: *n,
            })
        })
        .collect()
}

pub fn snapshot(scan: &Scan) -> FolderSnapshot {
    let files = &scan.files;
    let name = folder_name(&scan.dir);
    let by_type = count_types(files.iter());
    let oldest = files.iter().map(|f| f.modified).min();

    let mut top: Vec<&TypeCount> = by_type
        .iter()
        .filter(|t| t.label != "Other" && t.label != PROGRAM_FILES)
        .collect();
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

    let mut notes = Vec::new();
    if !scan.programs.is_empty() {
        notes.push(format!(
            "{} of apps or code projects {} counted but left alone, because moving a file out could break them.",
            count_of(scan.programs.len() as u64, "folder"),
            if scan.programs.len() == 1 { "is" } else { "are" }
        ));
    }
    if scan.unreadable > 0 {
        notes.push(format!(
            "{} couldn\u{2019}t be opened.",
            count_of(scan.unreadable, "subfolder")
        ));
    }
    if scan.cut_off {
        notes.push(format!(
            "This folder is very large, so TidyAI stopped at {} files.",
            thousands(files.len() as u64)
        ));
    }

    FolderSnapshot {
        name,
        path: scan.dir.clone(),
        files: files.len() as u64,
        loose: scan.loose().count() as u64,
        folders: scan.folders,
        total_bytes: files.iter().map(|f| f.size).sum(),
        oldest: oldest.map(|t| local(t).format("%B %Y").to_string()),
        summary,
        by_type,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
    }
}

pub fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn local(t: SystemTime) -> DateTime<Local> {
    DateTime::<Local>::from(t)
}

pub fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| dir.display().to_string())
}

// ------------------------------------------------------------------ suggestions ---

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: Skill,
    pub title: String,
    pub detail: String,
    pub read_only: bool,
    /// The user does this often in this folder.
    pub habit: bool,
    /// One of the few to start with.
    pub recommended: bool,
    /// Why the AI model picked it.
    pub reason: Option<String>,
}

/// "1 file", "1,204 files".
pub fn count_of(n: u64, noun: &str) -> String {
    format!("{} {noun}{}", thousands(n), if n == 1 { "" } else { "s" })
}

/// Every skill that would do something in this folder now, given the types of
/// files in it and its subfolders. [`crate::advice`] picks the ones to start with.
pub fn suggestions(scan: &Scan) -> Vec<Suggestion> {
    let mut out = Vec::new();
    let mut add = |id: Skill, title: &str, detail: String| {
        out.push(Suggestion {
            id,
            title: title.into(),
            detail,
            read_only: id.read_only(),
            habit: false,
            recommended: false,
            reason: None,
        });
    };
    let folders_in = |targets: &[(&FileInfo, String)]| {
        let folders: HashSet<&str> = targets.iter().map(|(_, f)| f.as_str()).collect();
        count_of(folders.len() as u64, "folder")
    };
    let files = |n: usize| count_of(n as u64, "file");

    let copies = possible_copies(scan);
    if copies.files > 0 {
        add(
            Skill::FindDuplicates,
            "Find duplicate files",
            format!(
                "{} may be extra copies, up to {}",
                files(copies.files as usize),
                human_bytes(copies.bytes)
            ),
        );
    }

    let sort = targets(scan, Skill::SortByType);
    if sorts_something(scan, &sort) {
        add(
            Skill::SortByType,
            "Sort loose files by type",
            format!(
                "{} into {} \u{b7} subfolders stay as they are",
                files(sort.len()),
                folders_in(&sort)
            ),
        );
    }

    let photos = targets(scan, Skill::PhotosByMonth);
    if photos.len() >= 10 {
        add(
            Skill::PhotosByMonth,
            "Sort photos by month",
            format!(
                "{} into {}",
                count_of(photos.len() as u64, "photo"),
                folders_in(&photos)
            ),
        );
    }

    let shots = scan
        .movable()
        .filter(|f| screenshot_name(f).is_some_and(|n| n != f.name))
        .count();
    if shots > 0 {
        add(
            Skill::RenameScreenshots,
            "Rename screenshots by date",
            count_of(shots as u64, "screenshot"),
        );
    }

    let unclear = scan
        .movable()
        .filter(|f| content::readable(&f.name) && naming::unclear(&f.name))
        .count();
    if unclear > 0 {
        add(
            Skill::RenameByContent,
            "Rename documents by content",
            format!(
                "{} with unclear {} \u{b7} uses the AI model",
                thousands(unclear as u64),
                if unclear == 1 { "name" } else { "names" }
            ),
        );
    }

    let installers = targets(scan, Skill::InstallersAside);
    if !installers.is_empty() {
        add(
            Skill::InstallersAside,
            "Set installers aside",
            format!(
                "{} using {}, rarely needed after installing",
                count_of(installers.len() as u64, "installer"),
                human_bytes(installers.iter().map(|(f, _)| f.size).sum())
            ),
        );
    }

    let months = targets(scan, Skill::GroupByMonth);
    if months.len() > 20
        && !months.iter().all(|(f, _)| is_photo(&f.name))
        && let Some((lo, hi)) = years(&months)
    {
        add(
            Skill::GroupByMonth,
            "Group loose files by month",
            format!(
                "{} from {lo} to {hi} \u{b7} subfolders stay as they are",
                files(months.len())
            ),
        );
    }

    for (skill, title) in [
        (Skill::SortAllByType, "Sort everything by type"),
        (Skill::GroupAllByMonth, "Group everything by month"),
    ] {
        let mut all = targets(scan, skill);
        // What TidyAI sorted before doesn't need sorting another way.
        all.retain(|(f, _)| !scan.top_folder(f).is_some_and(sorted_folder));
        let nested = all.iter().filter(|(f, _)| f.depth > 0).count();
        if nested == 0
            || !sorts_something(scan, &all)
            || (skill == Skill::GroupAllByMonth && (all.len() <= 20 || years(&all).is_none()))
        {
            continue;
        }
        add(
            skill,
            title,
            format!(
                "{} into {} \u{b7} takes {} out of subfolders",
                files(all.len()),
                folders_in(&all),
                thousands(nested as u64)
            ),
        );
    }

    if !scan.files.is_empty() {
        let mut sizes: Vec<u64> = scan.files.iter().map(|f| f.size).collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        let n = sizes.len().min(LIST);
        add(
            Skill::LargestFiles,
            "Show the largest files",
            format!(
                "Top {n} use {} \u{b7} read only",
                human_bytes(sizes[..n].iter().sum())
            ),
        );
        let old = scan.movable().filter(|f| is_old(f)).count();
        if old > 0 {
            add(
                Skill::OldestFiles,
                "Show the oldest files",
                format!("{} not changed for 2 years \u{b7} read only", files(old)),
            );
        }
    }
    out
}

/// Moving everything into one new folder doesn't sort anything.
fn sorts_something(scan: &Scan, targets: &[(&FileInfo, String)]) -> bool {
    let Some((_, first)) = targets.first() else {
        return false;
    };
    targets.iter().any(|(_, to)| to != first)
        || targets.len() < scan.loose().count()
        || scan.dir.join(first).is_dir()
}

/// Not changed for two years.
pub fn is_old(f: &FileInfo) -> bool {
    const TWO_YEARS: u64 = 730 * 86_400;
    f.modified
        .elapsed()
        .is_ok_and(|age| age.as_secs() > TWO_YEARS)
}

/// The first and last year, if there is more than one.
fn years(targets: &[(&FileInfo, String)]) -> Option<(i32, i32)> {
    let years = || targets.iter().map(|(f, _)| local(f.modified).year());
    let (lo, hi) = (years().min()?, years().max()?);
    (lo != hi).then_some((lo, hi))
}

/// A folder that TidyAI's own sorting makes: a kind, "Photos" or "2024-05".
pub fn sorted_folder(name: &str) -> bool {
    let month = name.len() == 7
        && name.bytes().enumerate().all(|(i, b)| {
            if i == 4 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    month || name == PHOTOS_FOLDER || CATEGORY_ORDER.contains(&name)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Copies {
    pub files: u64,
    pub bytes: u64,
}

/// Files that share their exact size and type with another one. Fast, because
/// nothing is read, but only [`Skill::FindDuplicates`] can tell if they are copies.
pub fn possible_copies(scan: &Scan) -> Copies {
    let mut seen = HashSet::new();
    let mut out = Copies::default();
    for f in scan.movable().filter(|f| f.size >= MIN_BYTES) {
        let ext = f.name.rsplit_once('.').map_or("", |(_, e)| e);
        if !seen.insert((f.size, ext.to_lowercase())) {
            out.files += 1;
            out.bytes += f.size;
        }
    }
    out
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

/// How many files the read-only lists show.
const LIST: usize = 20;
pub const PHOTOS_FOLDER: &str = "Photos";
/// Where installers go, so the user can look before deleting them.
pub const INSTALLERS_FOLDER: &str = "Installers to review";

/// The files a sorting skill moves, each with the folder it goes to, written with
/// "/" and inside the scanned folder.
pub fn targets(scan: &Scan, skill: Skill) -> Vec<(&FileInfo, String)> {
    let month = |f: &FileInfo| local(f.modified).format("%Y-%m").to_string();
    scan.movable()
        .filter_map(|f| {
            let top = scan.top_folder(f);
            let to = match skill {
                Skill::SortByType if f.depth == 0 => category(&f.name)?.to_string(),
                Skill::SortAllByType => category(&f.name)?.to_string(),
                Skill::GroupByMonth if f.depth == 0 => month(f),
                Skill::GroupAllByMonth => month(f),
                // Photos in a folder of the user, such as "Trip to Rome", stay there.
                Skill::PhotosByMonth
                    if is_photo(&f.name)
                        && (f.depth == 0 || (f.depth == 1 && top == Some("Images"))) =>
                {
                    format!("{PHOTOS_FOLDER}/{}", month(f))
                }
                Skill::InstallersAside if category(&f.name) == Some("Installers") => {
                    INSTALLERS_FOLDER.to_string()
                }
                _ => return None,
            };
            // Already in the right place.
            (top != Some(to.as_str())).then_some((f, to))
        })
        .collect()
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

/// An empty plan for a folder with these files.
fn blank(dir: &Path, skill: Skill, files: &[FileInfo]) -> Built {
    let folder_name = folder_name(dir);
    Built {
        skill,
        title: String::new(),
        label: skill.label().to_string(),
        folder_name,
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
    }
}

pub fn build(scan: &Scan, skill: Skill) -> Built {
    let (dir, files) = (scan.dir.as_path(), &scan.files);
    let mut built = blank(dir, skill, files);
    let folder_name = built.folder_name.clone();

    match skill {
        Skill::LargestFiles | Skill::OldestFiles => {
            // Files of programs are old by nature, so they would fill the list.
            let mut sorted: Vec<&FileInfo> = if skill == Skill::LargestFiles {
                files.iter().collect()
            } else {
                scan.movable().collect()
            };
            if skill == Skill::LargestFiles {
                sorted.sort_by_key(|b| std::cmp::Reverse(b.size));
            } else {
                sorted.sort_by_key(|a| a.modified);
            }
            sorted.truncate(LIST);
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
                        name: scan.relative(&f.path),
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
        Skill::SortByType
        | Skill::SortAllByType
        | Skill::GroupByMonth
        | Skill::GroupAllByMonth
        | Skill::PhotosByMonth
        | Skill::InstallersAside => {
            let mut planner = Planner::new(dir);
            let mut groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
            for (f, folder) in targets(scan, skill) {
                let target_dir: PathBuf = std::iter::once(dir)
                    .chain(folder.split('/').map(Path::new))
                    .collect();
                planner.ensure_folder(&target_dir);
                let target = planner.free_name(&target_dir, &f.name);
                let new_name = target.file_name().unwrap().to_string_lossy().to_string();
                let clash = new_name != f.name;
                let old = scan.relative(&f.path);
                let item = Item {
                    step: Some(planner.steps.len()),
                    name: new_name,
                    // The old name for a new one, or where a file came from.
                    note: if clash {
                        Some(format!("was {old}"))
                    } else {
                        (f.depth > 0).then(|| format!("from {old}"))
                    },
                    clash,
                };
                planner.steps.push(Step::Move {
                    from: f.path.clone(),
                    to: target,
                });
                groups.entry(folder).or_default().push(item);
            }
            let mut ordered: Vec<(String, Vec<Item>)> = groups.into_iter().collect();
            if matches!(skill, Skill::SortByType | Skill::SortAllByType) {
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
                Skill::SortByType => format!("Sort loose files in {folder_name} by type"),
                Skill::SortAllByType => format!("Sort everything in {folder_name} by type"),
                Skill::GroupByMonth => format!("Group loose files in {folder_name} by month"),
                Skill::GroupAllByMonth => format!("Group everything in {folder_name} by month"),
                Skill::PhotosByMonth => format!("Sort photos in {folder_name} by month"),
                _ => format!("Set installers in {folder_name} aside"),
            };
            built.note = match skill {
                Skill::SortAllByType | Skill::GroupAllByMonth => Some(
                    "This takes files out of the subfolders they are in now. Untick what should stay together. Folders that end up empty are not removed.".into(),
                ),
                Skill::InstallersAside => Some(format!(
                    "They go to the folder \u{201c}{INSTALLERS_FOLDER}\u{201d}, where you can check them and delete them yourself."
                )),
                _ => None,
            };
            built.plan = Plan {
                summary: built.title.clone(),
                steps: planner.steps,
            };
        }
        Skill::RenameByContent | Skill::FindDuplicates | Skill::Pictures | Skill::Videos => {}
        Skill::RenameScreenshots => {
            let mut planner = Planner::new(dir);
            let mut items = Vec::new();
            for f in scan.movable() {
                let Some(wanted) = screenshot_name(f).filter(|n| *n != f.name) else {
                    continue;
                };
                let target = planner.free_name(f.path.parent().unwrap_or(dir), &wanted);
                let new_name = target.file_name().unwrap().to_string_lossy().to_string();
                items.push(Item {
                    step: Some(planner.steps.len()),
                    clash: new_name != wanted,
                    name: new_name.clone(),
                    note: Some(format!("was {}", scan.relative(&f.path))),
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

/// The name a screenshot gets. None for other files.
fn screenshot_name(f: &FileInfo) -> Option<String> {
    if !is_screenshot(&f.name) {
        return None;
    }
    let ext = Path::new(&f.name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    // Prefer the time already in the name: it is exact, while the modified time
    // changes when a file is copied or synced.
    let when = time_in_name(&f.name)
        .unwrap_or_else(|| local(f.modified).format("%Y-%m-%d %H.%M.%S").to_string());
    Some(format!("Screenshot {when}{ext}"))
}

/// Documents to name by content, unclear names first. If all names are clear, the
/// user asked for it, so all documents count.
pub fn documents(scan: &Scan) -> Vec<FileInfo> {
    let docs = scan.movable().filter(|f| content::readable(&f.name));
    let (unclear, clear): (Vec<_>, Vec<_>) = docs.cloned().partition(|f| naming::unclear(&f.name));
    if unclear.is_empty() { clear } else { unclear }
}

/// A rename plan from what the AI model found in each document.
pub fn build_names(
    scan: &Scan,
    named: &[(FileInfo, naming::Facts)],
    style: naming::Style,
) -> Built {
    let files = &scan.files;
    let mut built = blank(&scan.dir, Skill::RenameByContent, files);
    let mut planner = Planner::new(&scan.dir);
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
        let target = planner.free_name(f.path.parent().unwrap_or(&scan.dir), &wanted);
        let new_name = target.file_name().unwrap().to_string_lossy().to_string();
        items.push(Item {
            step: Some(planner.steps.len()),
            clash: new_name != wanted,
            name: new_name.clone(),
            note: Some(format!("was {}", scan.relative(&f.path))),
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

/// Files that may have copies. Links, files only in the cloud, and files of apps and
/// code projects are left out.
pub(crate) fn duplicate_candidates(scan: &Scan) -> Vec<Candidate> {
    let mut linked = HashSet::new();
    scan.movable()
        .filter(|f| f.size >= MIN_BYTES)
        .filter(|f| {
            f.path.symlink_metadata().is_ok_and(|meta| {
                let same_data = hard_link_id(&meta).is_some_and(|id| !linked.insert(id));
                !is_online_only(&meta) && !same_data
            })
        })
        .map(|f| Candidate {
            path: f.path.clone(),
            size: f.size,
        })
        .collect()
}

/// Moves every copy but one of each set to the review folder.
pub(crate) fn build_duplicates(dir: &Path, sets: Vec<Vec<Candidate>>, checked: u64) -> Built {
    let mut built = blank(dir, Skill::FindDuplicates, &[]);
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
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        dir
    }

    fn all(dir: &Path) -> Scan {
        scan(dir, |_| true).unwrap()
    }

    #[test]
    fn sorts_loose_files_or_everything() {
        let dir = folder(
            "nested",
            &[
                "a.pdf",
                "New folder/a.pdf",
                "New folder/deeper/b.jpg",
                "PDFs/old.pdf",
                "app/package.json",
                "app/logo.png",
            ],
        );
        let s = all(&dir);
        let loose = build(&s, Skill::SortByType);
        let every = build(&s, Skill::SortAllByType);
        let policy = crate::policy::Policy::new(vec![dir.clone()]);
        policy.check_plan(&every.plan).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((loose.moves, loose.unchanged), (1, 5));
        assert_eq!(every.moves, 3, "the project and sorted files stay");
        let pdfs = &every.groups[1];
        assert_eq!(pdfs.folder, "PDFs");
        let names: Vec<&str> = pdfs.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["a.pdf", "a (2).pdf"]);
        let old = Path::new("New folder").join("a.pdf");
        assert_eq!(
            pdfs.items[1].note,
            Some(format!("was {}", old.display())),
            "says where it came from"
        );
    }

    #[test]
    fn suggests_actions_for_the_types_found() {
        let photos: Vec<String> = (0..12).map(|i| format!("IMG_{i}.jpg")).collect();
        let mut names: Vec<&str> = photos.iter().map(String::as_str).collect();
        names.extend([
            "sub/deep/Setup.exe",
            "sub/Screenshot 1.png",
            "Trip/beach.jpg",
            "Fonts.zip",
        ]);
        let dir = folder("types", &names);
        let s = all(&dir);
        let found: Vec<Skill> = suggestions(&s).iter().map(|s| s.id).collect();
        let photos = build(&s, Skill::PhotosByMonth);
        let installers = build(&s, Skill::InstallersAside);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            found,
            [
                Skill::SortByType,
                Skill::PhotosByMonth,
                Skill::RenameScreenshots,
                Skill::InstallersAside,
                Skill::SortAllByType,
                Skill::LargestFiles
            ]
        );
        assert_eq!(photos.moves, 12, "photos in the user's own folder stay");
        assert!(photos.groups[0].folder.starts_with("Photos/20"));
        assert_eq!(installers.moves, 1);
        assert_eq!(installers.groups[0].folder, INSTALLERS_FOLDER);
    }

    #[test]
    fn one_folder_for_everything_is_not_sorting() {
        let dir = folder("onekind", &["a.mp4", "b.mp4"]);
        assert!(
            !suggestions(&all(&dir))
                .iter()
                .any(|s| s.id == Skill::SortByType)
        );
        fs::create_dir(dir.join("Videos")).unwrap();
        assert!(
            suggestions(&all(&dir))
                .iter()
                .any(|s| s.id == Skill::SortByType)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn renames_screenshots_where_they_are() {
        let dir = folder("deepshots", &["sub/Screenshot 1.png"]);
        let built = build(&all(&dir), Skill::RenameScreenshots);
        fs::remove_dir_all(&dir).unwrap();
        let Step::Rename { path, .. } = &built.plan.steps[0] else {
            panic!("not a rename");
        };
        assert_eq!(path, &dir.join("sub").join("Screenshot 1.png"));
    }

    #[test]
    fn lists_large_files_in_subfolders() {
        let dir = folder("deeplarge", &["small.txt"]);
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/big.mp4"), vec![0; 5000]).unwrap();
        let built = build(&all(&dir), Skill::LargestFiles);
        fs::remove_dir_all(&dir).unwrap();
        let expected = Path::new("a").join("b").join("big.mp4");
        assert_eq!(
            built.groups[0].items[0].name,
            expected.display().to_string()
        );
    }

    #[test]
    fn knows_every_skill_by_its_saved_name() {
        for s in Skill::ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), s.id());
            assert_eq!(Skill::from_id(s.id()), Some(s));
        }
    }

    #[test]
    fn sorts_by_type_and_avoids_clashes() {
        let dir = folder(
            "sort",
            &["a.pdf", "b.PNG", "notes", "setup.exe", ".hidden.pdf"],
        );
        fs::create_dir_all(dir.join("PDFs")).unwrap();
        fs::write(dir.join("PDFs").join("a.pdf"), b"old").unwrap();
        let built = build(&all(&dir), Skill::SortByType);
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(built.moves, 3);
        assert_eq!(
            built.unchanged, 2,
            "the file with no extension and the sorted one stay"
        );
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
        let built = build(&all(&dir), Skill::SortByType);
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
    fn renames_screenshots_only() {
        let dir = folder(
            "shots",
            &["Screenshot 1.png", "photo.jpg", "Screen Shot x.txt"],
        );
        let built = build(&all(&dir), Skill::RenameScreenshots);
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
        let largest = build(&all(&dir), Skill::LargestFiles);
        let oldest = build(&all(&dir), Skill::OldestFiles);
        fs::remove_dir_all(&dir).unwrap();
        assert!(largest.plan.steps.is_empty() && oldest.plan.steps.is_empty());
        assert_eq!(largest.groups[0].count, 2);
    }

    #[test]
    fn snapshot_counts_types() {
        let dir = folder("snap", &["a.pdf", "b.pdf", "c.jpg", "d.xyz"]);
        let s = snapshot(&all(&dir));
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

        let go = std::sync::atomic::AtomicBool::new(false);
        let files = duplicate_candidates(&all(&dir));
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
