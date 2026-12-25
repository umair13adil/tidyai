//! The Images screen: look at a folder of pictures, and organize, edit or search
//! them. Every change goes through the same preview, approval and undo as the rest
//! of TidyAI, and pictures never leave this computer.

pub mod edit;
pub mod faces;
pub mod moments;
pub mod plan;
pub mod vision;
pub mod worker;

use crate::{
    ai,
    app::{AppState, CmdResult, PlanPreview, err, known_scan, scan, show_work, store_plan},
    history::trace,
    naming,
    saved::{FolderScan, Scanned},
    skills::{count_of, thousands},
};
use edit::{BLURRY, Details, Edit, Measure};
use faces::Portrait;
use moments::{Candidate, Moment, Photo};
use plan::{Draft, Listing, PictureFile, PicturePlan, Taken};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Instant,
};
use tauri::{AppHandle, Manager, State};
use vision::{Look, Seen, Understood};

/// Something the user can do with pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    RenameByContent {
        /// Start the name with the date it was taken.
        with_date: bool,
    },
    SortBySubject,
    Describe,
    ReadText,
    GroupByMonth,
    RenameByDate,
    Similar,
    Blurry,
    Edit {
        edit: Edit,
    },
    Pdf,
}

/// Which pictures a command is about.
#[derive(Debug, Clone, Deserialize)]
pub struct Scope {
    folder: String,
    subfolders: bool,
    /// Only these. Empty means all of them.
    only: HashSet<PathBuf>,
}

#[derive(Default)]
pub struct PictureState {
    /// Read from the disk when it is first needed.
    seen: Mutex<Option<Seen>>,
    /// Counts the checks for faces, so that one for another folder ends the last.
    checks: AtomicUsize,
}

fn seen_file(state: &AppState) -> PathBuf {
    state.paths.memory.with_file_name("pictures.json")
}

fn with_seen<T>(app: &AppHandle, f: impl FnOnce(&mut Seen) -> T) -> T {
    let state = app.state::<PictureState>();
    let mut seen = state.seen.lock().unwrap();
    f(seen.get_or_insert_with(|| Seen::load(&seen_file(&app.state::<AppState>()))))
}

fn save_seen(app: &AppHandle) {
    let file = seen_file(&app.state::<AppState>());
    // Losing it only means looking again.
    let _ = with_seen(app, |s| s.save(&file));
}

pub(crate) async fn background<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)
}

async fn listing(found: FolderScan, subfolders: bool) -> CmdResult<Listing> {
    background(move || plan::list(&found.scan, subfolders)).await
}

/// The pictures in `scope`, and how many there are without the selection.
async fn chosen(state: &AppState, scope: &Scope) -> CmdResult<Vec<PictureFile>> {
    let dir = state.allowed_folder(&scope.folder)?;
    let found = scan(state, &dir, |_| true).await?;
    let mut pictures = listing(found, scope.subfolders).await?.pictures;
    if !scope.only.is_empty() {
        pictures.retain(|p| scope.only.contains(&p.path));
    }
    if pictures.is_empty() {
        return Err("There are no pictures here anymore. Refresh the folder.".into());
    }
    Ok(pictures)
}

/// A picture the UI asks for has to be in one of the user's folders.
fn allowed_picture(state: &AppState, path: String) -> CmdResult<PathBuf> {
    let path = PathBuf::from(path);
    state.policy().check_source(&path).map_err(err)?;
    if !plan::is_picture(&path.to_string_lossy()) {
        return Err("That isn't a picture.".into());
    }
    Ok(path)
}

#[derive(Serialize)]
pub struct ScannedPictures {
    #[serde(flatten)]
    listing: Listing,
    #[serde(flatten)]
    scanned: Scanned,
}

#[tauri::command]
pub async fn pictures_list(
    state: State<'_, AppState>,
    folder: String,
    subfolders: bool,
) -> CmdResult<ScannedPictures> {
    let found = known_scan(&state, &state.allowed_folder(&folder)?).await?;
    Ok(ScannedPictures {
        scanned: found.scanned(),
        listing: listing(found, subfolders).await?,
    })
}

/// A small copy to show, as a JPG in base64.
#[tauri::command]
pub async fn pictures_thumb(
    state: State<'_, AppState>,
    path: String,
    max: u32,
) -> CmdResult<String> {
    let path = allowed_picture(&state, path)?;
    background(move || worker::thumb(path, max.clamp(64, 2400)))
        .await?
        .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureDetails {
    width: u32,
    height: u32,
    #[serde(flatten)]
    details: Details,
    /// What the AI model said about it before.
    look: Option<Look>,
}

#[tauri::command]
pub async fn pictures_details(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> CmdResult<PictureDetails> {
    let path = allowed_picture(&state, path)?;
    background(move || {
        let (width, height) =
            worker::run(&worker::Job::Size { path: path.clone() }).map_err(err)?;
        let look = vision::fingerprint(&path)
            .ok()
            .and_then(|key| with_seen(&app, |s| s.get(&key).cloned()));
        Ok(PictureDetails {
            width,
            height,
            details: worker::details(path),
            look,
        })
    })
    .await?
}

/// Answers a question about one picture, or copies its text if there is no question.
#[tauri::command]
pub async fn pictures_ask_one(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    question: Option<String>,
) -> CmdResult<String> {
    let _seeing = Seeing::new(&state);
    let path = allowed_picture(&state, path)?;
    let max = match question {
        Some(_) => vision::LOOK_PIXELS,
        None => vision::READ_PIXELS,
    };
    let picture = background(move || worker::thumb(path, max))
        .await?
        .map_err(err)?;
    ai::ask_seeing(&app, |server| {
        let (picture, question) = (&picture, &question);
        async move {
            match question {
                Some(q) => vision::answer(&server, picture, q).await,
                None => Ok(vision::read(&server, picture)
                    .await?
                    .unwrap_or_else(|| "There is no text in this picture.".into())),
            }
        }
    })
    .await
}

/// How much TidyAI remembers about pictures.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remembered {
    described: usize,
    checked_for_faces: usize,
}

#[tauri::command]
pub fn pictures_seen(app: AppHandle) -> Remembered {
    let (described, checked_for_faces) = with_seen(&app, |s| s.len());
    Remembered {
        described,
        checked_for_faces,
    }
}

#[tauri::command]
pub fn pictures_forget(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    with_seen(&app, |s| *s = Seen::default());
    match std::fs::remove_file(seen_file(&state)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
        _ => Ok(()),
    }
}

// ------------------------------------------------------------ slow reading ---

const STOPPED: &str = "Stopped. Nothing was changed.";

fn stopped(app: &AppHandle) -> bool {
    app.state::<AppState>().stop_run.load(Ordering::Relaxed)
}

/// While it lives, the folder recommendations leave the AI model alone.
pub(crate) struct Seeing<'a>(&'a AppState);

impl<'a> Seeing<'a> {
    pub(crate) fn new(state: &'a AppState) -> Self {
        state.seeing.fetch_add(1, Ordering::SeqCst);
        state.advice.interrupt();
        Self(state)
    }
}

impl Drop for Seeing<'_> {
    fn drop(&mut self) {
        self.0.seeing.fetch_sub(1, Ordering::SeqCst);
    }
}

fn start_work(app: &AppHandle) {
    app.state::<AppState>()
        .stop_run
        .store(false, Ordering::Relaxed);
}

/// "About 3 minutes left", from the pace so far. The first picture doesn't count,
/// because the model has to load for it.
fn time_left(second: Option<Instant>, done: usize, left: usize) -> String {
    let Some(started) = second.filter(|_| done > 1) else {
        return "The first one takes longer, because the AI model has to start".into();
    };
    let secs = started.elapsed().as_secs_f64() / (done - 1) as f64 * left as f64;
    match (secs / 60.0).round() as u64 {
        0 => "Less than a minute left".into(),
        n => format!("About {} left", count_of(n, "minute")),
    }
}

/// What came out of going through pictures one by one.
struct Went<T> {
    found: Vec<(PictureFile, T)>,
    failed: usize,
    stopped: bool,
}

/// Shows each picture to the model, except those it has seen before. Stopping keeps
/// what it saw so far.
async fn look_at(app: &AppHandle, pictures: Vec<PictureFile>) -> CmdResult<Went<Look>> {
    start_work(app);
    let mut went = Went {
        found: Vec::new(),
        failed: 0,
        stopped: false,
    };
    let (total, mut started, mut new) = (pictures.len(), None, 0);
    for (i, p) in pictures.into_iter().enumerate() {
        if stopped(app) {
            went.stopped = true;
            break;
        }
        let path = p.path.clone();
        let key = background(move || vision::fingerprint(&path)).await?;
        let Ok(key) = key else {
            went.failed += 1;
            continue;
        };
        if let Some(look) = with_seen(app, |s| s.get(&key).cloned()) {
            went.found.push((p, look));
            continue;
        }
        show_work(
            app,
            format!("Looking at picture {} of {total}", i + 1),
            format!("{} \u{b7} {}", time_left(started, new, total - i), p.name),
            Some(i * 100 / total),
        );
        let path = p.path.clone();
        let small = background(move || worker::thumb(path, vision::LOOK_PIXELS)).await?;
        let Ok(small) = small else {
            went.failed += 1;
            continue;
        };
        let asked = ai::ask_seeing(app, |server| {
            let small = &small;
            async move { vision::look(&server, small).await }
        })
        .await;
        let look = match asked {
            Ok(look) => look,
            // Keep what is done. Without any result, say what is wrong.
            Err(e) if went.found.is_empty() => return Err(e),
            Err(_) => None,
        };
        started.get_or_insert_with(Instant::now);
        new += 1;
        match look {
            Some(look) => {
                with_seen(app, |s| s.add(key, look.clone()));
                if new % 10 == 0 {
                    save_seen(app);
                }
                went.found.push((p, look));
            }
            None => went.failed += 1,
        }
    }
    if new > 0 {
        save_seen(app);
    }
    if went.stopped && went.found.is_empty() {
        return Err(STOPPED.into());
    }
    Ok(went)
}

/// Runs a quick check on every picture, a few at a time.
async fn check_all<T: Send + 'static>(
    app: &AppHandle,
    title: &'static str,
    pictures: Vec<PictureFile>,
    check: impl Fn(&PictureFile) -> std::io::Result<T> + Send + Sync + 'static,
) -> CmdResult<Went<T>> {
    start_work(app);
    let app = app.clone();
    background(move || {
        let (next, total) = (AtomicUsize::new(0), pictures.len());
        let halted = AtomicBool::new(false);
        let mut results: Vec<(usize, std::io::Result<T>)> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..3)
                .map(|_| {
                    scope.spawn(|| {
                        let mut out = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(p) = pictures.get(i) else {
                                return out;
                            };
                            if stopped(&app) {
                                halted.store(true, Ordering::Relaxed);
                                return out;
                            }
                            if i % 5 == 0 {
                                show_work(
                                    &app,
                                    title.into(),
                                    format!(
                                        "{} of {}",
                                        thousands(i as u64),
                                        thousands(total as u64)
                                    ),
                                    Some(i * 100 / total),
                                );
                            }
                            out.push((i, check(p)));
                        }
                    })
                })
                .collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap_or_default())
                .collect()
        });
        results.sort_by_key(|(i, _)| *i);
        let mut went = Went {
            found: Vec::new(),
            failed: 0,
            stopped: halted.into_inner(),
        };
        for (i, r) in results {
            match r {
                Ok(v) => went.found.push((pictures[i].clone(), v)),
                Err(_) => went.failed += 1,
            }
        }
        went
    })
    .await
}

// ----------------------------------------------------------------- finding ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    paths: Vec<PathBuf>,
    /// How many pictures were looked at.
    looked: usize,
    failed: usize,
    stopped: bool,
}

/// The pictures that show what the user is looking for. Changes nothing.
#[tauri::command]
pub async fn pictures_find(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Scope,
    query: String,
) -> CmdResult<Found> {
    let _seeing = Seeing::new(&state);
    let mut went = look_at(&app, chosen(&state, &scope).await?).await?;
    // Stopping the first part still searches what it has looked at.
    start_work(&app);
    let mut hits: Vec<bool> = went
        .found
        .iter()
        .map(|(_, look)| vision::mentions(look, &query))
        .collect();
    let unsure: Vec<usize> = (0..hits.len()).filter(|&i| !hits[i]).collect();
    for (n, batch) in unsure.chunks(vision::FIND_BATCH).enumerate() {
        if stopped(&app) {
            went.stopped = true;
            break;
        }
        show_work(
            &app,
            "Comparing with your words".into(),
            query.clone(),
            Some(n * vision::FIND_BATCH * 100 / unsure.len()),
        );
        let looks: Vec<&Look> = batch.iter().map(|&i| &went.found[i].1).collect();
        let fits = ai::ask_seeing(&app, |server| {
            let (query, looks) = (&query, &looks);
            async move { vision::find(&server, query, looks).await }
        })
        .await?;
        for i in fits {
            hits[batch[i]] = true;
        }
    }
    Ok(Found {
        paths: went
            .found
            .iter()
            .zip(&hits)
            .filter(|(_, hit)| **hit)
            .map(|((p, _), _)| p.path.clone())
            .collect(),
        looked: went.found.len(),
        failed: went.failed,
        stopped: went.stopped,
    })
}

/// Works out what a typed request asks for.
#[tauri::command]
pub async fn pictures_understand(
    app: AppHandle,
    state: State<'_, AppState>,
    request: String,
) -> CmdResult<Understood> {
    let _seeing = Seeing::new(&state);
    ai::ask_seeing(&app, |server| {
        let request = &request;
        async move { vision::understand(&server, request).await }
    })
    .await
}

// ---------------------------------------------------------------- memories ---

/// Photos to look at before deciding that a folder has none with people.
const CHECK_FOR_PEOPLE: usize = 120;

/// Where the faces are in a photo, from an earlier check if there was one.
fn portrait_of(app: &AppHandle, path: &Path) -> std::io::Result<Portrait> {
    let key = vision::fingerprint(path)?;
    if let Some(p) = with_seen(app, |s| s.portrait(&key).cloned()) {
        return Ok(p);
    }
    let portrait = worker::portrait(path.to_path_buf())?;
    with_seen(app, |s| s.add_portrait(key, portrait.clone()));
    Ok(portrait)
}

/// Whether Memories is offered. With `on`, changes it.
#[tauri::command]
pub fn moments_offered(state: State<'_, AppState>, on: Option<bool>) -> CmdResult<bool> {
    let mut s = state.settings.lock().unwrap();
    if let Some(on) = on {
        s.offer_memories = on;
        state.save_settings(&s).map_err(err)?;
    }
    Ok(s.offer_memories)
}

/// Whether the folder has photos of people. Looks at a part of a large folder, one
/// photo at a time, and stops as soon as it knows.
#[tauri::command]
pub async fn moments_people(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: String,
    subfolders: bool,
) -> CmdResult<bool> {
    let checks = &app.state::<PictureState>().checks;
    let mine = checks.fetch_add(1, Ordering::SeqCst) + 1;
    if !state.settings.lock().unwrap().offer_memories {
        return Ok(false);
    }
    let found = known_scan(&state, &state.allowed_folder(&folder)?).await?;
    let mut photos = listing(found, subfolders).await?.pictures;
    photos.retain(|p| moments::may_be_photo(&p.name));
    let step = photos.len().div_ceil(CHECK_FOR_PEOPLE).max(1);
    let app = app.clone();
    background(move || {
        let mut people = 0;
        // Spread over the folder, because one part of it can be all landscapes.
        for p in photos.iter().step_by(step) {
            if app.state::<PictureState>().checks.load(Ordering::SeqCst) != mine {
                return false;
            }
            people += usize::from(portrait_of(&app, &p.path).is_ok_and(|p| !p.faces.is_empty()));
            if people >= 2 {
                break;
            }
        }
        save_seen(&app);
        people >= 2
    })
    .await
}

#[derive(Serialize)]
pub struct Moments {
    moments: Vec<Moment>,
    /// How many photos were looked at.
    looked: usize,
    failed: usize,
    stopped: bool,
}

/// Suggests photos worth looking back at. Changes nothing.
#[tauri::command]
pub async fn moments_find(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Scope,
) -> CmdResult<Moments> {
    let mut photos = chosen(&state, &scope).await?;
    photos.retain(|p| moments::may_be_photo(&p.name));
    let handle = app.clone();
    let went = check_all(&app, "Looking for people and dates", photos, move |p| {
        let portrait = portrait_of(&handle, &p.path)?;
        let taken = plan::taken(p, worker::details(p.path.clone()).taken);
        Ok(Candidate::new(p.clone(), &taken, portrait))
    })
    .await?;
    save_seen(&app);
    let all: Vec<Candidate> = went.found.into_iter().map(|(_, c)| c).collect();
    Ok(Moments {
        moments: moments::find(&all, chrono::Local::now().date_naive()),
        looked: all.len(),
        failed: went.failed,
        stopped: went.stopped,
    })
}

/// The same facts for photos the user chose, oldest first.
#[tauri::command]
pub async fn moments_photos(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Scope,
) -> CmdResult<Vec<Photo>> {
    let photos = chosen(&state, &scope).await?;
    if photos.len() > MOST_CHOSEN {
        return Err(format!("Choose up to {MOST_CHOSEN} photos."));
    }
    background(move || {
        let mut all: Vec<Candidate> = Vec::new();
        for p in photos {
            let portrait = portrait_of(&app, &p.path)
                .map_err(|e| format!("TidyAI can't open {}: {e}", p.name))?;
            let taken = plan::taken(&p, worker::details(p.path.clone()).taken);
            all.push(Candidate::new(p, &taken, portrait));
        }
        save_seen(&app);
        all.sort_by_key(|c| c.taken);
        Ok(all.iter().map(Candidate::photo).collect())
    })
    .await?
}

/// Photos in one memory that the user puts together.
const MOST_CHOSEN: usize = 20;

// ------------------------------------------------------------------- plans ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PicturePreview {
    #[serde(flatten)]
    preview: PlanPreview,
    /// The picture behind each step.
    sources: Vec<(usize, PathBuf)>,
}

#[tauri::command]
pub async fn pictures_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Scope,
    action: Action,
    request: Option<String>,
) -> CmdResult<PicturePreview> {
    let _seeing = Seeing::new(&state);
    let root = state.allowed_folder(&scope.folder)?;
    let pictures = chosen(&state, &scope).await?;
    let PicturePlan { built, sources } =
        make_plan(&app, &root, pictures, !scope.only.is_empty(), action).await?;
    let mut t = vec![match &request {
        Some(r) => trace("Request", r.clone()),
        None => trace("Images", built.title.clone()),
    }];
    t.push(trace(
        "Planned",
        format!(
            "{}, checked against TidyAI's folder rules",
            count_of(built.moves, "change")
        ),
    ));
    let preview = store_plan(&state, root, built, request, t, Vec::new())?;
    Ok(PicturePreview { preview, sources })
}

/// Pictures whose names say nothing, or all of them if every name is clear.
fn unclear_names(pictures: Vec<PictureFile>) -> (Vec<PictureFile>, usize) {
    let (unclear, clear): (Vec<_>, Vec<_>) =
        pictures.into_iter().partition(|p| naming::unclear(&p.name));
    if unclear.is_empty() {
        (clear, 0)
    } else {
        (unclear, clear.len())
    }
}

/// Only pictures at the top of the folder, unless the user picked some. Subfolders
/// are often sorted by hand, such as one for each trip.
fn not_in_subfolders(
    pictures: Vec<PictureFile>,
    picked: bool,
) -> CmdResult<(Vec<PictureFile>, usize)> {
    if picked {
        return Ok((pictures, 0));
    }
    let (top, below): (Vec<_>, Vec<_>) = pictures.into_iter().partition(|p| p.folder.is_empty());
    if top.is_empty() {
        return Err("All pictures here are in subfolders already, so TidyAI leaves them there. To move some anyway, select them first.".into());
    }
    Ok((top, below.len()))
}

async fn make_plan(
    app: &AppHandle,
    root: &Path,
    pictures: Vec<PictureFile>,
    picked: bool,
    action: Action,
) -> CmdResult<PicturePlan> {
    let total = pictures.len();
    let many = |n: usize| count_of(n as u64, "picture");
    let mut draft = Draft::new(root);
    let mut notes: Vec<String> = Vec::new();
    // `failed` and `stopped` mean the same for every kind of reading.
    let went_note = |failed: usize, stopped: bool| {
        let mut out = Vec::new();
        if failed > 0 {
            out.push(format!("TidyAI couldn't read {}.", many(failed)));
        }
        if stopped {
            out.push("You stopped it early, so this covers only part of the pictures.".into());
        }
        out
    };
    let (title, nothing) = match action {
        Action::Edit { edit } => {
            pictures.iter().for_each(|p| draft.copy(p, edit));
            match edit {
                Edit::Compress => notes.push("Pictures that wouldn't get smaller are skipped.".into()),
                Edit::StripDetails => notes.push(
                    "Removes the place, date, camera and any other text stored inside the file. The picture itself still shows what it shows.".into(),
                ),
                _ => {}
            }
            let animated = pictures.iter().any(|p| edit::extension(&p.path) == "gif");
            if animated {
                notes.push("Copies of animated GIFs show only the first frame.".into());
            }
            (format!("{}: {}", edit.title(), many(total)), "")
        }
        Action::Pdf => {
            if total > 500 {
                return Err("One PDF can have up to 500 pictures. Select fewer.".into());
            }
            draft.pdf(&pictures);
            (format!("One PDF from {}", many(total)), "")
        }
        Action::RenameByContent { with_date } => {
            let (pictures, clear) = if picked {
                (pictures, 0)
            } else {
                unclear_names(pictures)
            };
            if clear > 0 {
                notes.push(format!(
                    "{} already have a clear name and stay as they are.",
                    many(clear)
                ));
            }
            let went = look_at(app, pictures).await?;
            notes.extend(went_note(went.failed, went.stopped));
            let n = went.found.len();
            let dated = background(move || {
                went.found
                    .into_iter()
                    .map(|(p, look)| {
                        let date = with_date
                            .then(|| plan::taken(&p, worker::details(p.path.clone()).taken))
                            .and_then(|t| match t {
                                Taken::Known(t) => t.get(..10).map(str::to_string),
                                Taken::File(_) => None,
                            });
                        (p, look, date)
                    })
                    .collect::<Vec<_>>()
            })
            .await?;
            for (p, look, date) in dated {
                if let Some(stem) = vision::file_stem(&look.title) {
                    match date {
                        Some(d) => draft.rename(&p, &format!("{d} {stem}")),
                        None => draft.rename(&p, &stem),
                    }
                }
            }
            (
                format!("Rename {} by what they show", many(n)),
                "TidyAI found no better names for these pictures.",
            )
        }
        Action::SortBySubject => {
            let (pictures, below) = not_in_subfolders(pictures, picked)?;
            if below > 0 {
                notes.push(format!(
                    "{} in subfolders {}.",
                    many(below),
                    if below == 1 {
                        "stays where it is"
                    } else {
                        "stay where they are"
                    }
                ));
            }
            let went = look_at(app, pictures).await?;
            notes.extend(went_note(went.failed, went.stopped));
            for (folder, pictures) in plan::by_subject(&went.found) {
                pictures.iter().for_each(|p| draft.send_to(p, folder, None));
            }
            (
                format!("Sort {} by subject", many(went.found.len())),
                "These pictures are already in the right folders.",
            )
        }
        Action::Describe => {
            let went = look_at(app, pictures).await?;
            notes.extend(went_note(went.failed, went.stopped));
            let n = went.found.len();
            if let Some((first, _)) = went.found.first() {
                let text = plan::descriptions(&went.found);
                draft.text("Picture descriptions.txt", first, text, many(n));
            }
            (
                format!("Descriptions of {}", many(n)),
                "TidyAI couldn't describe any of these pictures.",
            )
        }
        Action::ReadText => {
            let (text, first, n, failed, halted) = read_text(app, pictures).await?;
            notes.extend(went_note(failed, halted));
            if let Some(first) = first {
                draft.text("Text from pictures.txt", &first, text, many(n));
            }
            (
                format!("Text from {}", many(n)),
                "There is no text in these pictures.",
            )
        }
        Action::GroupByMonth => {
            let (pictures, below) = not_in_subfolders(pictures, picked)?;
            if below > 0 {
                notes.push(format!(
                    "{} in subfolders {}.",
                    many(below),
                    if below == 1 {
                        "stays where it is"
                    } else {
                        "stay where they are"
                    }
                ));
            }
            let went = dates(app, pictures).await?;
            let (n, guessed) = (went.found.len(), file_dates(&went));
            notes.extend(guessed);
            notes.extend(went_note(went.failed, went.stopped));
            let mut found = went.found;
            found.sort_by(|a, b| b.1.text().cmp(a.1.text()));
            for (p, t) in &found {
                draft.send_to(p, t.text().get(..7).unwrap_or("No date"), None);
            }
            (
                format!("Sort {} by month taken", many(n)),
                "These pictures are already in the right folders.",
            )
        }
        Action::RenameByDate => {
            let went = dates(app, pictures).await?;
            let (n, guessed) = (went.found.len(), file_dates(&went));
            notes.extend(guessed);
            notes.extend(went_note(went.failed, went.stopped));
            went.found
                .iter()
                .for_each(|(p, t)| draft.rename(p, t.text()));
            (
                format!("Rename {} by date taken", many(n)),
                "These pictures are already named by date.",
            )
        }
        Action::Similar => {
            let went = measures(app, "Comparing pictures", pictures).await?;
            notes.extend(went_note(went.failed, went.stopped));
            let sets = plan::similar(went.found);
            let mut n = 0;
            for set in &sets {
                let Some((best, rest)) = set.split_first() else {
                    continue;
                };
                n += rest.len();
                for p in rest {
                    draft.send_to(p, plan::SIMILAR, Some(format!("looks like {}", best.name)));
                }
            }
            notes.push("The largest picture of each set stays. The others go to one folder, where you can check them and delete them yourself.".into());
            (
                format!("Move {} that look alike aside", many(n)),
                "No two pictures here look alike.",
            )
        }
        Action::Blurry => {
            let went = measures(app, "Checking how sharp each picture is", pictures).await?;
            notes.extend(went_note(went.failed, went.stopped));
            let blurry: Vec<_> = went
                .found
                .iter()
                .filter(|(_, m)| m.sharpness < BLURRY)
                .collect();
            blurry
                .iter()
                .for_each(|(p, _)| draft.send_to(p, plan::BLURRY, None));
            notes.push("TidyAI measures how crisp the edges are. Soft or foggy pictures can look blurry to it, so check the list.".into());
            (
                format!(
                    "Move {} aside",
                    count_of(blurry.len() as u64, "blurry picture")
                ),
                "No blurry pictures found.",
            )
        }
    };
    if draft.is_empty() {
        notes.insert(0, nothing.into());
        // What applies to moved pictures means nothing without any.
        notes.truncate(match action {
            Action::Similar | Action::Blurry => 1,
            _ => notes.len(),
        });
        return Err(notes.join(" "));
    }
    let note = (!notes.is_empty()).then(|| notes.join(" "));
    Ok(draft.finish(title, total, note))
}

async fn measures(
    app: &AppHandle,
    title: &'static str,
    pictures: Vec<PictureFile>,
) -> CmdResult<Went<Measure>> {
    let went = check_all(app, title, pictures, |p| worker::measure(p.path.clone())).await?;
    if went.stopped {
        // Half the pictures would give wrong sets.
        return Err(STOPPED.into());
    }
    Ok(went)
}

async fn dates(app: &AppHandle, pictures: Vec<PictureFile>) -> CmdResult<Went<Taken>> {
    check_all(app, "Reading when pictures were taken", pictures, |p| {
        Ok(plan::taken(p, worker::details(p.path.clone()).taken))
    })
    .await
}

fn file_dates(went: &Went<Taken>) -> Option<String> {
    let n = went
        .found
        .iter()
        .filter(|(_, t)| matches!(t, Taken::File(_)))
        .count();
    (n > 0).then(|| {
        format!(
            "{} {} no date from a camera, so TidyAI uses the date of the file.",
            count_of(n as u64, "picture"),
            if n == 1 { "has" } else { "have" }
        )
    })
}

/// The text of each picture that has some, under its file name.
async fn read_text(
    app: &AppHandle,
    pictures: Vec<PictureFile>,
) -> CmdResult<(String, Option<PictureFile>, usize, usize, bool)> {
    start_work(app);
    let (total, mut started) = (pictures.len(), None);
    let (mut out, mut first, mut n, mut failed) = (String::new(), None, 0, 0);
    for (i, p) in pictures.into_iter().enumerate() {
        if stopped(app) {
            if n == 0 {
                return Err(STOPPED.into());
            }
            return Ok((out, first, n, failed, true));
        }
        show_work(
            app,
            format!("Reading picture {} of {total}", i + 1),
            format!("{} \u{b7} {}", time_left(started, i, total - i), p.name),
            Some(i * 100 / total),
        );
        let path = p.path.clone();
        let picture = background(move || worker::thumb(path, vision::READ_PIXELS)).await?;
        let Ok(picture) = picture else {
            failed += 1;
            continue;
        };
        let read = ai::ask_seeing(app, |server| {
            let picture = &picture;
            async move { vision::read(&server, picture).await }
        })
        .await;
        started.get_or_insert_with(Instant::now);
        match read {
            Ok(Some(text)) => {
                n += 1;
                let place = Path::new(&p.folder).join(&p.name);
                let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
                out.push_str(&format!("=== {} ===\r\n{text}\r\n\r\n", place.display()));
                first.get_or_insert(p);
            }
            Ok(None) => {}
            Err(e) if i == 0 => return Err(e),
            Err(_) => failed += 1,
        }
    }
    Ok((out, first, n, failed, false))
}
