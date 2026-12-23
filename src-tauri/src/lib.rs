//! Tidy core: Tauri setup and the commands the UI can call.

pub mod agent;
pub mod app;
pub mod download;
pub mod executor;
pub mod history;
pub mod journal;
pub mod llm;
pub mod models;
pub mod policy;
pub mod settings;
pub mod skills;
pub mod tools;

use std::path::PathBuf;
use tauri::{Manager, RunEvent};

/// Summarize the top level of a folder the user picked.
#[tauri::command]
fn summarize_folder(path: String) -> Result<tools::FolderSummary, String> {
    tools::summarize(&PathBuf::from(path)).map_err(|e| e.to_string())
}

/// Validate a plan (as JSON from the model) against the allowed folders.
#[tauri::command]
fn check_plan(plan_json: String, allowed_roots: Vec<String>) -> Result<agent::Plan, String> {
    let plan = agent::Plan::from_json(&plan_json).map_err(|e| e.to_string())?;
    let policy = policy::Policy::new(allowed_roots.into_iter().map(PathBuf::from).collect());
    policy.check_plan(&plan).map_err(|e| e.to_string())?;
    Ok(plan)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must come first. A second launch shows the window that is already open,
        // so two copies never change files at the same time.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|tauri_app| {
            let p = tauri_app.path();
            // Models are large and undo history describes this computer, so neither
            // belongs in the Windows roaming profile.
            let data = p.app_local_data_dir()?;
            settings::move_old_data(&p.app_data_dir()?, &data);
            let paths = app::Paths {
                settings: data.join("settings.json"),
                journal: data.join("journal"),
                models: data.join("models"),
                logs: p.app_log_dir().unwrap_or_else(|_| data.join("logs")),
                home: p.home_dir()?,
                cache: p.cache_dir().ok(),
                resources: p.resource_dir().ok(),
            };
            tauri_app.manage(app::AppState::new(paths));
            app::on_launch(tauri_app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            summarize_folder,
            check_plan,
            app::launch_info,
            app::get_hardware,
            app::get_model,
            app::model_status,
            app::detect_models,
            app::use_model,
            app::start_model_download,
            app::pause_model_download,
            app::suggested_folders,
            app::add_folder,
            app::scan_folder,
            app::suggestions,
            app::preview_suggestion,
            app::preview_request,
            app::record_view,
            app::apply_plan,
            app::stop_run,
            app::undo_run,
            app::history,
            app::settings,
            app::remove_folder,
            app::set_history_days,
            app::clear_history,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Tidy")
        .run(|handle, event| {
            if let RunEvent::Exit = event {
                app::on_exit(handle);
            }
        });
}
