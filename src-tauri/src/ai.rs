//! Runs the AI model only while it is needed, downloads models and switches
//! between them.

use crate::{
    app::{AppState, CmdResult, err},
    disk_search,
    download::{self, Outcome},
    hardware::{self, Hardware, Recommendation},
    llm::server::{self, Endpoint, Server},
    models::{self, CatalogModel, Fit, FoundModel},
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};

pub const CONTEXT_TOKENS: u32 = 4096;
/// The model takes gigabytes of memory, so it is unloaded after this long unused.
const IDLE: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ModelStatus {
    /// No model chosen.
    NotStarted,
    /// The first model is downloading, so there is none to use yet.
    Downloading {
        downloaded_bytes: u64,
        total_bytes: u64,
        seconds_left: Option<f64>,
        paused: bool,
    },
    /// Chosen, but not in memory. The next request loads it.
    Asleep,
    WarmingUp,
    Ready,
    Failed {
        message: String,
    },
    LowDisk {
        needed_bytes: u64,
        free_bytes: u64,
        /// A smaller model that would fit, if there is one.
        smaller_model: Option<&'static str>,
        smaller_model_bytes: u64,
    },
}

/// The download in progress. There is one at a time.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    id: &'static str,
    downloaded_bytes: u64,
    total_bytes: u64,
    seconds_left: Option<f64>,
    paused: bool,
    error: Option<String>,
}

pub struct Ai {
    status: Mutex<ModelStatus>,
    server: Mutex<Option<Running>>,
    /// Held while a model loads, so two requests never load it twice.
    loading: tokio::sync::Mutex<()>,
    /// Requests being answered. The model is not unloaded during one.
    busy: AtomicUsize,
    last_used: Mutex<Instant>,
    /// The graphics driver failed in this session, so the processor is used.
    gpu_failed: AtomicBool,
    download: Mutex<Option<Download>>,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    hardware: Mutex<Option<Hardware>>,
}

/// What a question needs the model to do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    Text,
    Pictures,
}

struct Running {
    server: Server,
    model: PathBuf,
    /// Loaded with the part that sees pictures.
    sees: bool,
    /// "graphics card" or "processor", read from the engine's log.
    backend: &'static str,
}

impl Ai {
    pub fn new(has_model: bool) -> Self {
        Self {
            status: Mutex::new(if has_model {
                ModelStatus::Asleep
            } else {
                ModelStatus::NotStarted
            }),
            server: Mutex::new(None),
            loading: tokio::sync::Mutex::new(()),
            busy: AtomicUsize::new(0),
            last_used: Mutex::new(Instant::now()),
            gpu_failed: AtomicBool::new(false),
            download: Mutex::new(None),
            cancel: Mutex::new(None),
            hardware: Mutex::new(None),
        }
    }

    pub fn stop(&self) {
        self.server.lock().unwrap().take();
        self.pause();
    }

    fn pause(&self) {
        if let Some(flag) = self.cancel.lock().unwrap().as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn running(&self, model: &Path, need: Need) -> Option<Endpoint> {
        let mut guard = self.server.lock().unwrap();
        let r = guard.as_mut()?;
        let fits = r.model == model && (r.sees || need == Need::Text);
        (fits && r.server.alive()).then(|| r.server.endpoint())
    }
}

fn set_status(app: &AppHandle, status: ModelStatus) {
    *app.state::<AppState>().ai.status.lock().unwrap() = status.clone();
    let _ = app.emit("model-status", status);
}

/// The model file in use, if it is still there.
fn chosen(state: &AppState) -> Option<PathBuf> {
    let path = state.settings.lock().unwrap().model_path.clone();
    path.filter(|p| p.is_file())
}

/// Unloads the model when it hasn't been used for a while.
pub fn watch_idle(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let state = app.state::<AppState>();
            let ai = &state.ai;
            let Ok(_loading) = ai.loading.try_lock() else {
                continue;
            };
            let idle = ai.last_used.lock().unwrap().elapsed() >= IDLE;
            if idle && ai.busy.load(Ordering::SeqCst) == 0 {
                let stopped = ai.server.lock().unwrap().take().is_some();
                if stopped {
                    show_unloaded(&app);
                }
            }
        }
    });
}

/// The status after the engine stopped, unless it already says something better,
/// such as how far a download is.
fn show_unloaded(app: &AppHandle) {
    let state = app.state::<AppState>();
    let loaded = matches!(
        *state.ai.status.lock().unwrap(),
        ModelStatus::Ready | ModelStatus::WarmingUp
    );
    if loaded && chosen(&state).is_some() {
        set_status(app, ModelStatus::Asleep);
    }
}

/// Loads the chosen model if it isn't in memory, and returns where to reach it.
async fn ensure(app: &AppHandle) -> CmdResult<Endpoint> {
    ensure_for(app, Need::Text).await
}

/// Only one model is in memory at a time, so a question about pictures can unload
/// the chosen model, and the other way around.
async fn ensure_for(app: &AppHandle, need: Need) -> CmdResult<Endpoint> {
    let state = app.state::<AppState>();
    let ai = &state.ai;
    let _loading = ai.loading.lock().await;
    *ai.last_used.lock().unwrap() = Instant::now();
    if need == Need::Pictures {
        let (model, eyes) =
            vision_files(&state).ok_or("Download the AI model for pictures first.")?;
        if let Some(endpoint) = ai.running(&model, need) {
            return Ok(endpoint);
        }
        ai.server.lock().unwrap().take();
        show_unloaded(app);
        let result = load(app, &model, Some(&eyes)).await;
        *ai.last_used.lock().unwrap() = Instant::now();
        return result;
    }
    let model = chosen(&state).ok_or("Download or choose an AI model first.")?;
    if let Some(endpoint) = ai.running(&model, need) {
        set_status(app, ModelStatus::Ready);
        return Ok(endpoint);
    }
    set_status(app, ModelStatus::WarmingUp);
    ai.server.lock().unwrap().take();
    let result = load(app, &model, None).await;
    *ai.last_used.lock().unwrap() = Instant::now();
    match &result {
        Ok(_) => set_status(app, ModelStatus::Ready),
        Err(message) => set_status(
            app,
            ModelStatus::Failed {
                message: message.clone(),
            },
        ),
    }
    result
}

async fn load(app: &AppHandle, model: &Path, eyes: Option<&Path>) -> CmdResult<Endpoint> {
    let state = app.state::<AppState>();
    let binary = server::find_binary(state.paths.resources.as_deref()).ok_or(
        if cfg!(any(debug_assertions, not(windows))) {
            "TidyAI couldn't find llama-server. Install llama.cpp, or run scripts/fetch-llama-server."
        } else {
            "Part of TidyAI is missing. Install TidyAI again to fix it."
        },
    )?;
    let use_gpu = state.settings.lock().unwrap().use_gpu;
    if use_gpu && !state.ai.gpu_failed.load(Ordering::Relaxed) {
        match start(app, &binary, model, eyes, true).await {
            Ok(endpoint) => return Ok(endpoint),
            // Old or broken graphics drivers are common. The processor always works.
            Err(_) => state.ai.gpu_failed.store(true, Ordering::Relaxed),
        }
    }
    start(app, &binary, model, eyes, false).await
}

async fn start(
    app: &AppHandle,
    binary: &Path,
    model: &Path,
    eyes: Option<&Path>,
    gpu: bool,
) -> CmdResult<Endpoint> {
    let state = app.state::<AppState>();
    let log = state.paths.logs.join("llama-server.log");
    let started = server::start(binary, model, eyes, CONTEXT_TOKENS, gpu, &log)
        .map_err(|e| format!("The AI model didn't start: {e}"))?;
    let endpoint = started.endpoint();
    *state.ai.server.lock().unwrap() = Some(Running {
        server: started,
        model: model.to_path_buf(),
        sees: eyes.is_some(),
        backend: "processor",
    });
    let alive = || {
        let mut guard = state.ai.server.lock().unwrap();
        guard.as_mut().is_some_and(|r| r.server.alive())
    };
    if let Err(e) = server::wait_ready(&endpoint.url, Duration::from_secs(180), alive).await {
        state.ai.server.lock().unwrap().take();
        let tail = server::log_tail(&log);
        return Err(format!("The AI model didn't start: {e}. {tail}"));
    }
    if gpu
        && server::on_gpu(&log)
        && let Some(r) = state.ai.server.lock().unwrap().as_mut()
    {
        r.backend = "graphics card";
    }
    Ok(endpoint)
}

struct Busy<'a>(&'a Ai);

impl<'a> Busy<'a> {
    fn new(ai: &'a Ai) -> Self {
        ai.busy.fetch_add(1, Ordering::SeqCst);
        Self(ai)
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        *self.0.last_used.lock().unwrap() = Instant::now();
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Asks the model something, loading it first if needed. If the graphics driver
/// crashes the engine halfway, the question is asked again on the processor.
pub async fn ask<T, F>(app: &AppHandle, question: impl Fn(Endpoint) -> F) -> CmdResult<T>
where
    F: Future<Output = CmdResult<T>>,
{
    ask_for(app, Need::Text, question).await
}

/// Like [`ask`], but the model can look at pictures.
pub async fn ask_seeing<T, F>(app: &AppHandle, question: impl Fn(Endpoint) -> F) -> CmdResult<T>
where
    F: Future<Output = CmdResult<T>>,
{
    ask_for(app, Need::Pictures, question).await
}

async fn ask_for<T, F>(
    app: &AppHandle,
    need: Need,
    question: impl Fn(Endpoint) -> F,
) -> CmdResult<T>
where
    F: Future<Output = CmdResult<T>>,
{
    let state = app.state::<AppState>();
    let _busy = Busy::new(&state.ai);
    let result = question(ensure_for(app, need).await?).await;
    let crashed = result.is_err() && {
        let mut guard = state.ai.server.lock().unwrap();
        guard.as_mut().is_some_and(|r| !r.server.alive())
    };
    if crashed && !state.ai.gpu_failed.swap(true, Ordering::Relaxed) {
        return question(ensure_for(app, need).await?).await;
    }
    result
}

// ------------------------------------------------------------------ commands ---

/// Slow the first time, because it asks the engine about the graphics card.
async fn hardware_of(state: &AppState) -> Hardware {
    if let Some(hw) = state.ai.hardware.lock().unwrap().clone() {
        return Hardware {
            free_bytes: hardware::free_space(&state.paths.models),
            ..hw
        };
    }
    let engine = server::find_binary(state.paths.resources.as_deref());
    let dir = state.paths.models.clone();
    let hw =
        tauri::async_runtime::spawn_blocking(move || hardware::detect(engine.as_deref(), &dir))
            .await
            .unwrap_or_default();
    *state.ai.hardware.lock().unwrap() = Some(hw.clone());
    hw
}

#[tauri::command]
pub async fn get_hardware(state: State<'_, AppState>) -> CmdResult<Hardware> {
    Ok(hardware_of(&state).await)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    name: String,
    quant: String,
    size_bytes: u64,
    context_tokens: u32,
    /// What runs the model right now. Null while it isn't loaded.
    backend: Option<&'static str>,
    tier: &'static str,
    path: Option<PathBuf>,
}

#[tauri::command]
pub async fn get_model(state: State<'_, AppState>) -> CmdResult<ModelInfo> {
    let backend = state.ai.server.lock().unwrap().as_ref().map(|r| r.backend);
    if let Some(path) = chosen(&state) {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let (name, quant) = models::describe(&file);
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        return Ok(ModelInfo {
            tier: if size < 1_500_000_000 {
                "basic"
            } else {
                "standard"
            },
            name,
            quant: quant.unwrap_or_default(),
            size_bytes: size,
            context_tokens: CONTEXT_TOKENS,
            backend,
            path: Some(path),
        });
    }
    let rec = recommended(&state).await;
    Ok(ModelInfo {
        name: rec.name.into(),
        quant: rec.quant.into(),
        size_bytes: rec.bytes,
        context_tokens: CONTEXT_TOKENS,
        backend: None,
        tier: if rec.id == models::SMALL.id {
            "basic"
        } else {
            "standard"
        },
        path: None,
    })
}

async fn recommended(state: &AppState) -> CatalogModel {
    models::by_id(hardware::recommend(&hardware_of(state).await).id).unwrap_or(models::STANDARD)
}

#[tauri::command]
pub fn model_status(state: State<'_, AppState>) -> ModelStatus {
    state.ai.status.lock().unwrap().clone()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    hardware: Hardware,
    recommendation: Recommendation,
    models: Vec<LibraryModel>,
    download: Option<Download>,
    /// Space all downloaded models take.
    used_bytes: u64,
    use_gpu: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryModel {
    id: &'static str,
    name: &'static str,
    quant: &'static str,
    size_bytes: u64,
    summary: &'static str,
    /// Where it is, once downloaded.
    path: Option<PathBuf>,
    in_use: bool,
    recommended: bool,
    /// Why it may not run well here.
    warning: Option<String>,
    /// Part of it was downloaded before.
    partial_bytes: u64,
}

/// Also true for a copy of the model that another app downloaded.
fn same_model(m: &CatalogModel, file: Option<&Path>) -> bool {
    let Some(name) = file.and_then(|f| f.file_name()) else {
        return false;
    };
    models::describe(&name.to_string_lossy()) == (m.name.into(), Some(m.quant.into()))
}

/// The models TidyAI offers, which are downloaded, and which one fits best.
#[tauri::command]
pub async fn model_library(state: State<'_, AppState>) -> CmdResult<Library> {
    let hardware = hardware_of(&state).await;
    let recommendation = hardware::recommend(&hardware);
    let current = chosen(&state);
    let mut used_bytes = 0;
    let models = models::CATALOG
        .iter()
        .map(|m| {
            let file = state.paths.models.join(m.file);
            let path = file.is_file().then_some(file.clone());
            let partial_bytes =
                std::fs::metadata(download::part_file(&file)).map_or(0, |f| f.len());
            used_bytes += path.as_ref().map_or(0, |_| m.bytes) + partial_bytes;
            LibraryModel {
                id: m.id,
                name: m.name,
                quant: m.quant,
                size_bytes: m.bytes,
                summary: m.summary,
                in_use: same_model(m, current.as_deref()),
                path,
                recommended: m.id == recommendation.id,
                warning: (hardware.memory_gb < m.min_memory_gb).then(|| {
                    format!(
                        "Made for {} GB of memory. May be slow here.",
                        m.min_memory_gb
                    )
                }),
                partial_bytes,
            }
        })
        .collect();
    Ok(Library {
        recommendation,
        models,
        download: state.ai.download.lock().unwrap().clone(),
        used_bytes,
        use_gpu: state.settings.lock().unwrap().use_gpu,
        hardware,
    })
}

/// How long to look around the drives for a model.
const DISK_SEARCH: Duration = Duration::from_secs(20);

/// Model files on this computer, best first. Looks where other AI tools keep them.
/// With `everywhere`, it also searches the user's folder and the built-in drives.
#[tauri::command]
pub async fn detect_models(
    state: State<'_, AppState>,
    everywhere: bool,
) -> CmdResult<Vec<FoundModel>> {
    let hw = hardware_of(&state).await;
    let rec = models::by_id(hardware::recommend(&hw).id).unwrap_or(models::STANDARD);
    let fit = Fit {
        rec,
        max_bytes: hardware::comfortable_bytes(&hw, &rec),
    };
    let p = state.paths.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let locations =
            models::search_locations(&p.home, p.cache.as_deref(), &p.other_apps, &p.models);
        let ollama = std::env::var_os("OLLAMA_MODELS")
            .map(PathBuf::from)
            .into_iter()
            .chain([p.home.join(".ollama").join("models")])
            .collect::<Vec<_>>();
        let mut found = models::detect(&locations, &ollama, &fit);
        if everywhere {
            let hits = disk_search::search(&disk_search::roots(&p.home), DISK_SEARCH);
            let more = models::from_hits(hits, &fit);
            found = models::merge(found, more);
        }
        found
    })
    .await
    .map_err(err)
}

/// Starts using a model that is already on this computer, if none is chosen yet or
/// the chosen file is gone. If the best one doesn't load, tries the next.
#[tauri::command]
pub async fn auto_select_model(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if chosen(&state).is_some() {
        return Ok(());
    }
    let mut found = detect_models(state.clone(), false).await?;
    if found.is_empty() {
        found = detect_models(state.clone(), true).await?;
    }
    for model in found.into_iter().take(3) {
        // The user may have chosen or removed a model in the meantime.
        if chosen(&state).is_some() {
            break;
        }
        choose(&state, Some(model.path.clone()))?;
        if ensure(&app).await.is_ok() || chosen(&state).as_ref() != Some(&model.path) {
            break;
        }
        choose(&state, None)?;
    }
    if chosen(&state).is_none() && state.ai.download.lock().unwrap().is_none() {
        set_status(&app, ModelStatus::NotStarted);
    }
    Ok(())
}

/// Switches to another model file and loads it, so a problem shows right away.
#[tauri::command]
pub async fn use_model(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err("That model file is no longer there.".into());
    }
    if !models::is_gguf(&path) {
        return Err("That file isn't a GGUF model.".into());
    }
    switch_to(&app, &state, Some(path))
}

fn switch_to(app: &AppHandle, state: &AppState, path: Option<PathBuf>) -> CmdResult<()> {
    let load = path.is_some();
    choose(state, path)?;
    if load {
        wake_model(app.clone());
    }
    Ok(())
}

fn choose(state: &AppState, path: Option<PathBuf>) -> CmdResult<()> {
    let mut s = state.settings.lock().unwrap();
    s.model_path = path;
    state.save_settings(&s)
}

/// Loads the model in the background, for example when the user starts typing.
#[tauri::command]
pub fn wake_model(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if chosen(&app.state::<AppState>()).is_some() {
            let _ = ensure(&app).await;
        }
    });
}

#[tauri::command]
pub async fn set_use_gpu(app: AppHandle, state: State<'_, AppState>, on: bool) -> CmdResult<()> {
    {
        let mut s = state.settings.lock().unwrap();
        s.use_gpu = on;
        state.save_settings(&s)?;
    }
    state.ai.gpu_failed.store(false, Ordering::Relaxed);
    let _loading = state.ai.loading.lock().await;
    let was_running = state.ai.server.lock().unwrap().take().is_some();
    if was_running {
        set_status(&app, ModelStatus::Asleep);
    }
    Ok(())
}

/// Keeps one copy of the progress for Settings, and shows it as the model status
/// while there is no other model to use.
fn set_download(app: &AppHandle, d: Option<Download>) {
    let state = app.state::<AppState>();
    *state.ai.download.lock().unwrap() = d.clone();
    let _ = app.emit("model-download", d.clone());
    if chosen(&state).is_some() {
        return;
    }
    set_status(
        app,
        match d {
            None => ModelStatus::NotStarted,
            Some(Download {
                error: Some(message),
                ..
            }) => ModelStatus::Failed { message },
            Some(d) => ModelStatus::Downloading {
                downloaded_bytes: d.downloaded_bytes,
                total_bytes: d.total_bytes,
                seconds_left: d.seconds_left,
                paused: d.paused,
            },
        },
    );
}

/// Downloads a model by its id, or the recommended one. Continues a partial file.
/// With `switch`, TidyAI starts using it when it is done.
#[tauri::command]
pub async fn start_model_download(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
    switch: Option<bool>,
) -> CmdResult<()> {
    let model = match id {
        Some(id) => models::by_id(&id).ok_or("TidyAI doesn't know that model.")?,
        None => recommended(&state).await,
    };
    let dest = state.paths.models.join(model.file);
    if dest.is_file() {
        return switch_to(&app, &state, Some(dest));
    }
    let _ = std::fs::create_dir_all(&state.paths.models);
    let part_len = std::fs::metadata(download::part_file(&dest)).map_or(0, |m| m.len());
    let needed = model.space_needed().saturating_sub(part_len);
    if let Some(free) = hardware::free_space(&state.paths.models)
        && free < needed
    {
        let smaller = models::CATALOG
            .iter()
            .rfind(|m| m.bytes < model.bytes && m.space_needed() <= free);
        if chosen(&state).is_some() {
            return Err(format!(
                "{} needs {} free, and this drive has {}.",
                model.name,
                crate::skills::human_bytes(needed),
                crate::skills::human_bytes(free)
            ));
        }
        set_status(
            &app,
            ModelStatus::LowDisk {
                needed_bytes: needed,
                free_bytes: free,
                smaller_model: smaller.map(|m| m.id),
                smaller_model_bytes: smaller.map_or(0, |m| m.bytes),
            },
        );
        return Ok(());
    }

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut guard = state.ai.cancel.lock().unwrap();
        if guard.is_some() {
            let same = state
                .ai
                .download
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|d| d.id == model.id);
            return if same {
                Ok(())
            } else {
                Err("Another model is downloading. Wait for it, or pause it first.".into())
            };
        }
        *guard = Some(cancel.clone());
    }
    let mut now = Download {
        id: model.id,
        downloaded_bytes: part_len,
        total_bytes: model.bytes,
        seconds_left: None,
        paused: false,
        error: None,
    };
    set_download(&app, Some(now.clone()));
    tauri::async_runtime::spawn(async move {
        let progress_app = app.clone();
        let template = now.clone();
        let flag = cancel.clone();
        let result = download::download(&model, &dest, cancel, move |p| {
            // A last report can arrive just after the user paused.
            if !flag.load(Ordering::Relaxed) {
                set_download(
                    &progress_app,
                    Some(Download {
                        downloaded_bytes: p.downloaded,
                        total_bytes: p.total,
                        seconds_left: p.seconds_left,
                        ..template.clone()
                    }),
                );
            }
        })
        .await;
        let state = app.state::<AppState>();
        now.downloaded_bytes = std::fs::metadata(download::part_file(&dest)).map_or(0, |m| m.len());
        match result {
            Ok(Outcome::Done(path)) => {
                state.ai.cancel.lock().unwrap().take();
                // Don't change the model someone is using without being asked.
                if switch == Some(true) || chosen(&state).is_none() {
                    let _ = switch_to(&app, &state, Some(path));
                }
                set_download(&app, None);
            }
            Ok(Outcome::Paused) => {
                state.ai.cancel.lock().unwrap().take();
                now.paused = true;
                set_download(&app, Some(now));
            }
            Err(message) => {
                state.ai.cancel.lock().unwrap().take();
                now.error = Some(message);
                set_download(&app, Some(now));
            }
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
        state.ai.pause();
        return Ok(());
    }
    let id = state
        .ai
        .download
        .lock()
        .unwrap()
        .as_ref()
        .map(|d| d.id.to_string());
    start_model_download(app, state, id, None).await
}

/// Deletes a model TidyAI downloaded. Models from other apps are never deleted.
#[tauri::command]
pub async fn remove_model(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let model = models::by_id(&id).ok_or("TidyAI doesn't know that model.")?;
    let file = state.paths.models.join(model.file);
    let downloading = state
        .ai
        .download
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|d| d.id == model.id);
    if downloading {
        if state.ai.cancel.lock().unwrap().is_some() {
            return Err("Pause the download first.".into());
        }
        set_download(&app, None);
    }
    let in_use = state.settings.lock().unwrap().model_path.as_deref() == Some(&file);
    let loaded = {
        let server = state.ai.server.lock().unwrap();
        server.as_ref().is_some_and(|r| r.model == file)
    };
    if in_use || loaded {
        // Windows can't delete the file while the engine has it open.
        let _loading = state.ai.loading.lock().await;
        state.ai.server.lock().unwrap().take();
    }
    for f in [download::part_file(&file), file.clone()] {
        match std::fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{} couldn't be removed: {e}", model.name));
            }
            _ => {}
        }
    }
    if in_use {
        let next = models::CATALOG
            .iter()
            .rev()
            .map(|m| state.paths.models.join(m.file))
            .find(|p| p.is_file());
        let status = if next.is_some() {
            ModelStatus::Asleep
        } else {
            ModelStatus::NotStarted
        };
        {
            let mut s = state.settings.lock().unwrap();
            s.model_path = next;
            state.save_settings(&s)?;
        }
        set_status(&app, status);
    }
    Ok(())
}

// --------------------------------------------------------------- pictures ---

/// The files the Images screen needs: a small model, and the part that lets it see.
const VISION: [CatalogModel; 2] = [models::SMALL, models::EYES];

/// Both files, if they are here.
fn vision_files(state: &AppState) -> Option<(PathBuf, PathBuf)> {
    let [model, eyes] = VISION.map(|m| state.paths.models.join(m.file));
    (model.is_file() && eyes.is_file()).then_some((model, eyes))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionStatus {
    ready: bool,
    total_bytes: u64,
    /// What is on the disk already.
    downloaded_bytes: u64,
    /// An earlier download stopped halfway.
    started: bool,
    /// Made for more memory than this computer has.
    low_memory: bool,
}

#[tauri::command]
pub async fn vision_status(state: State<'_, AppState>) -> CmdResult<VisionStatus> {
    let have = |m: &CatalogModel| {
        let file = state.paths.models.join(m.file);
        match file.is_file() {
            true => m.bytes,
            false => std::fs::metadata(download::part_file(&file)).map_or(0, |f| f.len()),
        }
    };
    let started =
        |m: &CatalogModel| download::part_file(&state.paths.models.join(m.file)).is_file();
    Ok(VisionStatus {
        ready: vision_files(&state).is_some(),
        total_bytes: VISION.iter().map(|m| m.bytes).sum(),
        downloaded_bytes: VISION.iter().map(have).sum(),
        started: VISION.iter().any(started),
        low_memory: hardware_of(&state).await.memory_gb + 1 < models::EYES.min_memory_gb,
    })
}

/// Gives the download slot back, whatever way the download ends.
struct Slot<'a>(&'a Ai);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.cancel.lock().unwrap().take();
    }
}

/// Downloads what the Images screen needs. Returns when it is done or paused, and
/// sends "vision-download" events on the way. Continues partial files.
#[tauri::command]
pub async fn start_vision_download(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let before = vision_status(state.clone()).await?;
    if before.ready {
        return Ok(());
    }
    let needed = before.total_bytes - before.downloaded_bytes + 1_000_000_000;
    let _ = std::fs::create_dir_all(&state.paths.models);
    if let Some(free) = hardware::free_space(&state.paths.models)
        && free < needed
    {
        return Err(format!(
            "This needs {} free, and the drive has {}.",
            crate::skills::human_bytes(needed),
            crate::skills::human_bytes(free)
        ));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = state.ai.cancel.lock().unwrap();
        if slot.is_some() {
            return Err("Another model is downloading. Wait for it, or pause it first.".into());
        }
        *slot = Some(cancel.clone());
    }
    let _slot = Slot(&state.ai);
    let mut done = 0;
    for model in VISION {
        let dest = state.paths.models.join(model.file);
        if !dest.is_file() {
            let app = app.clone();
            let outcome = download::download(&model, &dest, cancel.clone(), move |p| {
                let rate = p.seconds_left.filter(|s| *s > 0.0);
                let left = (p.total - p.downloaded) as f64;
                let all_left = (before.total_bytes - done - p.downloaded) as f64;
                let progress = Download {
                    id: model.id,
                    downloaded_bytes: done + p.downloaded,
                    total_bytes: before.total_bytes,
                    seconds_left: rate.map(|s| s * all_left / left.max(1.0)),
                    paused: false,
                    error: None,
                };
                let _ = app.emit("vision-download", progress);
            })
            .await?;
            if matches!(outcome, Outcome::Paused) {
                return Ok(());
            }
        }
        done += model.bytes;
    }
    Ok(())
}

#[tauri::command]
pub fn pause_vision_download(state: State<'_, AppState>) {
    state.ai.pause();
}

/// Removes the part that only the Images screen uses.
#[tauri::command]
pub async fn remove_vision(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let _loading = state.ai.loading.lock().await;
    let sees = {
        let server = state.ai.server.lock().unwrap();
        server.as_ref().is_some_and(|r| r.sees)
    };
    if sees {
        state.ai.server.lock().unwrap().take();
        show_unloaded(&app);
    }
    let file = state.paths.models.join(models::EYES.file);
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("It couldn't be removed: {e}"))
        }
        _ => Ok(()),
    }
}
