use crate::agent;
use crate::chroma::ChromaClient;
use crate::config::Config;
use crate::obsidian::ObsidianClient;
use crate::ollama::{Message, OllamaClient};
use tokio::sync::Mutex;

/// Shared application logic, transport-agnostic. Tauri's IPC commands and the
/// standalone web server both wrap this in an `Arc` and call the same methods —
/// one implementation, two front doors, so the desktop app and the web app behave
/// identically instead of drifting apart.
pub struct Core {
    ollama: OllamaClient,
    obsidian: ObsidianClient,
    chroma: ChromaClient,
    history: Mutex<Vec<Message>>,
}

#[derive(serde::Serialize)]
pub struct ChatTurn {
    pub role: String,
    pub content: String,
}

impl Core {
    pub fn new(config: Config) -> Self {
        let chroma = ChromaClient::new(config.ollama.clone(), config.chroma);
        Self {
            ollama: OllamaClient::new(config.ollama),
            obsidian: ObsidianClient::new(config.obsidian),
            chroma,
            history: Mutex::new(Vec::new()),
        }
    }

    pub async fn send_message(&self, message: String) -> anyhow::Result<String> {
        let history = {
            let mut guard = self.history.lock().await;
            guard.push(Message::user(message));
            guard.clone()
        };

        let (updated_history, reply) =
            agent::run_turn(&self.ollama, &self.obsidian, &self.chroma, history).await?;

        let mut guard = self.history.lock().await;
        *guard = updated_history;

        Ok(reply)
    }

    pub async fn get_history(&self) -> Vec<ChatTurn> {
        let guard = self.history.lock().await;
        guard
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .filter(|m| !m.content.is_empty())
            .map(|m| ChatTurn { role: m.role.clone(), content: m.content.clone() })
            .collect()
    }
}
