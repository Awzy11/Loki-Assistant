pub mod anthropic;
pub mod factory;
pub mod gemini;
pub mod ollama;
pub mod openai_compatible;
pub mod types;

pub use anthropic::AnthropicClient;
pub use gemini::GeminiClient;
pub use ollama::OllamaClient;
pub use openai_compatible::OpenAiCompatibleClient;
pub use types::{Message, ToolCall, ToolCallFunction, ToolDef, ToolFunctionDef};

use async_trait::async_trait;

/// A swappable chat backend — local (Ollama) or cloud (OpenAI-compatible, Anthropic).
///
/// `ClaudeClient` (see `crate::claude`) deliberately does NOT implement this trait. That's not
/// a convention to remember, it's a compile-time guarantee: the owner's personal Claude Code
/// subscription shell-out can never be selected from a BYOK provider list, because it doesn't
/// implement the trait BYOK providers implement. Keep it that way — don't "simplify" this later
/// by making ClaudeClient a generic LlmProvider impl.
#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn chat(&self, messages: &[Message], tools: &[ToolDef]) -> anyhow::Result<Message>;

    /// Does this provider send data off this machine? Every cloud-backed provider must
    /// return `true` — this is what the local-only escalation guard in `agent::run_turn`
    /// checks, both for `escalate_to_claude`-style tool escalation (Phase 0) and, generalized
    /// in Phase 1, for the primary chat call itself when a cloud provider is the daily driver.
    fn is_cloud(&self) -> bool;

    /// Short identifier for logging/debugging (e.g. "ollama", "anthropic").
    fn name(&self) -> &str;

    /// A cheaper/faster variant of `chat` for low-stakes, classification-shaped calls (today:
    /// auto-tagging in `knowledge::tags`) where deep reasoning isn't worth the latency.
    /// Default just delegates to `chat` — providers with no equivalent lever (OpenAI-compatible,
    /// Anthropic) get identical behavior to `chat`, unchanged. `OllamaClient` overrides this to
    /// disable qwen3's extended "thinking" step: measured at 67s vs. 0.9s for the same
    /// real-content prompt, with a comparably good answer either way — see its doc comment.
    async fn chat_low_effort(&self, messages: &[Message]) -> anyhow::Result<Message> {
        self.chat(messages, &[]).await
    }

    /// Embeds a piece of text into a vector, for the knowledge store. Not every provider
    /// supports this (Anthropic has no embeddings API) — the default returns a clear error
    /// rather than requiring every impl to write the same boilerplate.
    async fn embed(&self, _text: &str) -> anyhow::Result<Vec<f32>> {
        anyhow::bail!("{} does not support embeddings", self.name())
    }
}
