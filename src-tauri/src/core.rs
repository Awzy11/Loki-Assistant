use crate::agent;
use crate::chroma::ChromaClient;
use crate::claude::ClaudeClient;
use crate::config::Config;
use crate::obsidian::ObsidianClient;
use crate::ollama::{Message, OllamaClient};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Mutex;

/// Shared application logic, transport-agnostic. Tauri's IPC commands and the
/// standalone web server both wrap this in an `Arc` and call the same methods —
/// one implementation, two front doors, so the desktop app and the web app behave
/// identically instead of drifting apart.
///
/// There is exactly one conversation, globally — no per-session isolation yet.
/// `busy` exists to make that limitation safe rather than silent: without it, two
/// overlapping `send_message` calls (e.g. a client that thinks its first request
/// failed and retries while the server is still actually working on it — this
/// happened for real 2026-08-07, confirmed via trace logs) would race on the same
/// `history` and interleave one conversation into two, silently corrupting both.
pub struct Core {
    ollama: OllamaClient,
    obsidian: ObsidianClient,
    chroma: ChromaClient,
    claude: ClaudeClient,
    history: Mutex<Vec<Message>>,
    busy: AtomicBool,
}

/// Releases the busy flag when dropped — including on early return via `?` or on
/// task cancellation (e.g. the client disconnects and axum drops the future), not
/// just on the happy path.
struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(serde::Serialize)]
pub struct ChatTurn {
    pub role: String,
    pub content: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SendMessageError {
    #[error(
        "Loki is still working on your previous message. Wait for it to finish before sending \
         another — there's only one conversation right now, no per-session isolation yet, so \
         overlapping requests would corrupt each other's history rather than queue politely."
    )]
    Busy,
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl Core {
    pub fn new(config: Config) -> Self {
        let chroma = ChromaClient::new(config.ollama.clone(), config.chroma);
        Self {
            ollama: OllamaClient::new(config.ollama),
            obsidian: ObsidianClient::new(config.obsidian),
            chroma,
            claude: ClaudeClient::new(config.claude),
            history: Mutex::new(Vec::new()),
            busy: AtomicBool::new(false),
        }
    }

    pub async fn send_message(&self, message: String) -> Result<String, SendMessageError> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(SendMessageError::Busy);
        }
        let _release = BusyGuard(&self.busy);

        let history = {
            let mut guard = self.history.lock().await;
            guard.push(Message::user(message));
            guard.clone()
        };

        let (updated_history, reply) =
            agent::run_turn(&self.ollama, &self.obsidian, &self.chroma, &self.claude, history).await?;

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
