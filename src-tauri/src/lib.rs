mod agent;
mod config;
mod obsidian;
mod ollama;

use obsidian::ObsidianClient;
use ollama::{Message, OllamaClient};
use std::sync::Mutex;
use tauri::State;

pub struct AppState {
    ollama: OllamaClient,
    obsidian: ObsidianClient,
    history: Mutex<Vec<Message>>,
}

#[derive(serde::Serialize)]
struct ChatTurn {
    role: String,
    content: String,
}

#[tauri::command]
async fn send_message(message: String, state: State<'_, AppState>) -> Result<String, String> {
    let history = {
        let mut guard = state.history.lock().map_err(|e| e.to_string())?;
        guard.push(Message::user(message));
        guard.clone()
    };

    let (updated_history, reply) = agent::run_turn(&state.ollama, &state.obsidian, history)
        .await
        .map_err(|e| e.to_string())?;

    {
        let mut guard = state.history.lock().map_err(|e| e.to_string())?;
        *guard = updated_history;
    }

    Ok(reply)
}

#[tauri::command]
fn get_history(state: State<'_, AppState>) -> Result<Vec<ChatTurn>, String> {
    let guard = state.history.lock().map_err(|e| e.to_string())?;
    Ok(guard
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .filter(|m| !m.content.is_empty())
        .map(|m| ChatTurn { role: m.role.clone(), content: m.content.clone() })
        .collect())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load().expect(
        "Loki config missing or invalid. Copy config.example.toml to ~/.config/loki/config.toml and fill it in.",
    );

    let state = AppState {
        ollama: OllamaClient::new(cfg.ollama),
        obsidian: ObsidianClient::new(cfg.obsidian),
        history: Mutex::new(Vec::new()),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![send_message, get_history])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
