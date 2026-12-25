//! TidyAI core: Tauri setup and the commands the UI can call.

pub mod advice;
pub mod agent;
pub mod ai;
pub mod album;
pub mod app;
pub mod content;
pub mod disk_search;
pub mod download;
pub mod empty;
pub mod executor;
pub mod files;
pub mod hardware;
pub mod history;
pub mod journal;
pub mod llm;
mod made;
pub mod memory;
pub mod models;
pub mod naming;
pub mod pictures;
pub mod policy;
pub mod recent;
pub mod report;
pub mod saved;
pub mod scan;
pub mod settings;
pub mod skills;
pub mod tools;
pub mod videos;

use std::path::{Path, PathBuf};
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

/// TidyAI draws its window with WebView2. Windows 11 has it, but some Windows 10
/// PCs don't, and without this check the app would close with no explanation.
#[cfg(windows)]
fn webview_installed() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDOK, MB_ICONINFORMATION, MB_OKCANCEL, MessageBoxW,
    };
    if tauri::webview_version().is_ok() {
        return true;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let text = wide(
        "TidyAI needs Microsoft Edge WebView2, which isn't on this PC.\n\nChoose OK to open Microsoft's download page. Install it, then open TidyAI again.",
    );
    let title = wide("TidyAI");
    // SAFETY: both strings end in a zero and outlive the call.
    let choice = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OKCANCEL | MB_ICONINFORMATION,
        )
    };
    if choice == IDOK {
        let _ = tauri_plugin_opener::open_url(
            "https://developer.microsoft.com/microsoft-edge/webview2/consumer/",
            None::<&str>,
        );
    }
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    if !webview_installed() {
        return;
    }
    tauri::Builder::default()
        // Must come first. A second launch shows the window that is already open,
        // so two copies never change files at the same time.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            app::open_from_args(app, &args, Path::new(&cwd));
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
                memory: data.join("memory.json"),
                journal: data.join("journal"),
                scans: data.join("scans"),
                models: data.join("models"),
                logs: p.app_log_dir().unwrap_or_else(|_| data.join("logs")),
                home: p.home_dir()?,
                cache: p.cache_dir().ok(),
                other_apps: [p.data_dir().ok(), p.local_data_dir().ok()]
                    .into_iter()
                    .flatten()
                    .collect(),
                resources: p.resource_dir().ok(),
                standard_folders: [
                    p.home_dir(),
                    p.desktop_dir(),
                    p.document_dir(),
                    p.download_dir(),
                    p.picture_dir(),
                    p.video_dir(),
                    p.audio_dir(),
                    p.public_dir(),
                    p.template_dir(),
                ]
                .into_iter()
                .flatten()
                .collect(),
            };
            tauri_app.manage(app::AppState::new(paths));
            tauri_app.manage(report::commands::ReportState::default());
            tauri_app.manage(pictures::PictureState::default());
            tauri_app.manage(videos::VideoState::default());
            tauri_app.manage(made::Made::default());
            tauri_app.manage(album::Album::default());
            tauri_app.manage(files::FilesState::default());
            let args: Vec<String> = std::env::args_os()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            app::open_from_args(
                tauri_app.handle(),
                &args,
                &std::env::current_dir().unwrap_or_default(),
            );
            ai::watch_idle(tauri_app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            summarize_folder,
            check_plan,
            app::launch_info,
            pictures::moments_offered,
            pictures::moments_people,
            pictures::moments_find,
            pictures::moments_photos,
            made::made_begin,
            made::made_write,
            made::made_cancel,
            made::made_save,
            album::album_list,
            album::album_keep,
            album::album_made,
            album::album_moved,
            album::album_remove,
            album::album_read,
            ai::get_hardware,
            ai::get_model,
            ai::model_status,
            ai::detect_models,
            ai::auto_select_model,
            ai::use_model,
            ai::start_model_download,
            ai::pause_model_download,
            ai::model_library,
            ai::remove_model,
            ai::wake_model,
            ai::set_use_gpu,
            app::recent_requests,
            app::get_memory,
            app::set_memory_on,
            app::clear_memory,
            app::suggested_folders,
            app::add_folder,
            app::take_opened_folder,
            app::scan_folder,
            app::rescan_folder,
            files::list_files,
            files::set_file_view,
            app::suggestions,
            app::recommend,
            app::preview_suggestion,
            app::preview_request,
            app::restyle_names,
            app::record_view,
            app::apply_plan,
            app::stop_run,
            app::undo_run,
            app::run_changes,
            app::history,
            app::settings,
            app::remove_folder,
            app::set_history_days,
            app::clear_history,
            report::commands::report_status,
            report::commands::report_choose_folder,
            report::commands::report_start,
            report::commands::report_close,
            report::commands::report_render,
            report::commands::report_save,
            report::commands::report_reveal,
            app::open_notices,
            ai::vision_status,
            ai::start_vision_download,
            ai::pause_vision_download,
            ai::remove_vision,
            pictures::pictures_list,
            pictures::pictures_thumb,
            pictures::pictures_details,
            pictures::pictures_ask_one,
            pictures::pictures_find,
            pictures::pictures_understand,
            pictures::pictures_preview,
            pictures::pictures_seen,
            pictures::pictures_forget,
            videos::videos_list,
            videos::videos_size,
            videos::videos_read,
            videos::videos_look,
            videos::videos_find,
            videos::videos_seen,
            videos::videos_forget,
            videos::videos_preview,
        ])
        .build(tauri::generate_context!())
        .expect("error while building TidyAI")
        .run(|handle, event| {
            if let RunEvent::Exit = event {
                app::on_exit(handle);
            }
        });
}
