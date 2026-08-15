pub mod agent;
pub mod chroma;
pub mod claude;
pub mod config;
pub mod core;
pub mod obsidian;
pub mod ollama;
pub mod permissions;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load().expect(
        "Loki config missing or invalid. Copy config.example.toml to ~/.config/loki/config.toml and fill it in.",
    );

    let core = Arc::new(Core::new(cfg));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(core)
        .invoke_handler(tauri::generate_handler![send_message, get_history])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
