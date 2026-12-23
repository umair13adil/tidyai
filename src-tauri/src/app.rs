//! App state and the commands the UI calls.

use crate::{
    download::{self, Outcome},
    history::{self, RunMeta, RunResult, RunStatus, RunView, Store, UndoResult, trace},
    llm::{self, server},
    models::{self, CatalogModel, FoundModel},
    policy::{self, Policy},
    settings::Settings,
    skills::{self, Built, FolderSnapshot, Skill, Suggestion},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};

const CONTEXT_TOKENS: u32 = 4096;

pub struct Paths {
    pub settings: PathBuf,
    pub journal: PathBuf,
    pub models: PathBuf,
    pub logs: PathBuf,
    pub home: PathBuf,
    pub cache: Option<PathBuf>,
    /// Files that ship with the app, including the AI engine.
    pub resources: Option<PathBuf>,
}

struct Pending {
    built: Built,
    folder: PathBuf,
    request: Option<String>,
    trace: Vec<history::TraceEntry>,
}

pub struct AppState {
    paths: Paths,
    memory: u64,
    settings: Mutex<Settings>,
    status: Mutex<ModelStatus>,
    server: Mutex<Option<server::Server>>,
    plans: Mutex<BTreeMap<String, Pending>>,
    download_cancel: Mutex<Option<Arc<AtomicBool>>>,
    store: Store,
    /// Held while files are being changed, so an undo never overlaps a run.
    changing: Arc<Mutex<()>>,
    /// Set to stop the run in progress after its current step.
    stop_run: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ModelStatus {
    NotStarted,
    Downloading {
        downloaded_bytes: u64,
        total_bytes: u64,
        seconds_left: Option<f64>,
        paused: bool,
    },
    WarmingUp,
    Ready,
    Failed {
        message: String,
    },
    LowDisk {
        needed_bytes: u64,
        free_bytes: u64,
        smaller_model_bytes: u64,
    },
}

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl AppState {
    pub fn new(paths: Paths) -> Self {
        let memory = sysinfo::System::new()
            .map(|mut sys| {
                sys.refresh_memory();
                sys.total_memory()
            })
            .unwrap_or(8_000_000_000);
        let settings = Settings::load(&paths.settings);
        let store = Store::new(paths.journal.clone());
        let _ = store.recover();
        let _ = store.prune(settings.history_days);
        Self {
            memory,
            settings: Mutex::new(settings),
            status: Mutex::new(ModelStatus::NotStarted),
            server: Mutex::new(None),
            plans: Mutex::default(),
            download_cancel: Mutex::new(None),
            store,
            changing: Arc::default(),
            stop_run: Arc::default(),
            paths,
        }
    }

    fn save_settings(&self, s: &Settings) -> CmdResult<()> {
        s.save(&self.paths.settings).map_err(err)
    }

    fn policy(&self) -> Policy {
        let mut folders = self.settings.lock().unwrap().folders.clone();
        folders.retain(|f| !policy::is_system_folder(f, &self.paths.home));
        Policy::new(folders)
    }

    pub(crate) fn has_folder(&self, path: &Path) -> bool {
        let settings = self.settings.lock().unwrap();
        settings.folders.iter().any(|f| f == path)
    }

    /// Only folders the user added in TidyAI may be read or changed.
    fn allowed_folder(&self, path: &str) -> CmdResult<PathBuf> {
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

    fn recommended(&self) -> CatalogModel {
        models::recommended(self.memory)
    }
}

fn set_status(app: &AppHandle, status: ModelStatus) {
    let state = app.state::<AppState>();
    *state.status.lock().unwrap() = status.clone();
    let _ = app.emit("model-status", status);
}

/// On launch: start the model the user chose before, if it is still there.
pub fn on_launch(app: &AppHandle) {
    let state = app.state::<AppState>();
    let model = state.settings.lock().unwrap().model_path.clone();
    if let Some(path) = model.filter(|p| p.is_file()) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { start_model(app, path).await });
    }
}

pub fn on_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.server.lock().unwrap().take();
    if let Some(flag) = state.download_cancel.lock().unwrap().as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
}

async fn start_model(app: AppHandle, model: PathBuf) {
    set_status(&app, ModelStatus::WarmingUp);
    let state = app.state::<AppState>();
    state.server.lock().unwrap().take();
    let Some(binary) = server::find_binary(state.paths.resources.as_deref()) else {
        set_status(
            &app,
            ModelStatus::Failed {
                message: if cfg!(any(debug_assertions, not(windows))) {
                    "TidyAI couldn't find llama-server. Install llama.cpp, or run scripts/fetch-llama-server.".into()
                } else {
                    "Part of TidyAI is missing. Install TidyAI again to fix it.".into()
                },
            },
        );
        return;
    };
    let log = state.paths.logs.join("llama-server.log");
    let started = match server::start(&binary, &model, CONTEXT_TOKENS, &log) {
        Ok(s) => s,
        Err(e) => {
            set_status(
                &app,
                ModelStatus::Failed {
                    message: format!("Couldn't start llama-server: {e}"),
                },
            );
            return;
        }
    };
    let base = started.endpoint().url;
    *state.server.lock().unwrap() = Some(started);
    let alive = || {
        app.state::<AppState>()
            .server
            .lock()
            .unwrap()
            .as_mut()
            .is_some_and(|s| s.alive())
    };
    match server::wait_ready(&base, Duration::from_secs(180), alive).await {
        Ok(()) => set_status(&app, ModelStatus::Ready),
        Err(e) => {
            let tail = server::log_tail(&log);
            state.server.lock().unwrap().take();
            set_status(
                &app,
                ModelStatus::Failed {
                    message: format!("The AI model didn't start: {e}. {tail}"),
                },
            );
        }
    }
}

// ------------------------------------------------------------------ model ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    machine: String,
    memory_gb: u64,
    gpu: Option<String>,
}

#[tauri::command]
pub fn get_hardware(state: State<'_, AppState>) -> Hardware {
    let mac = cfg!(target_os = "macos");
    Hardware {
        machine: if mac {
            "your Mac".into()
        } else {
            "this PC".into()
        },
        memory_gb: (state.memory as f64 / 1_073_741_824.0).round() as u64,
        gpu: (mac && cfg!(target_arch = "aarch64")).then(|| "Apple GPU".into()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    name: String,
    quant: String,
    size_bytes: u64,
    context_tokens: u32,
    backend: String,
    tier: &'static str,
    path: Option<PathBuf>,
}

#[tauri::command]
pub fn get_model(state: State<'_, AppState>) -> ModelInfo {
    let backend = if cfg!(target_os = "macos") {
        "GPU (Metal)"
    } else {
        "GPU if available, else CPU"
    };
    let chosen = state.settings.lock().unwrap().model_path.clone();
    match chosen {
        Some(path) => {
            let file = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let (name, quant) = models::describe(&file);
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            ModelInfo {
                tier: if size < 1_500_000_000 {
                    "basic"
                } else {
                    "standard"
                },
                name,
                quant: quant.unwrap_or_default(),
                size_bytes: size,
                context_tokens: CONTEXT_TOKENS,
                backend: backend.into(),
                path: Some(path),
            }
        }
        None => {
            let rec = state.recommended();
            ModelInfo {
                name: rec.name.into(),
                quant: rec.quant.into(),
                size_bytes: rec.bytes,
                context_tokens: CONTEXT_TOKENS,
                backend: backend.into(),
                tier: if rec.basic { "basic" } else { "standard" },
                path: None,
            }
        }
    }
}

#[tauri::command]
pub fn model_status(state: State<'_, AppState>) -> ModelStatus {
    state.status.lock().unwrap().clone()
}

#[tauri::command]
pub async fn detect_models(state: State<'_, AppState>) -> CmdResult<Vec<FoundModel>> {
    let p = &state.paths;
    let locations = models::search_locations(&p.home, p.cache.as_deref(), &p.models);
    let ollama = std::env::var_os("OLLAMA_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| p.home.join(".ollama").join("models"));
    let memory = state.memory;
    tauri::async_runtime::spawn_blocking(move || models::detect(&locations, &ollama, memory))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn use_model(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err("That model file is no longer there.".into());
    }
    {
        let mut s = state.settings.lock().unwrap();
        s.model_path = Some(path.clone());
        state.save_settings(&s)?;
    }
    if let Some(flag) = state.download_cancel.lock().unwrap().take() {
        flag.store(true, Ordering::Relaxed);
    }
    tauri::async_runtime::spawn(start_model(app, path));
    Ok(())
}

fn free_space(dir: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let dir = dir
        .canonicalize()
        .ok()
        .or_else(|| dir.parent()?.canonicalize().ok())?;
    disks
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

#[tauri::command]
pub async fn start_model_download(
    app: AppHandle,
    state: State<'_, AppState>,
    smaller: bool,
) -> CmdResult<()> {
    let model = if smaller {
        models::SMALL
    } else {
        state.recommended()
    };
    if matches!(
        *state.status.lock().unwrap(),
        ModelStatus::Downloading { paused: false, .. }
    ) {
        return Ok(());
    }
    let _ = std::fs::create_dir_all(&state.paths.models);
    let dest = state.paths.models.join(model.file);
    let part_len = std::fs::metadata(dest.with_extension("gguf.part"))
        .map(|m| m.len())
        .unwrap_or(0);
    let needed = model.bytes.saturating_sub(part_len) + 1_000_000_000;
    if let Some(free) = free_space(&state.paths.models)
        && free < needed
    {
        set_status(
            &app,
            ModelStatus::LowDisk {
                needed_bytes: needed,
                free_bytes: free,
                smaller_model_bytes: models::SMALL.bytes,
            },
        );
        return Ok(());
    }

    let cancel = Arc::new(AtomicBool::new(false));
    *state.download_cancel.lock().unwrap() = Some(cancel.clone());
    set_status(
        &app,
        ModelStatus::Downloading {
            downloaded_bytes: part_len,
            total_bytes: model.bytes,
            seconds_left: None,
            paused: false,
        },
    );
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let progress_app = app2.clone();
        let result = download::download(&model, &dest, cancel, move |p| {
            set_status(
                &progress_app,
                ModelStatus::Downloading {
                    downloaded_bytes: p.downloaded,
                    total_bytes: p.total,
                    seconds_left: p.seconds_left,
                    paused: false,
                },
            );
        })
        .await;
        match result {
            Ok(Outcome::Done(path)) => {
                let state = app2.state::<AppState>();
                {
                    let mut s = state.settings.lock().unwrap();
                    s.model_path = Some(path.clone());
                    let _ = state.save_settings(&s);
                }
                start_model(app2, path).await;
            }
            Ok(Outcome::Paused) => {
                let status = app2.state::<AppState>().status.lock().unwrap().clone();
                if let ModelStatus::Downloading {
                    downloaded_bytes,
                    total_bytes,
                    ..
                } = status
                {
                    set_status(
                        &app2,
                        ModelStatus::Downloading {
                            downloaded_bytes,
                            total_bytes,
                            seconds_left: None,
                            paused: true,
                        },
                    );
                }
            }
            Err(message) => set_status(&app2, ModelStatus::Failed { message }),
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn pause_model_download(
    app: AppHandle,
    state: State<'_, AppState>,
    paused: bool,
) -> CmdResult<()> {
    if paused {
        if let Some(flag) = state.download_cancel.lock().unwrap().as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
        Ok(())
    } else {
        let smaller = state.settings.lock().unwrap().model_path.is_none()
            && std::fs::metadata(
                state
                    .paths
                    .models
                    .join(models::SMALL.file)
                    .with_extension("gguf.part"),
            )
            .is_ok();
        start_model_download(app, state, smaller).await
    }
}

// ------------------------------------------------------------------ folders ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchInfo {
    /// True until the user has added a first folder.
    first_run: bool,
    folders: Vec<FolderView>,
}

#[tauri::command]
pub fn launch_info(app: AppHandle, state: State<'_, AppState>) -> LaunchInfo {
    let view = settings_view(&app, &state);
    LaunchInfo {
        first_run: view.folders.is_empty(),
        folders: view.folders,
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

#[tauri::command]
pub async fn scan_folder(state: State<'_, AppState>, path: String) -> CmdResult<FolderSnapshot> {
    let dir = state.allowed_folder(&path)?;
    tauri::async_runtime::spawn_blocking(move || skills::snapshot(&dir))
        .await
        .map_err(err)?
        .map_err(|e| format!("TidyAI can't read {path}: {e}"))
}

#[tauri::command]
pub async fn suggestions(state: State<'_, AppState>, path: String) -> CmdResult<Vec<Suggestion>> {
    let dir = state.allowed_folder(&path)?;
    tauri::async_runtime::spawn_blocking(move || skills::suggestions(&dir))
        .await
        .map_err(err)?
        .map_err(err)
}

// ------------------------------------------------------------------ plans ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanPreview {
    id: String,
    /// The task was picked by the AI model from a typed request.
    from_ai: bool,
    #[serde(flatten)]
    built: Built,
}

fn store_plan(
    state: &AppState,
    folder: PathBuf,
    built: Built,
    request: Option<String>,
    trace: Vec<history::TraceEntry>,
) -> CmdResult<PlanPreview> {
    state.policy().check_plan(&built.plan).map_err(err)?;
    let id = format!("plan-{}", history::now_nanos());
    let preview = PlanPreview {
        id: id.clone(),
        from_ai: request.is_some(),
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
                "{} changes{}, checked against TidyAI's folder rules",
                skills::thousands(built.moves),
                if built.new_folders > 0 {
                    format!(" into {} new folders", built.new_folders)
                } else {
                    String::new()
                }
            ),
        )
    }
}

#[tauri::command]
pub async fn preview_suggestion(
    state: State<'_, AppState>,
    path: String,
    skill: Skill,
) -> CmdResult<PlanPreview> {
    let dir = state.allowed_folder(&path)?;
    let d = dir.clone();
    let built = tauri::async_runtime::spawn_blocking(move || skills::build_for(&d, skill))
        .await
        .map_err(err)?
        .map_err(err)?;
    let t = vec![trace("Suggestion", skill.label()), planned_trace(&built)];
    store_plan(&state, dir, built, None, t)
}

#[tauri::command]
pub async fn preview_request(
    state: State<'_, AppState>,
    path: String,
    request: String,
) -> CmdResult<PlanPreview> {
    let dir = state.allowed_folder(&path)?;
    let base = state
        .server
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.endpoint())
        .ok_or("The AI model isn't running yet.")?;
    let d = dir.clone();
    let context = tauri::async_runtime::spawn_blocking(move || folder_context(&d))
        .await
        .map_err(err)?;
    let mut t = vec![trace("Request", request.clone())];
    let started = Instant::now();
    let (route, raw) = llm::route(&base, &request, &context).await?;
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
    let d = dir.clone();
    let built = tauri::async_runtime::spawn_blocking(move || skills::build_for(&d, skill))
        .await
        .map_err(err)?
        .map_err(err)?;
    t.push(planned_trace(&built));
    store_plan(&state, dir, built, Some(request), t)
}

/// A short, content-free description of the folder for the model.
fn folder_context(dir: &Path) -> String {
    match skills::snapshot(dir) {
        Ok(s) => {
            let types: Vec<String> = s
                .by_type
                .iter()
                .map(|t| format!("{} {}", t.count, t.label))
                .collect();
            format!("{} ({} files: {})", s.name, s.files, types.join(", "))
        }
        Err(_) => skills::folder_name(dir),
    }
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
        Skill::SortByType => format!("Sorted {} by file type", b.folder_name),
        Skill::GroupByMonth => format!("Grouped {} by month", b.folder_name),
        Skill::RenameScreenshots => {
            format!("Renamed {} screenshots by date", skills::thousands(b.moves))
        }
        Skill::LargestFiles => format!("Found the largest files in {}", b.folder_name),
        Skill::OldestFiles => format!("Found the oldest files in {}", b.folder_name),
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
    Ok(())
}

#[tauri::command]
pub async fn apply_plan(
    app: AppHandle,
    state: State<'_, AppState>,
    plan_id: String,
    excluded: HashSet<usize>,
) -> CmdResult<RunResult> {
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
    let journal = state.paths.journal.clone();
    let changing = state.changing.clone();
    let stop = state.stop_run.clone();
    tauri::async_runtime::spawn_blocking(move || {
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
    .map_err(err)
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

#[tauri::command]
pub async fn undo_run(state: State<'_, AppState>, run_id: String) -> CmdResult<UndoResult> {
    if run_id.contains(['/', '\\']) || run_id.contains("..") {
        return Err("Unknown run.".into());
    }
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
pub async fn history(state: State<'_, AppState>) -> CmdResult<Vec<RunView>> {
    let journal = state.paths.journal.clone();
    tauri::async_runtime::spawn_blocking(move || Store::new(journal).list(50))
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
