pub mod agent;
pub mod auth;
pub mod claude;
pub mod config;
pub mod config_api;
pub mod conversation_log;
pub mod core;
pub mod knowledge;
pub mod local_context;
pub mod mcp_server;
pub mod obsidian;
pub mod permissions;
pub mod providers;
pub mod secrets;
pub mod server;

use core::{ChatTurn, Core};
use std::sync::Arc;
use tauri::State;

#[derive(serde::Serialize)]
struct SendMessageV1Response {
    session_id: String,
    reply: String,
    in_routine_mode: bool,
}

#[derive(serde::Serialize)]
struct GetHistoryV1Response {
    turns: Vec<ChatTurn>,
    in_routine_mode: bool,
}

/// Desktop-side equivalent of `server::v1_chat` (Routine Mode enabled) — but no bearer-token
/// auth involved, because Tauri IPC is already the trust boundary that auth exists to
/// establish for the HTTP surface. Same `Core::send_message_in_session(..., true)` call
/// either way; this just skips the HTTP/token plumbing that only makes sense across a
/// network boundary.
#[tauri::command]
async fn send_message_v1(
    session_id: Option<String>,
    message: String,
    core: State<'_, Arc<Core>>,
) -> Result<SendMessageV1Response, String> {
    let session_id = session_id.unwrap_or_else(|| core.new_session());
    let reply = core.send_message_in_session(&session_id, message, true).await.map_err(|e| e.to_string())?;
    let in_routine_mode = core.is_in_routine_mode(&session_id);
    Ok(SendMessageV1Response { session_id, reply, in_routine_mode })
}

#[tauri::command]
async fn get_history_v1(session_id: String, core: State<'_, Arc<Core>>) -> Result<GetHistoryV1Response, String> {
    let turns = core.get_history_in_session(&session_id).await;
    let in_routine_mode = core.is_in_routine_mode(&session_id);
    Ok(GetHistoryV1Response { turns, in_routine_mode })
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

#[tauri::command]
async fn get_claude_config() -> Result<config::ClaudeConfig, String> {
    config_api::get_claude_config().map_err(|e| e.to_string())
}

/// Takes effect on Loki's next restart, not live — same as `save_llm_config`.
#[tauri::command]
async fn save_claude_config(input: config::ClaudeConfig) -> Result<(), String> {
    config_api::save_claude_config(input).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load().expect(
        "Loki config missing or invalid. Copy config.example.toml to ~/.config/loki/config.toml and fill it in.",
    );

    let core = Arc::new(Core::new(cfg));
    core.spawn_knowledge_reconciliation();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(core)
        .invoke_handler(tauri::generate_handler![
            send_message_v1,
            get_history_v1,
            get_llm_config,
            save_llm_config,
            get_claude_config,
            save_claude_config
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
