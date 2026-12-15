//! Tidy core: Tauri setup and the commands the UI can call.

pub mod agent;
pub mod executor;
pub mod journal;
pub mod llm;
pub mod policy;
pub mod tools;

use std::path::PathBuf;

/// Template command kept so the starter UI still works. Remove once the real UI lands.
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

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
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            summarize_folder,
            check_plan
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tidy");
}
