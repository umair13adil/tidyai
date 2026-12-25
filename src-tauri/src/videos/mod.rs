//! The Videos screen: works out what kind of videos a folder holds, suggests what
//! to do with them, and organizes them. Every change goes through the same preview,
//! approval and undo as the rest of TidyAI, and videos never leave this computer.
//!
//! The app window plays videos and takes still pictures from them, with the video
//! support of the system. The AI model looks at those stills.

pub mod facts;
pub mod films;
pub mod kinds;
pub mod list;
pub mod strip;
#[cfg(test)]
pub mod testing;
pub mod watch;

use crate::{
    ai,
    app::{AppState, CmdResult, PlanPreview, err, known_scan, scan, show_work, store_plan},
    history::trace,
    pictures::{
        Seeing, background,
        plan::{self as pictures, Draft, PictureFile, PicturePlan},
        vision::{self, Look, Seen},
    },
    report::{Candidate, duplicates},
    saved::{FolderScan, KnownVideos},
    skills::{Skill, count_of},
};
use kinds::Kind;
use list::{Listing, VideoFile, safe};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, atomic::Ordering},
};
use tauri::{AppHandle, Manager, State, ipc::Response};

pub const SHORT: &str = "Very short videos to review";
/// The most the window can ask for at once.
const MAX_READ: u64 = 16 << 20;

/// Something the user can do with videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    ByKind,
    ByMonth,
    RenameByDate,
    SortEpisodes,
    CleanNames,
    FilmsByGenre,
    FilmsByYear,
    FilmsByDecade,
    Copies,
    Short,
    StripDetails,
    RenameByContent {
        /// Start the name with the date it was recorded.
        with_date: bool,
    },
    BySubject,
    Describe,
}

impl Action {
    /// The window has to show the videos to the AI model first.
    fn needs_look(self) -> bool {
        matches!(
            self,
            Action::RenameByContent { .. } | Action::BySubject | Action::Describe
        )
    }
}

/// Which videos a command is about.
#[derive(Debug, Clone, Deserialize)]
pub struct Scope {
    folder: String,
    subfolders: bool,
    /// Only these. Empty means all of them.
    only: HashSet<PathBuf>,
    /// The user chose them one by one, so videos in subfolders are meant too.
    picked: bool,
}

#[derive(Default)]
pub struct VideoState {
    /// Read from the disk when it is first needed.
    seen: Mutex<Option<Seen>>,
}

fn seen_file(state: &AppState) -> PathBuf {
    state.paths.memory.with_file_name("videos.json")
}

fn with_seen<T>(app: &AppHandle, f: impl FnOnce(&mut Seen) -> T) -> T {
    let state = app.state::<VideoState>();
    let mut seen = state.seen.lock().unwrap();
    f(seen.get_or_insert_with(|| Seen::load(&seen_file(&app.state::<AppState>()))))
}

/// The videos of a folder with everything known about them.
async fn listing(app: &AppHandle, found: FolderScan, subfolders: bool) -> CmdResult<Listing> {
    let app = app.clone();
    background(move || {
        let (scan, saved) = (&found.scan, &app.state::<AppState>().saved);
        let mut known = saved.videos(&scan.dir);
        let before = known.clone();
        let mut out = list::list(scan, subfolders, &mut known);
        out.scanned = found.scanned();
        if !with_seen(&app, |s| s.len().0 == 0) {
            for v in &mut out.videos {
                if let Some(key) = fingerprint(&v.file, &mut known) {
                    v.look = with_seen(&app, |s| s.get(&key).cloned());
                }
            }
        }
        let here: HashSet<&PathBuf> = scan.files.iter().map(|f| &f.path).collect();
        known.retain(|path, _| here.contains(path));
        if known != before {
            saved.keep_videos(&scan.dir, &known);
        }
        out
    })
    .await
}

/// From last time, if the file is the same.
fn fingerprint(file: &PictureFile, known: &mut KnownVideos) -> Option<String> {
    let mut known = known
        .get_mut(&file.path)
        .filter(|k| k.is(file.size_bytes, file.modified));
    if let Some(key) = known.as_ref().and_then(|k| k.key.clone()) {
        return Some(key);
    }
    let key = vision::fingerprint(&file.path).ok()?;
    if let Some(known) = &mut known {
        known.key = Some(key.clone());
    }
    Some(key)
}

/// A video the window asks for has to be in one of the user's folders.
fn allowed_video(state: &AppState, path: String) -> CmdResult<PathBuf> {
    let path = PathBuf::from(path);
    state.policy().check_source(&path).map_err(err)?;
    if !list::is_video(&path.to_string_lossy()) {
        return Err("That isn't a video.".into());
    }
    Ok(path)
}

#[tauri::command]
pub async fn videos_list(
    app: AppHandle,
    folder: String,
    subfolders: bool,
    can_see: bool,
) -> CmdResult<Listing> {
    let state = app.state::<AppState>();
    let found = known_scan(&state, &state.allowed_folder(&folder)?).await?;
    let mut out = listing(&app, found, subfolders).await?;
    out.suggestions = list::suggest(&out.videos, can_see);
    Ok(out)
}

#[tauri::command]
pub async fn videos_size(state: State<'_, AppState>, path: String) -> CmdResult<u64> {
    let path = allowed_video(&state, path)?;
    Ok(std::fs::metadata(path).map_err(err)?.len())
}

/// Part of a video file, for the window to decode.
#[tauri::command]
pub async fn videos_read(
    state: State<'_, AppState>,
    path: String,
    start: u64,
    length: u64,
) -> CmdResult<Response> {
    let path = allowed_video(&state, path)?;
    let bytes = background(move || {
        let mut f = std::fs::File::open(path)?;
        f.seek(SeekFrom::Start(start))?;
        let mut out = Vec::new();
        f.take(length.min(MAX_READ)).read_to_end(&mut out)?;
        Ok::<_, std::io::Error>(out)
    })
    .await?
    .map_err(err)?;
    Ok(Response::new(bytes))
}

/// Shows stills of a video to the AI model and remembers what it says. `stills` is
/// one JPG in base64 with moments from the video next to each other.
#[tauri::command]
pub async fn videos_look(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    stills: String,
) -> CmdResult<Option<Look>> {
    let _seeing = Seeing::new(&state);
    let path = allowed_video(&state, path)?;
    if stills.len() > 4_000_000 {
        return Err("The pictures are too large.".into());
    }
    let look = ai::ask_seeing(&app, |server| {
        let stills = &stills;
        async move { watch::look(&server, stills).await }
    })
    .await?;
    if let Some(look) = look.clone() {
        let file = seen_file(&state);
        background(move || {
            if let Ok(key) = vision::fingerprint(&path) {
                with_seen(&app, |s| {
                    s.add(key, look);
                    // Losing it only means looking again.
                    let _ = s.save(&file);
                });
            }
        })
        .await?;
    }
    Ok(look)
}

/// The videos that show what the user is looking for, among those the model has
/// looked at. Changes nothing.
#[tauri::command]
pub async fn videos_find(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Scope,
    query: String,
) -> CmdResult<Vec<PathBuf>> {
    let _seeing = Seeing::new(&state);
    state.stop_run.store(false, Ordering::Relaxed);
    let seen: Vec<(PathBuf, Look)> = chosen(&app, &scope)
        .await?
        .into_iter()
        .filter_map(|v| Some((v.file.path, v.look?)))
        .collect();
    let mut hits: Vec<bool> = seen
        .iter()
        .map(|(_, look)| vision::mentions(look, &query))
        .collect();
    let unsure: Vec<usize> = (0..hits.len()).filter(|&i| !hits[i]).collect();
    for (n, batch) in unsure.chunks(vision::FIND_BATCH).enumerate() {
        if state.stop_run.load(Ordering::Relaxed) {
            break;
        }
        show_work(
            &app,
            "Comparing with your words".into(),
            query.clone(),
            Some(n * vision::FIND_BATCH * 100 / unsure.len()),
        );
        let looks: Vec<&Look> = batch.iter().map(|&i| &seen[i].1).collect();
        let fits = ai::ask_seeing(&app, |server| {
            let (query, looks) = (&query, &looks);
            async move { vision::find(&server, query, looks).await }
        })
        .await?;
        for i in fits {
            hits[batch[i]] = true;
        }
    }
    Ok(seen
        .into_iter()
        .zip(hits)
        .filter_map(|((p, _), hit)| hit.then_some(p))
        .collect())
}

/// How many videos TidyAI remembers what the model said about.
#[tauri::command]
pub fn videos_seen(app: AppHandle) -> usize {
    with_seen(&app, |s| s.len().0)
}

#[tauri::command]
pub fn videos_forget(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    with_seen(&app, |s| *s = Seen::default());
    match std::fs::remove_file(seen_file(&state)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
        _ => Ok(()),
    }
}

async fn chosen(app: &AppHandle, scope: &Scope) -> CmdResult<Vec<VideoFile>> {
    let state = app.state::<AppState>();
    let found = scan(&state, &state.allowed_folder(&scope.folder)?, |_| true).await?;
    let mut videos = listing(app, found, scope.subfolders).await?.videos;
    if !scope.only.is_empty() {
        videos.retain(|v| scope.only.contains(&v.file.path));
    }
    if videos.is_empty() {
        return Err("There are no videos here anymore. Refresh the folder.".into());
    }
    Ok(videos)
}

// ------------------------------------------------------------------- plans ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoPreview {
    #[serde(flatten)]
    preview: PlanPreview,
    /// The video behind each step.
    sources: Vec<(usize, PathBuf)>,
}

#[tauri::command]
pub async fn videos_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Scope,
    action: Action,
) -> CmdResult<VideoPreview> {
    let root = state.allowed_folder(&scope.folder)?;
    let videos = chosen(&app, &scope).await?;
    let copies = if action == Action::Copies {
        identical(&app, &videos).await?
    } else {
        Vec::new()
    };
    let (at, picked) = (root.clone(), scope.picked);
    let PicturePlan { built, sources } =
        background(move || make_plan(&at, videos, picked, action, copies)).await??;
    let t = vec![
        trace("Videos", built.title.clone()),
        trace(
            "Planned",
            format!(
                "{}, checked against TidyAI's folder rules",
                count_of(built.moves, "change")
            ),
        ),
    ];
    let preview = store_plan(&state, root, built, None, t, Vec::new())?;
    Ok(VideoPreview { preview, sources })
}

/// Sets of videos that are the same in every byte.
async fn identical(app: &AppHandle, videos: &[VideoFile]) -> CmdResult<Vec<Vec<PathBuf>>> {
    let stop = app.state::<AppState>().stop_run.clone();
    stop.store(false, Ordering::Relaxed);
    let files = videos
        .iter()
        .map(|v| Candidate {
            path: v.file.path.clone(),
            size: v.file.size_bytes,
        })
        .collect();
    let app = app.clone();
    let (sets, _) = background(move || {
        duplicates::find_sets(files, u64::MAX, &stop, |bytes| {
            let detail = format!("Compared {}", crate::skills::human_bytes(bytes));
            show_work(&app, "Looking for copies".into(), detail, None);
        })
    })
    .await?
    .map_err(|_| "Stopped. Nothing was changed.")?;
    Ok(sets
        .into_iter()
        .map(|s| s.into_iter().map(|c| c.path).collect())
        .collect())
}

fn make_plan(
    root: &Path,
    videos: Vec<VideoFile>,
    picked: bool,
    action: Action,
    copies: Vec<Vec<PathBuf>>,
) -> CmdResult<PicturePlan> {
    let total = videos.len();
    let many = |n: usize| count_of(n as u64, "video");
    let mut draft = Draft::for_skill(root, Skill::Videos);
    let mut notes: Vec<String> = Vec::new();
    // Films get their own folder, unless this folder is only for films already.
    let mostly_films = videos.iter().filter(|v| v.kind == Kind::Film).count() * 5 >= total * 4;
    let moves = matches!(
        action,
        Action::ByKind
            | Action::ByMonth
            | Action::SortEpisodes
            | Action::FilmsByGenre
            | Action::FilmsByYear
            | Action::FilmsByDecade
            | Action::BySubject
    );
    // Subfolders are often sorted by hand, such as one for each trip.
    let (videos, below): (Vec<_>, Vec<_>) = videos
        .into_iter()
        .partition(|v| !moves || picked || v.file.folder.is_empty());
    if videos.is_empty() {
        return Err("All videos here are in subfolders already, so TidyAI leaves them there. To move some anyway, select them first.".into());
    }
    if !below.is_empty() {
        notes.push(match below.len() {
            1 => "1 video in subfolders stays where it is.".into(),
            n => format!("{} in subfolders stay where they are.", many(n)),
        });
    }
    let unseen = videos.iter().filter(|v| v.look.is_none()).count();
    if action.needs_look() && unseen > 0 && unseen < videos.len() {
        notes.push(format!(
            "The AI model hasn't looked at {}, so this leaves {} out.",
            many(unseen),
            if unseen == 1 { "it" } else { "them" }
        ));
    }
    let film_folder = |name: &str| {
        if mostly_films {
            name.to_string()
        } else {
            format!("{}/{name}", Kind::Film.folder())
        }
    };
    let films = || {
        videos
            .iter()
            .filter_map(|v| Some((v, v.film.as_ref()?)))
            .collect::<Vec<_>>()
    };

    let (title, nothing): (String, &str) = match action {
        Action::ByKind => {
            let known: Vec<_> = videos.iter().filter(|v| v.kind != Kind::Other).collect();
            known
                .iter()
                .for_each(|v| send(&mut draft, v, v.kind.folder(), None));
            if known.len() < videos.len() {
                notes.push(format!(
                    "TidyAI can't tell the kind of {}, so nothing happens to {}.",
                    many(videos.len() - known.len()),
                    if videos.len() - known.len() == 1 {
                        "it"
                    } else {
                        "them"
                    }
                ));
            }
            (
                format!("Sort {} by kind", many(known.len())),
                "TidyAI can't tell what kind these videos are.",
            )
        }
        Action::ByMonth => {
            for v in &videos {
                send(&mut draft, v, v.taken.get(..7).unwrap_or("No date"), None);
            }
            notes.extend(unsure_dates(&videos));
            (
                format!("Sort {} by month recorded", many(videos.len())),
                "These videos are already in the right folders.",
            )
        }
        Action::RenameByDate => {
            videos.iter().for_each(|v| rename(&mut draft, v, &v.taken));
            notes.extend(unsure_dates(&videos));
            (
                format!("Rename {} by date recorded", many(videos.len())),
                "These videos are already named by date.",
            )
        }
        Action::SortEpisodes => {
            let mut n = 0;
            for v in &videos {
                if let Some(e) = kinds::episode(&v.file.name) {
                    n += 1;
                    let folder = format!("{}/Season {}", safe(&e.show), e.season);
                    send(&mut draft, v, &folder, None);
                }
            }
            (
                format!("Sort {} by show and season", count_of(n, "episode")),
                "No file name here has a season and an episode, such as \u{201c}S01E02\u{201d}.",
            )
        }
        Action::CleanNames => {
            for v in &videos {
                if let Some(name) = list::clean_name(v) {
                    rename(&mut draft, v, &name);
                }
            }
            (
                "Clean up film and show names".into(),
                "These names are fine already, or TidyAI can't tell the title and year.",
            )
        }
        Action::FilmsByGenre => {
            let films = films();
            let mut unknown = 0;
            for (v, f) in &films {
                match f.genres.first() {
                    Some(genre) => {
                        let rest = f.genres[1..].join(", ").to_lowercase();
                        let note = (!rest.is_empty()).then(|| format!("also {rest}"));
                        send(&mut draft, v, &film_folder(genre), note);
                    }
                    None => unknown += 1,
                }
            }
            if unknown > 0 {
                notes.push(format!(
                    "{} {} not in TidyAI's list of films, so {} where {}. A clear name with the year helps, such as \u{201c}Title (2021)\u{201d}.",
                    count_of(unknown, "film"),
                    if unknown == 1 { "is" } else { "are" },
                    if unknown == 1 { "it stays" } else { "they stay" },
                    if unknown == 1 { "it is" } else { "they are" }
                ));
            }
            (
                format!(
                    "Sort {} by genre",
                    count_of(films.len() as u64 - unknown, "film")
                ),
                "TidyAI's list of films has none of these.",
            )
        }
        Action::FilmsByYear | Action::FilmsByDecade => {
            let films = films();
            let mut unknown = 0;
            for (v, f) in &films {
                match f.year {
                    Some(y) if action == Action::FilmsByYear => {
                        send(&mut draft, v, &film_folder(&y.to_string()), None);
                    }
                    Some(y) => {
                        send(
                            &mut draft,
                            v,
                            &film_folder(&format!("{}s", y / 10 * 10)),
                            None,
                        );
                    }
                    None => unknown += 1,
                }
            }
            if unknown > 0 {
                notes.push(format!(
                    "TidyAI doesn't know the year of {}, so nothing happens to {}.",
                    count_of(unknown, "film"),
                    if unknown == 1 { "it" } else { "them" }
                ));
            }
            (
                format!(
                    "Sort {} by {}",
                    count_of(films.len() as u64 - unknown, "film"),
                    if action == Action::FilmsByYear {
                        "release year"
                    } else {
                        "decade"
                    }
                ),
                "No film here has a year TidyAI knows.",
            )
        }
        Action::Copies => {
            let mut n = 0;
            for set in &copies {
                let mut of: Vec<_> = videos
                    .iter()
                    .filter(|v| set.contains(&v.file.path))
                    .collect();
                // The shortest name is mostly the original, without "(1)" or "copy".
                of.sort_by_key(|v| (v.file.name.chars().count(), v.file.path.clone()));
                let Some((keep, extra)) = of.split_first() else {
                    continue;
                };
                for v in extra {
                    n += 1;
                    let note = Some(format!("same as {}", keep.file.name));
                    draft.send_to(&v.file, crate::skills::REVIEW_FOLDER, note);
                }
            }
            notes.push("One of each stays. The others go to one folder, where you can check them and delete them yourself.".into());
            (
                format!(
                    "Move {} aside",
                    count_of(n, "identical copy").replace("copys", "copies")
                ),
                "No two videos here are identical.",
            )
        }
        Action::Short => {
            let short: Vec<_> = videos
                .iter()
                .filter(|v| v.facts.seconds.is_some_and(|s| s < list::SHORT_SECONDS))
                .collect();
            for v in &short {
                let note = v.facts.seconds.map(|s| format!("{s:.1} seconds"));
                send(&mut draft, v, SHORT, note);
            }
            (
                format!(
                    "Move {} aside",
                    count_of(short.len() as u64, "very short video")
                ),
                "There are no very short videos here.",
            )
        }
        Action::StripDetails => {
            let (can, cannot): (Vec<_>, Vec<_>) =
                videos.iter().partition(|v| strip::supports(&v.file.path));
            can.iter().for_each(|v| draft.clean_video(&v.file));
            if !cannot.is_empty() {
                notes.push(format!(
                    "TidyAI can do this for MP4 and MOV, so it leaves {} out.",
                    many(cannot.len())
                ));
            }
            notes.push("Removes the place, date, camera and any other text stored inside the file. The video itself still shows and says what it does.".into());
            (format!("Remove private details: {}", many(can.len())), "")
        }
        Action::RenameByContent { with_date } => {
            for v in &videos {
                let stem = v.look.as_ref().and_then(|l| vision::file_stem(&l.title));
                match (stem, v.taken.get(..10)) {
                    (Some(s), Some(day)) if with_date && !v.date_unsure => {
                        rename(&mut draft, v, &format!("{day} {s}"));
                    }
                    (Some(s), _) => rename(&mut draft, v, &s),
                    _ => {}
                }
            }
            (
                format!("Rename {} by what they show", many(videos.len() - unseen)),
                "TidyAI found no better names for these videos.",
            )
        }
        Action::BySubject => {
            for v in &videos {
                if let Some(l) = &v.look {
                    send(&mut draft, v, watch::folder_for(&l.kind), None);
                }
            }
            (
                format!("Sort {} by subject", many(videos.len() - unseen)),
                "These videos are already in the right folders.",
            )
        }
        Action::Describe => {
            let seen: Vec<_> = videos
                .iter()
                .filter_map(|v| Some((v.file.clone(), v.look.clone()?)))
                .collect();
            if let Some((first, _)) = seen.first() {
                let text = pictures::descriptions(&seen);
                draft.text("Video descriptions.txt", first, text, many(seen.len()));
            }
            (
                format!("Descriptions of {}", many(seen.len())),
                "The AI model couldn't describe any of these videos.",
            )
        }
    };
    if draft.is_empty() {
        return Err(nothing.into());
    }
    let note = (!notes.is_empty()).then(|| notes.join(" "));
    Ok(draft.finish(title, total, note))
}

/// Moves a video, and its subtitles with it.
fn send(draft: &mut Draft, v: &VideoFile, folder: &str, note: Option<String>) {
    draft.send_to(&v.file, folder, note);
    for s in &v.subtitles {
        draft.send_to(s, folder, Some("subtitles".into()));
        draft.belongs_to(&v.file);
    }
}

fn rename(draft: &mut Draft, v: &VideoFile, stem: &str) {
    draft.rename(&v.file, stem);
    let old = kinds::stem(&v.file.name);
    for s in &v.subtitles {
        // "Film.en.srt" keeps its "en".
        let middle = kinds::stem(&s.name).strip_prefix(old).unwrap_or_default();
        draft.rename(s, &format!("{stem}{middle}"));
        draft.belongs_to(&v.file);
    }
}

fn unsure_dates(videos: &[VideoFile]) -> Option<String> {
    let n = videos.iter().filter(|v| v.date_unsure).count();
    (n > 0).then(|| {
        format!(
            "{} {} no recording date, so TidyAI uses the date of the file.",
            count_of(n as u64, "video"),
            if n == 1 { "has" } else { "have" }
        )
    })
}

#[cfg(test)]
mod tests;
