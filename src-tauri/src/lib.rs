pub mod agent;
pub mod auth;
pub mod claude;
pub mod config;
pub mod config_api;
pub mod core;
pub mod knowledge;
pub mod mcp_server;
pub mod obsidian;
pub mod permissions;
pub mod providers;
pub mod secrets;
pub mod server;

use core::{ChatTurn, Core};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
async fn send_message(message: String, core: State<'_, Arc<Core>>) -> Result<String, String> {
    core.send_message(message).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_history(core: State<'_, Arc<Core>>) -> Result<Vec<ChatTurn>, String> {
    Ok(core.get_history().await)
}

/// `section` is `"llm"` or `"embedding"`. Reads straight from disk, independent of the
/// running `Core`/provider instances — see `config_api`'s module doc for why.
#[tauri::command]
async fn get_llm_config(section: String) -> Result<Option<config_api::PublicBackend>, String> {
    config_api::get_backend(&section).map_err(|e| e.to_string())
}

/// Takes effect on Loki's next restart, not live — no hot-swap in Phase 1.
#[tauri::command]
async fn save_llm_config(section: String, input: config_api::BackendInput) -> Result<(), String> {
    config_api::save_backend(&section, input).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load().expect(
        "Loki config missing or invalid. Copy config.example.toml to ~/.config/loki/config.toml and fill it in.",
    );

    let core = Arc::new(Core::new(cfg));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(core)
        .invoke_handler(tauri::generate_handler![send_message, get_history, get_llm_config, save_llm_config])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
