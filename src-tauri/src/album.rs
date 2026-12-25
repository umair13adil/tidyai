//! The memories TidyAI keeps for the Memories screen: moments it found in a folder,
//! and the collages and videos made from them. Kept in `album.json` on this computer.
//! Only paths, dates and the user's choices are kept, never a copy of a photo.

use crate::{
    app::{AppState, CmdResult},
    history::now,
    pictures::{background, moments::Kind},
    skills::folder_name,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{State, ipc::Response};

/// The oldest memories without anything made from them are dropped first.
const MOST: usize = 200;
/// Far more than Memories makes.
const MAX_SHARED: u64 = 100 * 1024 * 1024;
const GONE: &str = "This memory isn't there anymore. Look for moments again in Images.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub path: PathBuf,
    /// "YYYY-MM-DD", if known.
    pub date: Option<String>,
}

/// A picture or video made from a memory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub path: PathBuf,
    /// Seconds since 1970.
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Memory {
    id: String,
    folder: PathBuf,
    kind: Kind,
    title: String,
    subtitle: String,
    photos: Vec<Shot>,
    /// When it was found or last used, in seconds since 1970.
    at: u64,
    /// The style, music and other choices of the last thing made. Only the window
    /// knows what is in it.
    #[serde(default)]
    setup: Option<serde_json::Value>,
    #[serde(default)]
    made: Vec<Work>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Memories {
    memories: Vec<Memory>,
    /// Gives each memory its own id.
    next: u64,
}

#[derive(Default)]
pub struct Album(Mutex<Option<Memories>>);

/// A moment as the window found it.
#[derive(Debug, Clone, Deserialize)]
pub struct Found {
    kind: Kind,
    title: String,
    subtitle: String,
    photos: Vec<Shot>,
    /// The user put these photos together.
    #[serde(default)]
    chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    id: String,
    folder: PathBuf,
    folder_name: String,
    kind: Kind,
    title: String,
    subtitle: String,
    /// The photos that are still there.
    photos: Vec<Shot>,
    missing: usize,
    at: u64,
    setup: Option<serde_json::Value>,
    /// Newest first, without files that were moved or deleted.
    made: Vec<Work>,
    /// Why it can't be opened now.
    away: Option<&'static str>,
}

impl Memories {
    fn load(file: &Path) -> Self {
        fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Adds a moment, or updates it if it was found before. Returns its id.
    fn keep(&mut self, folder: &Path, found: Found, at: u64) -> String {
        let same = |m: &Memory| {
            let shared = m
                .photos
                .iter()
                .filter(|a| found.photos.iter().any(|b| a.path == b.path))
                .count();
            let (a, b) = (m.photos.len(), found.photos.len());
            // A new search can find a few more photos of the same trip.
            let enough = if found.chosen {
                shared == a && shared == b
            } else {
                shared * 2 >= a.min(b)
            };
            m.folder == folder && m.kind == found.kind && enough
        };
        let title = lasting_title(&found);
        if let Some(m) = self.memories.iter_mut().find(|m| same(m)) {
            m.title = title;
            m.subtitle = found.subtitle;
            m.photos = found.photos;
            m.at = at;
            return m.id.clone();
        }
        self.next += 1;
        let id = self.next.to_string();
        self.memories.push(Memory {
            id: id.clone(),
            folder: folder.to_path_buf(),
            kind: found.kind,
            title,
            subtitle: found.subtitle,
            photos: found.photos,
            at,
            setup: None,
            made: Vec::new(),
        });
        while self.memories.len() > MOST {
            let oldest = (0..self.memories.len())
                .min_by_key(|i| {
                    let m = &self.memories[*i];
                    (!m.made.is_empty(), m.at)
                })
                .unwrap();
            self.memories.remove(oldest);
        }
        id
    }

    fn made(&mut self, id: &str, path: PathBuf, setup: serde_json::Value, at: u64) -> bool {
        let Some(m) = self.memories.iter_mut().find(|m| m.id == id) else {
            return false;
        };
        m.made.retain(|w| w.path != path);
        m.made.push(Work { path, at });
        m.setup = Some(setup);
        m.at = at;
        true
    }

    /// TidyAI moved or renamed files. Returns whether any of them are in a memory.
    fn moved(&mut self, moves: &HashMap<PathBuf, PathBuf>) -> bool {
        let mut any = false;
        for m in &mut self.memories {
            let shots = m.photos.iter_mut().map(|p| &mut p.path);
            for path in shots.chain(m.made.iter_mut().map(|w| &mut w.path)) {
                if let Some(to) = moves.get(path) {
                    path.clone_from(to);
                    any = true;
                }
            }
            // The photos that were left out are in the choices.
            let left = m.setup.as_mut().and_then(|s| s.get_mut("left"));
            for path in left.and_then(|l| l.as_array_mut()).into_iter().flatten() {
                if let Some(to) = path.as_str().and_then(|p| moves.get(Path::new(p))) {
                    *path = to.to_string_lossy().into();
                }
            }
        }
        any
    }
}

/// "7 years ago this week" is only true this week, so the month is kept instead.
fn lasting_title(found: &Found) -> String {
    let date = found.photos.iter().find_map(|p| p.date.as_deref());
    let month = date.and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    match (found.kind, month) {
        (Kind::ThisWeek, Some(d)) => format!("A week in {}", d.format("%B %Y")),
        _ => found.title.clone(),
    }
}

/// What the window can show of a memory now.
fn view(m: Memory, allowed: &[PathBuf]) -> Kept {
    let away = if !allowed.contains(&m.folder) {
        Some("Its folder isn't in TidyAI anymore. Add the folder again to open it.")
    } else if !m.folder.is_dir() {
        Some("Its folder can't be found. It may be on a drive that isn't connected.")
    } else {
        None
    };
    let all = m.photos.len();
    let mut photos = m.photos;
    let mut made = m.made;
    if away.is_none() {
        photos.retain(|p| p.path.is_file());
        made.retain(|w| w.path.is_file());
    }
    made.reverse();
    Kept {
        id: m.id,
        folder_name: folder_name(&m.folder),
        folder: m.folder,
        kind: m.kind,
        title: m.title,
        subtitle: m.subtitle,
        missing: all - photos.len(),
        photos,
        at: m.at,
        setup: m.setup,
        made,
        away,
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn with<T>(app: &AppState, album: &Album, f: impl FnOnce(&mut Memories) -> T) -> T {
    let mut all = album.0.lock().unwrap();
    f(all.get_or_insert_with(|| Memories::load(&file(app))))
}

/// Like `with`, and writes the change to the disk.
fn change<T>(app: &AppState, album: &Album, f: impl FnOnce(&mut Memories) -> T) -> CmdResult<T> {
    with(app, album, |all| {
        let out = f(all);
        crate::settings::write_json(all, &file(app))
            .map_err(|e| format!("TidyAI couldn't save your memories: {e}"))?;
        Ok(out)
    })
}

fn file(app: &AppState) -> PathBuf {
    app.paths.memory.with_file_name("album.json")
}

async fn views(app: &AppState, memories: Vec<Memory>) -> CmdResult<Vec<Kept>> {
    let allowed = app.settings.lock().unwrap().folders.clone();
    // Looking for the files can be slow on a network drive.
    background(move || memories.into_iter().map(|m| view(m, &allowed)).collect()).await
}

/// All memories, the last used first.
#[tauri::command]
pub async fn album_list(
    state: State<'_, AppState>,
    album: State<'_, Album>,
) -> CmdResult<Vec<Kept>> {
    let mut all = with(&state, &album, |a| a.memories.clone());
    all.sort_by_key(|m| std::cmp::Reverse(m.at));
    views(&state, all).await
}

/// Keeps moments that were found in a folder. The answer has the same order.
#[tauri::command]
pub async fn album_keep(
    state: State<'_, AppState>,
    album: State<'_, Album>,
    folder: String,
    moments: Vec<Found>,
) -> CmdResult<Vec<Kept>> {
    let dir = state.allowed_folder(&folder)?;
    let inside = |f: &Found| f.photos.iter().all(|p| p.path.starts_with(&dir));
    if !moments.iter().all(inside) {
        return Err("These photos are from another folder.".into());
    }
    let kept = change(&state, &album, |all| {
        let ids: Vec<String> = moments
            .into_iter()
            .map(|m| all.keep(&dir, m, now()))
            .collect();
        ids.iter()
            .filter_map(|id| all.memories.iter().find(|m| m.id == *id).cloned())
            .collect::<Vec<_>>()
    })?;
    views(&state, kept).await
}

/// Notes a picture or video that was made from a memory.
#[tauri::command]
pub async fn album_made(
    state: State<'_, AppState>,
    album: State<'_, Album>,
    id: String,
    path: PathBuf,
    setup: serde_json::Value,
) -> CmdResult<()> {
    state.policy().check_source(&path).map_err(err)?;
    if change(&state, &album, |all| all.made(&id, path, setup, now()))? {
        Ok(())
    } else {
        Err(GONE.into())
    }
}

/// Follows photos and saved files that TidyAI moved, so a memory survives tidying up.
#[tauri::command]
pub async fn album_moved(
    state: State<'_, AppState>,
    album: State<'_, Album>,
    moves: Vec<(PathBuf, PathBuf)>,
) -> CmdResult<()> {
    let moves = moves.into_iter().collect();
    // Most runs have nothing to do with memories, so there is nothing to write.
    if with(&state, &album, |all| all.moved(&moves)) {
        change(&state, &album, |_| ())?;
    }
    Ok(())
}

/// Takes a memory out of the list. Photos and saved files stay where they are.
#[tauri::command]
pub async fn album_remove(
    state: State<'_, AppState>,
    album: State<'_, Album>,
    id: String,
) -> CmdResult<()> {
    change(&state, &album, |all| all.memories.retain(|m| m.id != id))
}

/// A file made from a memory, for the share window of the system.
#[tauri::command]
pub async fn album_read(
    state: State<'_, AppState>,
    album: State<'_, Album>,
    path: PathBuf,
) -> CmdResult<Response> {
    let ours = with(&state, &album, |all| {
        all.memories
            .iter()
            .any(|m| m.made.iter().any(|w| w.path == path))
    });
    if !ours {
        return Err(GONE.into());
    }
    state.policy().check_source(&path).map_err(err)?;
    let bytes = background(move || {
        if fs::metadata(&path)?.len() > MAX_SHARED {
            return Err(io::Error::other(
                "The file is too large to share from here.",
            ));
        }
        fs::read(path)
    })
    .await?
    .map_err(err)?;
    Ok(Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(kind: Kind, title: &str, names: &[&str]) -> Found {
        let shot = |n: &&str| Shot {
            path: Path::new("/photos").join(n),
            date: Some("2019-07-10".into()),
        };
        Found {
            kind,
            title: title.into(),
            subtitle: String::new(),
            photos: names.iter().map(shot).collect(),
            chosen: false,
        }
    }

    #[test]
    fn finding_a_moment_again_keeps_what_was_made() {
        let mut all = Memories::default();
        let dir = Path::new("/photos");
        let trip = all.keep(dir, found(Kind::Trip, "3 days", &["a", "b", "c"]), 1);
        assert!(all.made(
            &trip,
            "/photos/x.mp4".into(),
            serde_json::json!({"style": "film"}),
            2
        ));

        let again = all.keep(dir, found(Kind::Trip, "4 days", &["b", "c", "d", "e"]), 3);
        let other = all.keep(dir, found(Kind::Trip, "Rome", &["r", "s", "t"]), 4);
        assert_eq!(trip, again);
        assert_ne!(trip, other);
        assert_eq!(all.memories.len(), 2);
        let m = &all.memories[0];
        assert_eq!(
            (m.title.as_str(), m.photos.len(), m.made.len()),
            ("4 days", 4, 1)
        );
        assert!(m.setup.is_some());
    }

    #[test]
    fn chosen_photos_are_one_memory_only_if_all_are_the_same() {
        let mut all = Memories::default();
        let mut some = found(Kind::People, "", &["a", "b", "c"]);
        some.chosen = true;
        let first = all.keep(Path::new("/photos"), some.clone(), 1);
        assert_eq!(first, all.keep(Path::new("/photos"), some.clone(), 2));
        some.photos.pop();
        assert_ne!(first, all.keep(Path::new("/photos"), some, 3));
    }

    #[test]
    fn a_title_stays_true_next_week() {
        let m = found(Kind::ThisWeek, "7 years ago this week", &["a"]);
        assert_eq!(lasting_title(&m), "A week in July 2019");
        assert_eq!(lasting_title(&found(Kind::Trip, "Rome", &["a"])), "Rome");
    }

    #[test]
    fn a_full_list_drops_the_oldest_without_work() {
        let mut all = Memories::default();
        let dir = Path::new("/photos");
        let used = all.keep(dir, found(Kind::Day, "first", &["0"]), 0);
        all.made(&used, "/photos/x.jpg".into(), serde_json::Value::Null, 0);
        for i in 1..=MOST {
            all.keep(dir, found(Kind::Day, "", &[&i.to_string()]), i as u64);
        }
        assert_eq!(all.memories.len(), MOST);
        assert!(all.memories.iter().any(|m| m.id == used));
        assert!(!all.memories.iter().any(|m| m.at == 1));
    }

    #[test]
    fn moved_photos_stay_in_their_memory() {
        let mut all = Memories::default();
        let id = all.keep(Path::new("/photos"), found(Kind::Trip, "", &["a", "b"]), 1);
        let setup = serde_json::json!({"left": ["/photos/a", "/photos/b"]});
        all.made(&id, "/photos/x.mp4".into(), setup, 1);
        let to = |a: &str, b: &str| (PathBuf::from(a), PathBuf::from(b));
        assert!(all.moved(&HashMap::from([
            to("/photos/a", "/photos/2019/a"),
            to("/photos/x.mp4", "/photos/y.mp4"),
        ])));
        let m = &all.memories[0];
        assert_eq!(m.photos[0].path, Path::new("/photos/2019/a"));
        assert_eq!(m.photos[1].path, Path::new("/photos/b"));
        assert_eq!(m.made[0].path, Path::new("/photos/y.mp4"));
        assert_eq!(
            m.setup.as_ref().unwrap()["left"],
            serde_json::json!(["/photos/2019/a", "/photos/b"])
        );
        assert!(!all.moved(&HashMap::from([to("/other", "/new")])));
    }

    #[test]
    fn missing_files_and_folders_are_noticed() {
        let dir = std::env::temp_dir().join(format!("tidy-album-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.jpg"), "x").unwrap();
        fs::write(dir.join("m.mp4"), "x").unwrap();
        let mut all = Memories::default();
        let mut m = found(Kind::Trip, "Trip", &["a.jpg", "gone.jpg"]);
        m.photos
            .iter_mut()
            .for_each(|p| p.path = dir.join(p.path.file_name().unwrap()));
        let id = all.keep(&dir, m, 1);
        for name in ["m.mp4", "undone.mp4"] {
            all.made(&id, dir.join(name), serde_json::Value::Null, 2);
        }
        let kept = view(all.memories[0].clone(), std::slice::from_ref(&dir));
        assert_eq!(
            (kept.photos.len(), kept.missing, kept.made.len()),
            (1, 1, 1)
        );
        assert!(kept.away.is_none());
        assert!(view(all.memories[0].clone(), &[]).away.is_some());
        fs::remove_dir_all(&dir).unwrap();
        assert!(view(all.memories[0].clone(), &[dir]).away.is_some());
    }
}
