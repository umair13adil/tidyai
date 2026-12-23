//! Commands for the Reports screen. The current state is kept here, so an
//! analysis carries on while the user looks at another screen.

use super::{
    Phase, Progress, Report, analyze,
    render::{self, Names},
};
use crate::{app::AppState, skills};
use serde::Serialize;
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ReportStatus {
    #[default]
    Idle,
    Running {
        folder_name: String,
        /// True once files are being compared to find copies.
        comparing: bool,
        files: u64,
        bytes: u64,
    },
    Ready {
        folder_name: String,
        path: PathBuf,
    },
    Failed {
        message: String,
    },
}

#[derive(Default)]
struct Inner {
    status: ReportStatus,
    /// Set to stop the analysis that is running. A new one gets a new flag.
    cancel: Arc<AtomicBool>,
    report: Option<Arc<Report>>,
    /// The folder the user last chose for a report in the system picker.
    picked: Option<PathBuf>,
    saved: Option<PathBuf>,
}

#[derive(Default)]
pub struct ReportState(Mutex<Inner>);

impl ReportState {
    fn report(&self) -> CmdResult<Arc<Report>> {
        self.0
            .lock()
            .unwrap()
            .report
            .clone()
            .ok_or_else(|| "There is no report yet.".into())
    }
}

/// Publish `status`, unless the analysis it belongs to was cancelled or replaced.
fn publish(app: &AppHandle, run: &Arc<AtomicBool>, status: ReportStatus, report: Option<Report>) {
    let state = app.state::<ReportState>();
    let mut inner = state.0.lock().unwrap();
    if !Arc::ptr_eq(&inner.cancel, run) || run.load(Ordering::Relaxed) {
        return;
    }
    inner.status = status.clone();
    if let Some(r) = report {
        inner.report = Some(Arc::new(r));
    }
    let _ = app.emit("report-status", status);
}

#[tauri::command]
pub fn report_status(state: State<'_, ReportState>) -> ReportStatus {
    state.0.lock().unwrap().status.clone()
}

/// Ask for a folder. The system picker is opened here and not in the UI, so the
/// UI can't ask for a report on a folder the user didn't choose.
#[tauri::command]
pub async fn report_choose_folder(
    app: AppHandle,
    state: State<'_, ReportState>,
) -> CmdResult<Option<PathBuf>> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a folder to analyze")
            .blocking_pick_folder()
    })
    .await
    .map_err(err)?;
    let Some(folder) = picked else {
        return Ok(None);
    };
    let path = folder.into_path().map_err(err)?;
    state.0.lock().unwrap().picked = Some(path.clone());
    Ok(Some(path))
}

/// Start analyzing a folder. Results arrive as "report-status" events.
#[tauri::command]
pub fn report_start(
    app: AppHandle,
    tidy: State<'_, AppState>,
    state: State<'_, ReportState>,
    path: PathBuf,
) -> CmdResult<()> {
    let run = Arc::new(AtomicBool::new(false));
    {
        let mut inner = state.0.lock().unwrap();
        if inner.picked.as_ref() != Some(&path) && !tidy.has_folder(&path) {
            return Err("Choose the folder first.".into());
        }
        inner.cancel.store(true, Ordering::Relaxed);
        inner.cancel = run.clone();
        inner.report = None;
        inner.saved = None;
    }
    let folder_name = skills::folder_name(&path);
    let running = move |p: Progress| ReportStatus::Running {
        folder_name: folder_name.clone(),
        comparing: p.phase == Phase::Comparing,
        files: p.files,
        bytes: p.bytes,
    };
    let start = Progress {
        phase: Phase::Scanning,
        files: 0,
        bytes: 0,
    };
    publish(&app, &run, running(start), None);

    tauri::async_runtime::spawn_blocking(move || {
        let mut last = Instant::now();
        let mut phase = Phase::Scanning;
        let result = analyze(&path, &run, |p| {
            if p.phase != phase || last.elapsed() >= Duration::from_millis(200) {
                (last, phase) = (Instant::now(), p.phase);
                publish(&app, &run, running(p), None);
            }
        });
        match result {
            Ok(report) => {
                let status = ReportStatus::Ready {
                    folder_name: report.folder_name.clone(),
                    path,
                };
                publish(&app, &run, status, Some(report));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => {
                let message = format!("TidyAI can't read {}: {e}", path.display());
                publish(&app, &run, ReportStatus::Failed { message }, None);
            }
        }
    });
    Ok(())
}

/// Stop a running analysis, or close the report that is showing.
#[tauri::command]
pub fn report_close(app: AppHandle, state: State<'_, ReportState>) {
    let mut inner = state.0.lock().unwrap();
    inner.cancel.store(true, Ordering::Relaxed);
    inner.report = None;
    inner.saved = None;
    inner.status = ReportStatus::Idle;
    let _ = app.emit("report-status", ReportStatus::Idle);
}

#[derive(Serialize)]
pub struct Rendered {
    /// Exactly what [`report_save`] writes.
    html: String,
    text: String,
}

fn names(show: bool) -> Names {
    if show { Names::Shown } else { Names::Hidden }
}

#[tauri::command]
pub fn report_render(state: State<'_, ReportState>, show_names: bool) -> CmdResult<Rendered> {
    let report = state.report()?;
    Ok(Rendered {
        html: render::html(&report, names(show_names)),
        text: render::text(&report, names(show_names)),
    })
}

/// Ask where to save the report and write it. Returns the file name, or None if
/// the user cancels.
#[tauri::command]
pub async fn report_save(
    app: AppHandle,
    state: State<'_, ReportState>,
    show_names: bool,
) -> CmdResult<Option<String>> {
    let report = state.report()?;
    let names = names(show_names);
    let saved = tauri::async_runtime::spawn_blocking(move || -> CmdResult<Option<PathBuf>> {
        let mut dialog = app
            .dialog()
            .file()
            .set_title("Save the report")
            .set_file_name(render::file_name(&report, names))
            .add_filter("Web page", &["html"]);
        if let Ok(dir) = app.path().document_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(file) = dialog.blocking_save_file() else {
            return Ok(None);
        };
        let path = file.into_path().map_err(err)?;
        std::fs::write(&path, render::html(&report, names))
            .map_err(|e| format!("Couldn't save the report: {e}"))?;
        Ok(Some(path))
    })
    .await
    .map_err(err)??;
    Ok(saved.map(|path| {
        let name = skills::folder_name(&path);
        state.0.lock().unwrap().saved = Some(path);
        name
    }))
}

/// Show the saved report in the file manager, ready to attach or send.
#[tauri::command]
pub async fn report_reveal(state: State<'_, ReportState>) -> CmdResult<()> {
    let saved = state.0.lock().unwrap().saved.clone();
    let path = saved.ok_or("Save the report first.")?;
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(err)
}
