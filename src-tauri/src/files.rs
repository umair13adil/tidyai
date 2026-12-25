//! The Files view of a folder: every file in the order the user chose, a page at a
//! time. TidyAI reads documents and lists changes in the same order.

use crate::{
    agent::Step,
    app::{AppState, CmdResult, err, known_scan},
    pictures::plan::is_picture,
    recent::Opened,
    report::is_online_only,
    scan::{FileInfo, Scan},
    skills::{self, Built, local},
};
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Borrow,
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, State};

/// Which files come first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// By the date a file was created.
    Oldest,
    Newest,
    RecentlyOpened,
    /// Longest since it was opened, changed or added.
    LeastUsed,
    Largest,
    Type,
}

impl Order {
    /// Needs to know when files were opened.
    fn by_use(self) -> bool {
        matches!(self, Order::RecentlyOpened | Order::LeastUsed)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    List,
    #[default]
    Details,
    Grid,
    Sections,
}

/// The last time something happened to a file. A download can carry an old
/// modified date, so the date it was added counts too.
fn last_used(f: &FileInfo, opened: &Opened) -> SystemTime {
    let changed = f.modified.max(f.created);
    opened.get(&f.path).map_or(changed, |t| t.max(changed))
}

/// Files that compare equal keep the order they had.
pub fn sort<F: Borrow<FileInfo>>(files: &mut [F], order: Order, opened: &Opened) {
    match order {
        Order::Oldest => files.sort_by_key(|f| f.borrow().created),
        Order::Newest => files.sort_by_key(|f| Reverse(f.borrow().created)),
        Order::RecentlyOpened => files.sort_by_cached_key(|f| {
            let f = f.borrow();
            Reverse((opened.get(&f.path), last_used(f, opened)))
        }),
        Order::LeastUsed => files.sort_by_cached_key(|f| last_used(f.borrow(), opened)),
        Order::Largest => files.sort_by_key(|f| Reverse(f.borrow().size)),
        Order::Type => files.sort_by_cached_key(|f| {
            let f = f.borrow();
            (skills::kind_position(&f.name), f.name.to_lowercase())
        }),
    }
}

/// The heading a file goes under. Files in the same order share it with their
/// neighbors, so each heading appears once.
fn section(f: &FileInfo, order: Order, opened: &Opened, now: DateTime<Local>) -> String {
    match order {
        Order::Oldest | Order::Newest => age(f.created, now),
        Order::RecentlyOpened => match opened.get(&f.path) {
            Some(t) => age(t, now),
            None => "No record of being opened".into(),
        },
        Order::LeastUsed => age(last_used(f, opened), now),
        Order::Largest => match f.size {
            1_000_000_000.. => "1 GB or more",
            100_000_000.. => "100 MB to 1 GB",
            10_000_000.. => "10 MB to 100 MB",
            1_000_000.. => "1 MB to 10 MB",
            _ => "Under 1 MB",
        }
        .into(),
        Order::Type => skills::kind(&f.name).into(),
    }
}

fn age(t: SystemTime, now: DateTime<Local>) -> String {
    let t = local(t);
    match (now.date_naive() - t.date_naive()).num_days() {
        ..=0 => "Today".into(),
        1..=7 => "Last 7 days".into(),
        8..=30 => "Last 30 days".into(),
        _ if t.year() == now.year() => format!("Earlier in {}", t.year()),
        _ => t.year().to_string(),
    }
}

/// Lists the changes of a plan in the user's order. The steps stay as they are.
pub fn order_items(built: &mut Built, scan: &Scan, order: Order, opened: &Opened) {
    if built.skill.read_only() {
        return;
    }
    let mut files: Vec<&FileInfo> = scan.movable().collect();
    sort(&mut files, order, opened);
    let place: HashMap<&Path, usize> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.path.as_path(), i))
        .collect();
    let steps = &built.plan.steps;
    for group in &mut built.groups {
        group.items.sort_by_key(|item| {
            let path = match item.step.and_then(|s| steps.get(s)) {
                Some(Step::Move { from, .. }) => from,
                Some(Step::Rename { path, .. }) => path,
                _ => return usize::MAX,
            };
            place.get(path.as_path()).copied().unwrap_or(usize::MAX)
        });
    }
}

/// When files were opened, if this order depends on it.
pub async fn opened_for(app: &AppHandle, dir: &Path, order: Order) -> CmdResult<Opened> {
    if !order.by_use() {
        return Ok(Opened::default());
    }
    load_opened(app, dir).await
}

async fn load_opened(app: &AppHandle, dir: &Path) -> CmdResult<Opened> {
    let (data, dir) = (app.path().data_dir().ok(), dir.to_path_buf());
    tauri::async_runtime::spawn_blocking(move || {
        data.map_or_else(Opened::default, |data| Opened::load(&data, &dir))
    })
    .await
    .map_err(err)
}

/// A scan, and when its files were opened once that is known.
type Kept = (Arc<Scan>, Option<Arc<Opened>>);

/// The folder on screen, so showing more of it or another order doesn't look
/// through the disk again.
#[derive(Default)]
pub struct FilesState(Mutex<Option<Kept>>);

impl FilesState {
    pub fn set(&self, scan: Arc<Scan>) {
        *self.0.lock().unwrap() = Some((scan, None));
    }

    fn get(&self, dir: &Path) -> Option<Kept> {
        let kept = self.0.lock().unwrap();
        kept.clone().filter(|(scan, _)| scan.dir == dir)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    path: PathBuf,
    name: String,
    /// The subfolder it is in. Empty at the top.
    folder: String,
    kind: &'static str,
    size_bytes: u64,
    /// Unix seconds, as are the other dates.
    created: u64,
    modified: u64,
    opened: Option<u64>,
    /// A picture that can be shown without downloading it.
    picture: bool,
    section: String,
}

#[derive(Debug, Serialize)]
pub struct Section {
    label: String,
    count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileList {
    order: Order,
    view: View,
    /// The first files in this order.
    files: Vec<FileRow>,
    total: usize,
    /// Every section, also of files that are not in `files`.
    sections: Vec<Section>,
    /// Files of apps and code projects, which are left out.
    program_files: usize,
    /// How many of the files the system remembers being opened.
    opened_known: usize,
}

fn seconds(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn list(scan: &Scan, opened: &Opened, order: Order, view: View, limit: usize) -> FileList {
    let now = Local::now();
    let mut files: Vec<&FileInfo> = scan.movable().collect();
    sort(&mut files, order, opened);
    let mut sections: Vec<Section> = Vec::new();
    for f in &files {
        let label = section(f, order, opened, now);
        match sections.last_mut() {
            Some(s) if s.label == label => s.count += 1,
            _ => sections.push(Section { label, count: 1 }),
        }
    }
    let row = |f: &&FileInfo| FileRow {
        path: f.path.clone(),
        name: f.name.clone(),
        folder: f
            .path
            .parent()
            .map(|p| scan.relative(p))
            .unwrap_or_default(),
        kind: skills::kind(&f.name),
        size_bytes: f.size,
        created: seconds(f.created),
        modified: seconds(f.modified),
        opened: opened.get(&f.path).map(seconds),
        picture: is_picture(&f.name)
            && f.path
                .symlink_metadata()
                .is_ok_and(|meta| !is_online_only(&meta)),
        section: section(f, order, opened, now),
    };
    FileList {
        order,
        view,
        total: files.len(),
        sections,
        program_files: scan.files.len() - files.len(),
        opened_known: files
            .iter()
            .filter(|f| opened.get(&f.path).is_some())
            .count(),
        files: files.iter().take(limit).map(row).collect(),
    }
}

/// The first `limit` files. `order` is remembered. Without it, the last one is used.
#[tauri::command]
pub async fn list_files(
    app: AppHandle,
    state: State<'_, AppState>,
    kept: State<'_, FilesState>,
    path: String,
    order: Option<Order>,
    limit: usize,
) -> CmdResult<FileList> {
    let dir = state.allowed_folder(&path)?;
    let (order, view) = {
        let mut s = state.settings.lock().unwrap();
        if order.is_some() && s.file_order != order {
            s.file_order = order;
            let _ = state.save_settings(&s);
        }
        (s.file_order.unwrap_or(Order::Newest), s.file_view)
    };
    let (scan, opened) = match kept.get(&dir) {
        Some(found) => found,
        None => (known_scan(&state, &dir).await?.scan, None),
    };
    let opened = match opened {
        Some(o) => o,
        None => {
            let o = Arc::new(load_opened(&app, &dir).await?);
            let mut kept = kept.0.lock().unwrap();
            // A newer scan may have come in while this one was read.
            if kept.as_ref().is_none_or(|(s, _)| Arc::ptr_eq(s, &scan)) {
                *kept = Some((scan.clone(), Some(o.clone())));
            }
            o
        }
    };
    tauri::async_runtime::spawn_blocking(move || list(&scan, &opened, order, view, limit))
        .await
        .map_err(err)
}

#[tauri::command]
pub fn set_file_view(state: State<'_, AppState>, view: View) -> CmdResult<()> {
    let mut s = state.settings.lock().unwrap();
    s.file_view = view;
    state.save_settings(&s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::Skill;
    use std::time::Duration;

    const DAY: u64 = 86_400;

    fn ago(days: u64) -> SystemTime {
        SystemTime::now() - Duration::from_secs(days * DAY)
    }

    fn file(name: &str, size: u64, created: u64, modified: u64) -> FileInfo {
        FileInfo {
            path: Path::new("/d").join(name),
            name: name.into(),
            size,
            created: ago(created),
            modified: ago(modified),
            depth: 0,
            fixed: false,
        }
    }

    fn sample() -> Scan {
        Scan {
            dir: "/d".into(),
            files: vec![
                // Downloaded lately, but last changed long ago.
                file("a.zip", 5_000_000, 3, 900),
                file("b.jpg", 200_000_000, 800, 800),
                file("c.pdf", 10, 400, 20),
                file("d.jpg", 2_000_000_000, 500, 500),
            ],
            folders: 0,
            programs: Vec::new(),
            unreadable: 0,
            cut_off: false,
        }
    }

    /// b.jpg was opened today and c.pdf ten days ago.
    fn opened() -> Opened {
        [("/d/b.jpg", ago(0)), ("/d/c.pdf", ago(10))]
            .into_iter()
            .map(|(p, t)| (PathBuf::from(p), t))
            .collect()
    }

    fn names(order: Order) -> String {
        let list = list(&sample(), &opened(), order, View::List, 100);
        list.files.iter().map(|f| &f.name[..1]).collect()
    }

    #[test]
    fn sorts_in_every_order() {
        assert_eq!(names(Order::Oldest), "bdca");
        assert_eq!(names(Order::Newest), "acdb");
        assert_eq!(names(Order::RecentlyOpened), "bcad");
        assert_eq!(names(Order::LeastUsed), "dcab");
        assert_eq!(names(Order::Largest), "dbac");
        assert_eq!(names(Order::Type), "bdca");
    }

    #[test]
    fn sections_follow_the_order() {
        let labels = |order| {
            let list = list(&sample(), &opened(), order, View::Sections, 1);
            assert_eq!(list.files.len(), 1);
            assert_eq!(list.total, 4);
            assert_eq!(list.files[0].section, list.sections[0].label);
            list.sections
                .into_iter()
                .map(|s| format!("{} {}", s.label, s.count))
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(Order::Type), ["Images 2", "PDFs 1", "Archives 1"]);
        assert_eq!(
            labels(Order::Largest),
            [
                "1 GB or more 1",
                "100 MB to 1 GB 1",
                "1 MB to 10 MB 1",
                "Under 1 MB 1"
            ]
        );
        assert_eq!(
            labels(Order::RecentlyOpened),
            ["Today 1", "Last 30 days 1", "No record of being opened 2"]
        );
        assert_eq!(labels(Order::Newest)[0], "Last 7 days 1");
    }

    #[test]
    fn leaves_program_files_out() {
        let mut scan = sample();
        scan.files[0].fixed = true;
        let list = list(&scan, &Opened::default(), Order::Newest, View::List, 100);
        assert_eq!((list.total, list.program_files), (3, 1));
    }

    #[test]
    fn plans_list_changes_in_order_and_keep_their_steps() {
        let scan = sample();
        let mut built = skills::build(&scan, Skill::SortByType);
        let steps = built.plan.steps.clone();
        order_items(&mut built, &scan, Order::Largest, &Opened::default());
        let images = built.groups.iter().find(|g| g.folder == "Images").unwrap();
        let names: Vec<_> = images.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["d.jpg", "b.jpg"]);
        assert_eq!(built.plan.steps, steps);
        for i in &images.items {
            let Step::Move { from, .. } = &steps[i.step.unwrap()] else {
                panic!("not a move");
            };
            assert!(from.ends_with(&i.name));
        }
    }
}
