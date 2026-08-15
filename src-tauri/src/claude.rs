use crate::config::ClaudeConfig;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

/// Escalates a single self-contained question to Claude Code, run non-interactively via
/// `claude -p`. Authenticates with whatever login session already exists on this machine
/// (the owner's own Claude Pro/Max account, via `claude /login`) — no API key involved, billed
/// under the subscription exactly like any other Claude Code session. This is the only
/// practical way to reach Claude from Loki's Rust core: the Claude Agent SDK that actually
/// carries subscription billing only ships as a Python/TypeScript library, so shelling out
/// to the CLI is the bridge rather than a second language runtime embedded in the app.
pub struct ClaudeClient {
    config: ClaudeConfig,
}

impl ClaudeClient {
    pub fn new(config: ClaudeConfig) -> Self {
        Self { config }
    }

    /// Runs one headless Claude Code turn on `prompt` and returns its final text answer.
    /// The subprocess has no vault access of its own — the caller must pass along whatever
    /// context Loki's local model has already gathered, so Claude reasons over it directly
    /// rather than re-discovering it. Keeps this a pure "smarter reasoning for one question"
    /// bridge instead of a second, harder-to-audit vault-editing surface.
    pub async fn ask(&self, prompt: &str) -> anyhow::Result<String> {
        if prompt.trim().is_empty() {
            anyhow::bail!("escalate_to_claude called with an empty prompt");
        }

        let run = Command::new(&self.config.binary_path)
            .arg("-p")
            .arg(prompt)
            .arg("--output-format")
            .arg("text")
            .output();

        let output = timeout(Duration::from_secs(self.config.timeout_secs), run)
            .await
            .map_err(|_| {
                anyhow::anyhow!("claude CLI timed out after {}s", self.config.timeout_secs)
            })?
            .map_err(|e| {
                anyhow::anyhow!(
                    "couldn't run '{}': {e}. Is Claude Code installed and on PATH \
                     (or is claude.binary_path in config.toml pointing at the right binary)?",
                    self.config.binary_path
                )
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("claude CLI exited with {}: {}", output.status, stderr.trim());
        }

        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            anyhow::bail!("claude CLI returned no output");
        }
        Ok(text)
    }
}
