//! App state and the commands the UI calls.

use crate::{
    advice,
    ai::{self, Ai},
    content,
    files::{self, FilesState},
    history::{self, RunChanges, RunMeta, RunResult, RunStatus, Store, UndoResult, trace},
    llm,
    memory::Memory,
    naming::{self, Facts, Style},
    policy::{self, Policy},
    recent::Opened,
    report::{
        duplicates::{self, READ_BUDGET},
        is_online_only,
    },
    saved::{Changing, FolderScan, Saved, Scanned},
    scan::{FileInfo, Scan},
    settings::Settings,
    skills::{self, Built, FolderSnapshot, Skill, Suggestion},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone)]
pub struct Paths {
    pub settings: PathBuf,
    pub memory: PathBuf,
    pub journal: PathBuf,
    /// What was found in large folders.
    pub scans: PathBuf,
    pub models: PathBuf,
    pub logs: PathBuf,
    pub home: PathBuf,
    pub cache: Option<PathBuf>,
    /// Where other apps keep their data.
    pub other_apps: Vec<PathBuf>,
    /// Files that ship with the app, including the AI engine.
    pub resources: Option<PathBuf>,
    /// Desktop, Documents and the like, which other programs rely on.
    pub standard_folders: Vec<PathBuf>,
}

struct Pending {
    built: Built,
    folder: PathBuf,
    request: Option<String>,
    trace: Vec<history::TraceEntry>,
    /// What the model found in each document, to change the style of the names.
    named: Named,
}

pub struct AppState {
    pub paths: Paths,
    pub settings: Mutex<Settings>,
    pub ai: Ai,
    memory: Mutex<Memory>,
    plans: Mutex<BTreeMap<String, Pending>>,
    store: Store,
    /// Held while files are being changed, so an undo never overlaps a run.
    pub(crate) changing: Arc<Mutex<()>>,
    /// The folder TidyAI was opened with, until the window asks for it.
    opened: Mutex<Option<PathBuf>>,
    /// Set to stop the run in progress after its current step.
    pub(crate) stop_run: Arc<AtomicBool>,
    /// Counts the folders opened, so an older scan for the window can stop.
    opened_count: Arc<AtomicU64>,
    pub(crate) saved: Arc<Saved>,
    pub(crate) advice: Advice,
    /// Questions about pictures in progress. They need the model for pictures, and
    /// recommendations would swap it out.
    pub(crate) seeing: AtomicU64,
}

/// A way to interrupt the model's recommendations.
#[derive(Default)]
pub(crate) struct Advice {
    interrupted: tokio::sync::Notify,
    interruptions: AtomicU64,
}

impl Advice {
    /// Something the user asked for comes before recommendations, and the model
    /// answers one question at a time.
    pub(crate) fn interrupt(&self) -> u64 {
        let count = self.interruptions.fetch_add(1, Ordering::SeqCst) + 1;
        self.interrupted.notify_waiters();
        count
    }
}

pub type CmdResult<T> = Result<T, String>;

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl AppState {
    pub fn new(paths: Paths) -> Self {
        let settings = Settings::load(&paths.settings);
        let store = Store::new(paths.journal.clone());
        let _ = store.recover();
        let _ = store.prune(settings.history_days);
        let saved = Arc::new(Saved::new(paths.scans.clone(), &settings.folders));
        Self {
            saved,
            ai: Ai::new(settings.model_path.as_ref().is_some_and(|p| p.is_file())),
            settings: Mutex::new(settings),
            memory: Mutex::new(Memory::load(&paths.memory)),
            plans: Mutex::default(),
            store,
            changing: Arc::default(),
            opened: Mutex::default(),
            stop_run: Arc::default(),
            opened_count: Arc::default(),
            advice: Advice::default(),
            seeing: AtomicU64::new(0),
            paths,
        }
    }

    pub fn save_settings(&self, s: &Settings) -> CmdResult<()> {
        s.save(&self.paths.settings).map_err(err)
    }

    pub(crate) fn policy(&self) -> Policy {
        let mut folders = self.settings.lock().unwrap().folders.clone();
        folders.retain(|f| !policy::is_system_folder(f, &self.paths.home));
        Policy::new(folders).keeping(self.paths.standard_folders.clone())
    }

    pub(crate) fn has_folder(&self, path: &Path) -> bool {
        let settings = self.settings.lock().unwrap();
        settings.folders.iter().any(|f| f == path)
    }

    /// Only folders the user added in TidyAI may be read or changed.
    pub(crate) fn allowed_folder(&self, path: &str) -> CmdResult<PathBuf> {
        let p = PathBuf::from(path);
        self.refuse_system_folder(&p)?;
        if self.settings.lock().unwrap().folders.contains(&p) {
            Ok(p)
        } else {
            Err(format!(
                "{path} isn't one of TidyAI's folders. Add it first."
            ))
        }
    }

    fn refuse_system_folder(&self, p: &Path) -> CmdResult<()> {
        if policy::is_system_folder(p, &self.paths.home) {
            return Err(format!(
                "{} belongs to the system or to installed apps, so TidyAI won't change it. Choose a folder with your own files.",
                p.display()
            ));
        }
        Ok(())
    }

    /// Hold this while files in `folder` change, so no saved scan is out of date.
    pub(crate) fn changing_in(&self, folder: &Path) -> Changing<'_> {
        let folders = self.settings.lock().unwrap().folders.clone();
        self.saved.changing(folder, folders)
    }

    /// Notes a finished task, so the app can offer it again. Never an error: the
    /// task itself worked.
    fn remember(&self, p: &Pending) {
        // The Home screen can't repeat what was done on the Images and Videos screens.
        if matches!(p.built.skill, Skill::Pictures | Skill::Videos) {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut m = self.memory.lock().unwrap();
        m.note(&p.folder, p.built.skill, p.request.as_deref(), now);
        let _ = m.save(&self.paths.memory);
    }
}

pub fn on_exit(app: &AppHandle) {
    app.state::<AppState>().ai.stop();
    crate::pictures::worker::stop();
}

// ------------------------------------------------------------------ folders ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchInfo {
    /// True until the user has added a first folder.
    first_run: bool,
    folders: Vec<FolderView>,
    /// The folder that was open last time.
    last_folder: Option<PathBuf>,
}

#[tauri::command]
pub fn launch_info(app: AppHandle, state: State<'_, AppState>) -> LaunchInfo {
    let view = settings_view(&app, &state);
    LaunchInfo {
        first_run: view.folders.is_empty(),
        folders: view.folders,
        last_folder: state.settings.lock().unwrap().last_folder.clone(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedFolder {
    id: String,
    name: String,
    path: PathBuf,
    note: String,
    suggested: bool,
}

/// Downloads, Desktop and Documents, checked by path only so no OS prompt fires.
#[tauri::command]
pub fn suggested_folders(app: AppHandle) -> Vec<SuggestedFolder> {
    let p = app.path();
    // On Linux these come from XDG user-dirs, which not every desktop sets up.
    let home = p.home_dir().ok();
    let or_home =
        |dir: Option<PathBuf>, name: &str| dir.or_else(|| home.as_ref().map(|h| h.join(name)));
    [
        (
            or_home(p.download_dir().ok(), "Downloads"),
            "Usually the messiest folder.",
            true,
        ),
        (
            or_home(p.desktop_dir().ok(), "Desktop"),
            "Screenshots and quick saves.",
            false,
        ),
        (
            or_home(p.document_dir().ok(), "Documents"),
            "Work and personal files.",
            false,
        ),
    ]
    .into_iter()
    .filter_map(|(dir, note, suggested)| {
        let dir = dir.filter(|d| d.is_dir())?;
        Some(SuggestedFolder {
            id: dir.to_string_lossy().to_string(),
            name: skills::folder_name(&dir),
            path: dir,
            note: note.into(),
            suggested,
        })
    })
    .collect()
}

/// The folder named on the command line, as File Explorer's "Open in TidyAI" does.
fn folder_in_args(args: &[String], cwd: &Path) -> Option<PathBuf> {
    let folder = cwd.join(args.get(1)?);
    folder.is_dir().then_some(folder)
}

/// Remember that folder and tell the window. The window adds it the same way as a
/// folder chosen by hand, so the same rules apply.
pub fn open_from_args(app: &tauri::AppHandle, args: &[String], cwd: &Path) {
    // A second launch can arrive before setup has finished.
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if let Some(folder) = folder_in_args(args, cwd) {
        *state.opened.lock().unwrap() = Some(folder);
        let _ = app.emit("folder-opened", ());
    }
}

#[tauri::command]
pub fn take_opened_folder(state: State<'_, AppState>) -> Option<PathBuf> {
    state.opened.lock().unwrap().take()
}

#[tauri::command]
pub fn add_folder(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.is_absolute() || !p.is_dir() {
        return Err(format!("{path} isn't a folder."));
    }
    state.refuse_system_folder(&p)?;
    let mut s = state.settings.lock().unwrap();
    if !s.folders.contains(&p) {
        s.folders.push(p);
        state.save_settings(&s)?;
    }
    Ok(())
}

/// Looks through a folder on another thread. `keep_going` gets the number of files
/// so far. The result is kept for [`known_scan`] if the folder is large.
pub(crate) async fn scan(
    state: &AppState,
    dir: &Path,
    keep_going: impl FnMut(u64) -> bool + Send + 'static,
) -> CmdResult<FolderScan> {
    let (d, saved) = (dir.to_path_buf(), state.saved.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let (ticket, at, started) = (saved.ticket(), SystemTime::now(), Instant::now());
        let scan = Arc::new(skills::scan(&d, keep_going)?);
        let found = FolderScan { scan, at };
        saved.keep(&found, started.elapsed(), ticket);
        Ok(found)
    })
    .await
    .map_err(err)?
    .map_err(|e: std::io::Error| match e.kind() {
        std::io::ErrorKind::Interrupted => "Stopped. Nothing was changed.".into(),
        _ => format!("TidyAI can't read {}: {e}", dir.display()),
    })
}

/// The scan kept from last time.
async fn saved_scan(state: &AppState, dir: &Path) -> CmdResult<Option<FolderScan>> {
    let (dir, saved) = (dir.to_path_buf(), state.saved.clone());
    tauri::async_runtime::spawn_blocking(move || saved.get(&dir))
        .await
        .map_err(err)
}

/// What is in a folder, from last time if that was kept. Only to show it: a plan
/// needs a new [`scan`].
pub(crate) async fn known_scan(state: &AppState, dir: &Path) -> CmdResult<FolderScan> {
    match saved_scan(state, dir).await? {
        Some(found) => Ok(found),
        None => scan(state, dir, |_| true).await,
    }
}

/// What the user can do with this folder, best first, without asking the model.
fn suggest(state: &AppState, scan: &Scan) -> Vec<Suggestion> {
    let habits = state.memory.lock().unwrap().habits(&scan.dir);
    let mut list = skills::suggestions(scan);
    advice::rank(scan, &mut list, &habits);
    list
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedFolder {
    #[serde(flatten)]
    snapshot: FolderSnapshot,
    #[serde(flatten)]
    scanned: Scanned,
    suggestions: Vec<Suggestion>,
}

/// What is in a folder and all its subfolders, and what can be done with it.
#[tauri::command]
pub async fn scan_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    kept: State<'_, FilesState>,
    path: String,
) -> CmdResult<OpenedFolder> {
    let dir = state.allowed_folder(&path)?;
    {
        let mut s = state.settings.lock().unwrap();
        if s.last_folder.as_ref() != Some(&dir) {
            s.last_folder = Some(dir.clone());
            let _ = state.save_settings(&s);
        }
    }
    state.advice.interrupt();
    let count = state.opened_count.clone();
    let mine = count.fetch_add(1, Ordering::Relaxed) + 1;
    let mut last = Instant::now();
    let found = match saved_scan(&state, &dir).await? {
        Some(found) => found,
        None => {
            scan(&state, &dir, move |files| {
                if last.elapsed() >= Duration::from_millis(200) {
                    last = Instant::now();
                    let _ = app.emit("scan-progress", files);
                }
                count.load(Ordering::Relaxed) == mine
            })
            .await?
        }
    };
    let scanned = found.scanned();
    let scan = found.scan;
    kept.set(scan.clone());
    Ok(OpenedFolder {
        scanned,
        snapshot: skills::snapshot(&scan),
        suggestions: suggest(&state, &scan),
    })
}

/// Forgets what was found in a folder, so opening it next looks through it again.
#[tauri::command]
pub async fn rescan_folder(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let (dir, saved) = (state.allowed_folder(&path)?, state.saved.clone());
    tauri::async_runtime::spawn_blocking(move || saved.rescan(&dir))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn suggestions(state: State<'_, AppState>, path: String) -> CmdResult<Vec<Suggestion>> {
    let dir = state.allowed_folder(&path)?;
    let scan = known_scan(&state, &dir).await?.scan;
    Ok(suggest(&state, &scan))
}

/// Asks the AI model which suggestions this folder needs most, and why.
#[tauri::command]
pub async fn recommend(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> CmdResult<advice::Recommendations> {
    let dir = state.allowed_folder(&path)?;
    let scan = known_scan(&state, &dir).await?.scan;
    let list = suggest(&state, &scan);
    let choices = advice::choices(&scan, &list);
    // With one choice there is nothing to decide.
    if choices.len() < 2 || state.seeing.load(Ordering::SeqCst) > 0 {
        return Ok(advice::Recommendations {
            overview: None,
            suggestions: list,
        });
    }
    let habits = state.memory.lock().unwrap().habits(&dir);
    let facts = advice::facts(&scan, &list, &choices, &habits);
    // Another model may say something better.
    let model = state.settings.lock().unwrap().model_path.clone();
    let told = format!("{model:?}\n{facts}");
    let said = match state.saved.advice(&dir, &told) {
        Some(said) => said,
        None => {
            let advice = &state.advice;
            // A newer question replaces an older one.
            let mine = advice.interrupt();
            let said = ai::ask(&app, |server| {
                let (facts, choices) = (&facts, &choices);
                async move {
                    // Only the answer is cut short. Loading the model goes on,
                    // because whatever interrupts it needs the model too.
                    let answer = std::pin::pin!(llm::advise(&server, facts, choices));
                    let stop = std::pin::pin!(advice.interrupted.notified());
                    if advice.interruptions.load(Ordering::SeqCst) != mine {
                        return Err("Interrupted.".into());
                    }
                    match futures_util::future::select(answer, stop).await {
                        futures_util::future::Either::Left((said, _)) => said,
                        futures_util::future::Either::Right(_) => Err("Interrupted.".into()),
                    }
                }
            })
            .await?;
            state.saved.keep_advice(&dir, &told, &said);
            said
        }
    };
    Ok(advice::apply(&scan, list, &said, &choices))
}

/// What the user typed for this folder before, newest first.
#[tauri::command]
pub fn recent_requests(state: State<'_, AppState>, path: String) -> Vec<String> {
    let memory = state.memory.lock().unwrap();
    memory.recent_requests(Path::new(&path))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    on: bool,
    tasks: Vec<RememberedTask>,
    requests: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RememberedTask {
    label: &'static str,
    folder_name: String,
    count: u32,
}

#[tauri::command]
pub fn get_memory(state: State<'_, AppState>) -> MemoryView {
    let m = state.memory.lock().unwrap();
    let mut tasks: Vec<_> = m.tasks.iter().collect();
    tasks.sort_by_key(|t| std::cmp::Reverse(t.count));
    MemoryView {
        on: !m.off,
        tasks: tasks
            .into_iter()
            .map(|t| RememberedTask {
                label: t.skill.label(),
                folder_name: skills::folder_name(&t.folder),
                count: t.count,
            })
            .collect(),
        requests: m.requests.len(),
    }
}

#[tauri::command]
pub fn set_memory_on(state: State<'_, AppState>, on: bool) -> CmdResult<MemoryView> {
    {
        let mut m = state.memory.lock().unwrap();
        m.off = !on;
        m.save(&state.paths.memory).map_err(err)?;
    }
    Ok(get_memory(state))
}

#[tauri::command]
pub fn clear_memory(state: State<'_, AppState>) -> CmdResult<MemoryView> {
    {
        let mut m = state.memory.lock().unwrap();
        m.clear();
        m.save(&state.paths.memory).map_err(err)?;
    }
    Ok(get_memory(state))
}

// ------------------------------------------------------------------ plans ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanPreview {
    id: String,
    /// The AI model picked the task or read the files.
    from_ai: bool,
    /// What to start with when a new name is taken: the last choice.
    skip_clashes: bool,
    #[serde(flatten)]
    built: Built,
}

pub(crate) fn store_plan(
    state: &AppState,
    folder: PathBuf,
    built: Built,
    request: Option<String>,
    trace: Vec<history::TraceEntry>,
    named: Named,
) -> CmdResult<PlanPreview> {
    state.policy().check_plan(&built.plan).map_err(err)?;
    let id = format!("plan-{}", history::now_nanos());
    let preview = PlanPreview {
        id: id.clone(),
        from_ai: request.is_some() || built.skill == Skill::RenameByContent,
        skip_clashes: state.settings.lock().unwrap().skip_clashes,
        built: built.clone(),
    };
    let mut plans = state.plans.lock().unwrap();
    // Ids sort by time. Large plans take memory, so only the latest few are kept.
    while plans.len() >= 5 {
        plans.pop_first();
    }
    plans.insert(
        id,
        Pending {
            built,
            folder,
            request,
            trace,
            named,
        },
    );
    Ok(preview)
}

fn planned_trace(built: &Built) -> history::TraceEntry {
    if built.skill.read_only() {
        trace(
            "Listed",
            built
                .groups
                .first()
                .map(|g| g.folder.clone())
                .unwrap_or_default(),
        )
    } else {
        trace(
            "Planned",
            format!(
                "{}{}, checked against TidyAI's folder rules",
                skills::count_of(built.moves, "change"),
                if built.new_folders > 0 {
                    format!(
                        " into {}",
                        skills::count_of(built.new_folders, "new folder")
                    )
                } else {
                    String::new()
                }
            ),
        )
    }
}

#[tauri::command]
pub async fn preview_suggestion(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    skill: Skill,
) -> CmdResult<PlanPreview> {
    let dir = state.allowed_folder(&path)?;
    let t = vec![trace("Suggestion", skill.label())];
    build_plan(&app, dir, skill, None, t).await
}

#[tauri::command]
pub async fn preview_request(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    request: String,
) -> CmdResult<PlanPreview> {
    let dir = state.allowed_folder(&path)?;
    state.advice.interrupt();
    let context = advice::describe(&known_scan(&state, &dir).await?.scan);
    let mut t = vec![trace("Request", request.clone())];
    let started = Instant::now();
    let (route, raw) = ai::ask(&app, |server| {
        let (request, context) = (&request, &context);
        async move { llm::route(&server, request, context).await }
    })
    .await?;
    let skill = match route.skill {
        Some(s) => s,
        None => {
            let reply = if route.reply.trim().is_empty() {
                "TidyAI can't do that yet. Try one of the suggestions.".to_string()
            } else {
                route.reply
            };
            return Err(reply);
        }
    };
    t.push(trace(
        "Model",
        format!(
            "picked {} in {:.1} s · {}",
            skill.label(),
            started.elapsed().as_secs_f32(),
            raw.trim()
        ),
    ));
    build_plan(&app, dir, skill, Some(request), t).await
}

/// Turns a skill into a plan, checks it and keeps it for the preview.
async fn build_plan(
    app: &AppHandle,
    dir: PathBuf,
    skill: Skill,
    request: Option<String>,
    mut t: Vec<history::TraceEntry>,
) -> CmdResult<PlanPreview> {
    app.state::<AppState>().advice.interrupt();
    let (built, named) = if skill == Skill::RenameByContent {
        let (built, named, read) = name_documents(app, &dir).await?;
        t.push(read);
        (built, named)
    } else if skill == Skill::FindDuplicates {
        (find_duplicates(app, &dir).await?, Vec::new())
    } else {
        let scan = scan(&app.state::<AppState>(), &dir, |_| true).await?.scan;
        let order = file_order(app, &dir).await?;
        let built = tauri::async_runtime::spawn_blocking(move || {
            let mut built = skills::build(&scan, skill);
            if let Some((order, opened)) = order {
                files::order_items(&mut built, &scan, order, &opened);
            }
            built
        })
        .await
        .map_err(err)?;
        (built, Vec::new())
    };
    t.push(planned_trace(&built));
    store_plan(&app.state::<AppState>(), dir, built, request, t, named)
}

/// The order the user chose for files, if any, and when they were opened.
async fn file_order(app: &AppHandle, dir: &Path) -> CmdResult<Option<(files::Order, Opened)>> {
    let order = app.state::<AppState>().settings.lock().unwrap().file_order;
    Ok(match order {
        Some(o) => Some((o, files::opened_for(app, dir, o).await?)),
        None => None,
    })
}

/// Reading a document takes seconds, so one plan covers at most this many.
const MAX_DOCUMENTS: usize = 25;

/// Shown while a plan takes long to build.
#[derive(Clone, Serialize)]
struct WorkProgress {
    title: String,
    detail: String,
    percent: Option<usize>,
}

pub(crate) fn show_work(app: &AppHandle, title: String, detail: String, percent: Option<usize>) {
    let progress = WorkProgress {
        title,
        detail,
        percent,
    };
    let _ = app.emit("work-progress", progress);
}

/// Compares files in the folder and its subfolders.
async fn find_duplicates(app: &AppHandle, dir: &Path) -> CmdResult<Built> {
    let state = app.state::<AppState>();
    let stop = state.stop_run.clone();
    stop.store(false, Ordering::Relaxed);
    let (dir, app) = (dir.to_path_buf(), app.clone());
    tauri::async_runtime::spawn_blocking(move || {
        show_work(
            &app,
            "Looking for duplicates".into(),
            "Listing files".into(),
            None,
        );
        let scan = skills::scan(&dir, |_| !stop.load(Ordering::Relaxed))?;
        let files = skills::duplicate_candidates(&scan);
        let checked = files.len() as u64;
        let mut last = Instant::now();
        let (sets, left_out) = duplicates::find_sets(files, READ_BUDGET, &stop, |bytes| {
            if last.elapsed() >= Duration::from_millis(200) {
                last = Instant::now();
                let detail = format!("Compared {}", skills::human_bytes(bytes));
                show_work(&app, "Looking for duplicates".into(), detail, None);
            }
        })?;
        let mut built = skills::build_duplicates(&dir, sets, checked);
        if left_out > 0
            && let Some(note) = &mut built.note
        {
            note.push_str(&format!(
                " {} files were not compared because there was too much to read at once.",
                skills::thousands(left_out)
            ));
        }
        Ok(built)
    })
    .await
    .map_err(err)?
    .map_err(|e: std::io::Error| match e.kind() {
        std::io::ErrorKind::Interrupted => "Stopped. Nothing was changed.".into(),
        _ => e.to_string(),
    })
    .and_then(|b| {
        if b.moves == 0 {
            Err(format!(
                "No duplicates in {} and its subfolders.",
                b.folder_name
            ))
        } else {
            Ok(b)
        }
    })
}

type Named = Vec<(FileInfo, Facts)>;

/// Reads each document, asks the model what it is and checks the answer against
/// the text. Stopping keeps what was read so far.
async fn name_documents(
    app: &AppHandle,
    dir: &Path,
) -> CmdResult<(Built, Named, history::TraceEntry)> {
    let state = app.state::<AppState>();
    state.stop_run.store(false, Ordering::Relaxed);
    let scan = scan(&state, dir, |_| true).await?.scan;
    let mut docs = skills::documents(&scan);
    // Reading these would download them.
    docs.retain(|d| d.path.symlink_metadata().is_ok_and(|m| !is_online_only(&m)));
    if docs.is_empty() {
        return Err(format!(
            "There are no documents to read in {} or its subfolders. TidyAI reads PDFs{}.",
            skills::folder_name(dir),
            if cfg!(windows) { " and scans" } else { "" }
        ));
    }
    if let Some((order, opened)) = file_order(app, dir).await? {
        files::sort(&mut docs, order, &opened);
    }
    let waiting = docs.len().saturating_sub(MAX_DOCUMENTS);
    docs.truncate(MAX_DOCUMENTS);
    let total = docs.len();
    let mut named = Vec::new();
    let mut unknown = 0;
    let mut stopped = false;
    for (done, doc) in docs.into_iter().enumerate() {
        if state.stop_run.load(Ordering::Relaxed) {
            stopped = true;
            break;
        }
        show_work(
            app,
            format!("Reading document {} of {total}", done + 1),
            doc.name.clone(),
            Some(done * 100 / total),
        );
        let path = doc.path.clone();
        let text = tauri::async_runtime::spawn_blocking(move || content::read(&path))
            .await
            .map_err(err)?;
        let facts = match &text {
            Some(text) => {
                let form = ai::ask(
                    app,
                    |server| async move { llm::fill_form(&server, text).await },
                )
                .await?;
                naming::verify(&form, text)
            }
            None => None,
        };
        match facts {
            Some(f) => named.push((doc, f)),
            None => unknown += 1,
        }
    }
    let read = named.len() + unknown;
    let style = state.settings.lock().unwrap().naming;
    let style = style.unwrap_or_else(|| Style::like(scan.files.iter().map(|f| f.name.as_str())));
    let mut built = skills::build_names(&scan, &named, style);
    let mut notes = Vec::new();
    if unknown > 0 {
        notes.push(format!(
            "TidyAI couldn't name {unknown} of the {read} documents it read. They stay as they are."
        ));
    }
    if stopped {
        notes.push("You stopped it early.".into());
    } else if waiting > 0 {
        notes.push(format!(
            "{} more documents are waiting. Run this again after applying.",
            skills::thousands(waiting as u64)
        ));
    }
    if built.moves == 0 {
        return Err(if stopped {
            "Stopped. Nothing was changed.".into()
        } else {
            format!(
                "Read {read} documents and found no better names. {}",
                notes.join(" ")
            )
        });
    }
    built.note = (!notes.is_empty()).then(|| notes.join(" "));
    built.naming = Some(style);
    let t = trace(
        "Read",
        format!(
            "{read} documents on this computer, found names for {}",
            named.len()
        ),
    );
    Ok((built, named, t))
}

/// Builds the same names in another style, and remembers it for next time.
#[tauri::command]
pub async fn restyle_names(
    state: State<'_, AppState>,
    plan_id: String,
    style: Style,
) -> CmdResult<PlanPreview> {
    let old = state
        .plans
        .lock()
        .unwrap()
        .remove(&plan_id)
        .ok_or("That preview has expired. Open it again.")?;
    {
        let mut s = state.settings.lock().unwrap();
        s.naming = Some(style);
        let _ = state.save_settings(&s);
    }
    let scan = scan(&state, &old.folder, |_| true).await?.scan;
    let mut built = skills::build_names(&scan, &old.named, style);
    built.note = old.built.note;
    built.naming = Some(style);
    store_plan(&state, old.folder, built, old.request, old.trace, old.named)
}

fn meta_for(p: &Pending) -> RunMeta {
    RunMeta {
        id: String::new(),
        title: run_title(&p.built),
        kind: p.built.skill,
        folder: p.folder.clone(),
        folder_name: p.built.folder_name.clone(),
        started_at: history::now(),
        finished_at: None,
        undone_at: None,
        request: p.request.clone(),
        status: RunStatus::Running,
        moved: 0,
        skipped: 0,
        new_folders: 0,
        trace: p.trace.clone(),
    }
}

fn run_title(b: &Built) -> String {
    match b.skill {
        Skill::SortByType => format!("Sorted loose files in {} by type", b.folder_name),
        Skill::SortAllByType => format!("Sorted everything in {} by type", b.folder_name),
        Skill::GroupByMonth => format!("Grouped loose files in {} by month", b.folder_name),
        Skill::GroupAllByMonth => format!("Grouped everything in {} by month", b.folder_name),
        Skill::PhotosByMonth => format!("Sorted photos in {} by month", b.folder_name),
        Skill::InstallersAside => format!("Set installers in {} aside", b.folder_name),
        Skill::RenameScreenshots => {
            format!("Renamed {} screenshots by date", skills::thousands(b.moves))
        }
        Skill::RenameByContent => {
            format!(
                "Renamed {} documents by content",
                skills::thousands(b.moves)
            )
        }
        Skill::FindDuplicates => format!(
            "Moved {} duplicates in {} aside",
            skills::thousands(b.moves),
            b.folder_name
        ),
        Skill::LargestFiles => format!("Found the largest files in {}", b.folder_name),
        Skill::OldestFiles => format!("Found the oldest files in {}", b.folder_name),
        Skill::Pictures | Skill::Videos => b.title.clone(),
    }
}

/// Read-only results go to History too, so a typed question leaves a record.
#[tauri::command]
pub fn record_view(state: State<'_, AppState>, plan_id: String) -> CmdResult<()> {
    let pending = state
        .plans
        .lock()
        .unwrap()
        .remove(&plan_id)
        .ok_or("That result has expired.")?;
    state
        .store
        .record_read_only(meta_for(&pending))
        .map_err(err)?;
    state.remember(&pending);
    Ok(())
}

#[tauri::command]
pub async fn apply_plan(
    app: AppHandle,
    state: State<'_, AppState>,
    plan_id: String,
    excluded: HashSet<usize>,
    skip_clashes: Option<bool>,
) -> CmdResult<RunResult> {
    if let Some(skip) = skip_clashes {
        let mut s = state.settings.lock().unwrap();
        s.skip_clashes = skip;
        let _ = state.save_settings(&s);
    }
    let pending = state
        .plans
        .lock()
        .unwrap()
        .remove(&plan_id)
        .ok_or("That preview has expired. Open it again.")?;
    let steps = skills::without(&pending.built.plan.steps, &excluded);
    let mut meta = meta_for(&pending);
    let approved = match excluded.len() {
        0 => "You clicked Apply".to_string(),
        n => format!(
            "You clicked Apply and left out {}",
            skills::thousands(n as u64)
        ),
    };
    meta.trace.push(trace("Approved", approved));
    let policy = state.policy();
    // Check again: settings may have changed since the preview.
    policy.check_plan(&pending.built.plan).map_err(err)?;
    let _changing = state.changing_in(&pending.folder);
    let journal = state.paths.journal.clone();
    let changing = state.changing.clone();
    let stop = state.stop_run.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = changing.lock().unwrap();
        stop.store(false, Ordering::Relaxed);
        let total = steps.len();
        let mut last = Instant::now();
        Store::new(journal).apply(&policy, meta, &steps, |done| {
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                let _ = app.emit("run-progress", RunProgress { done, total });
            }
            !stop.load(Ordering::Relaxed)
        })
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    if result.moved > 0 {
        state.remember(&pending);
    }
    Ok(result)
}

#[derive(Clone, Serialize)]
struct RunProgress {
    done: usize,
    total: usize,
}

#[tauri::command]
pub fn stop_run(state: State<'_, AppState>) {
    state.stop_run.store(true, Ordering::Relaxed);
}

/// An id becomes the name of a folder.
fn check_run_id(id: &str) -> CmdResult<()> {
    if id.contains(['/', '\\']) || id.contains("..") {
        return Err("Unknown run.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn undo_run(state: State<'_, AppState>, run_id: String) -> CmdResult<UndoResult> {
    check_run_id(&run_id)?;
    let _changing = state.changing_in(&state.store.folder(&run_id).map_err(err)?);
    let journal = state.paths.journal.clone();
    let changing = state.changing.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = changing.lock().unwrap();
        Store::new(journal).undo(&run_id)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn history(state: State<'_, AppState>) -> CmdResult<Vec<RunMeta>> {
    let journal = state.paths.journal.clone();
    tauri::async_runtime::spawn_blocking(move || Store::new(journal).list())
        .await
        .map_err(err)?
        .map_err(err)
}

/// More than this is too long to look through.
const MAX_CHANGES: usize = 2000;

/// Each file a run changed, with where it was and where it is now.
#[tauri::command]
pub async fn run_changes(state: State<'_, AppState>, run_id: String) -> CmdResult<RunChanges> {
    check_run_id(&run_id)?;
    let journal = state.paths.journal.clone();
    tauri::async_runtime::spawn_blocking(move || Store::new(journal).changes(&run_id, MAX_CHANGES))
        .await
        .map_err(err)?
        .map_err(err)
}

// ------------------------------------------------------------------ settings ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderView {
    name: String,
    path: PathBuf,
    blocked: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    folders: Vec<FolderView>,
    history_days: u32,
    history_bytes: u64,
    version: String,
}

fn settings_view(app: &AppHandle, state: &AppState) -> SettingsView {
    let s = state.settings.lock().unwrap().clone();
    SettingsView {
        folders: s
            .folders
            .iter()
            .map(|f| FolderView {
                name: skills::folder_name(f),
                path: f.clone(),
                blocked: std::fs::read_dir(f).is_err(),
            })
            .collect(),
        history_days: s.history_days,
        history_bytes: state.store.size_bytes(),
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
pub fn settings(app: AppHandle, state: State<'_, AppState>) -> SettingsView {
    settings_view(&app, &state)
}

#[tauri::command]
pub fn remove_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> CmdResult<SettingsView> {
    {
        let mut s = state.settings.lock().unwrap();
        s.folders.retain(|f| f != Path::new(&path));
        state.save_settings(&s)?;
    }
    {
        let mut m = state.memory.lock().unwrap();
        m.forget_folder(Path::new(&path));
        let _ = m.save(&state.paths.memory);
    }
    state.saved.forget(Path::new(&path));
    Ok(settings_view(&app, &state))
}

#[tauri::command]
pub fn set_history_days(
    app: AppHandle,
    state: State<'_, AppState>,
    days: u32,
) -> CmdResult<SettingsView> {
    {
        let mut s = state.settings.lock().unwrap();
        s.history_days = days;
        state.save_settings(&s)?;
    }
    state.store.prune(days).map_err(err)?;
    Ok(settings_view(&app, &state))
}

/// Opens the licenses of the software TidyAI is built from. Installed copies
/// carry the file; a development build doesn't.
#[tauri::command]
pub fn open_notices(state: State<'_, AppState>) -> CmdResult<()> {
    let file = state
        .paths
        .resources
        .as_ref()
        .map(|r| r.join("THIRD-PARTY-NOTICES.txt"))
        .filter(|f| f.is_file())
        .ok_or("The license list only comes with the installed app.")?;
    tauri_plugin_opener::open_path(file, None::<&str>).map_err(err)
}

#[tauri::command]
pub fn clear_history(app: AppHandle, state: State<'_, AppState>) -> CmdResult<SettingsView> {
    state.store.clear().map_err(err)?;
    Ok(settings_view(&app, &state))
}
