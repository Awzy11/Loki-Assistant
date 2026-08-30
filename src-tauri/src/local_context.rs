//! Gives Loki's local-model chat (`agent::run_turn`) the same identity/memory grounding
//! Routine Mode already gets for free by relaying to a real `claude` CLI process running in
//! `routine_working_dir` — that process picks up the project's `CLAUDE.md` and Claude Code's
//! own auto-memory system automatically, as part of its own runtime. Local-model chat goes
//! through neither; this reads both once at startup and folds them into the system prompt
//! instead. Deliberately *not* a vault-wide semantic re-index (that would just duplicate
//! content Loki can already query live via `simple_search`/`semantic_search_vault`) — this is
//! specifically the small, fixed identity/memory grounding a real Claude Code session in this
//! project gets, nothing more.
//!
//! Read-once at startup, not hot-reloaded — matches this codebase's existing "restart to pick
//! up a config/identity change" convention. Best-effort throughout: a missing or unreadable
//! file just means an empty block, never a startup failure — `routine_working_dir` being unset
//! or wrong is Routine Mode's own problem to fail loudly on when a routine is actually
//! invoked; this is supplementary grounding for the local model, not a hard dependency.

use std::path::PathBuf;

/// Claude Code's own project-memory directory naming convention: the absolute working
/// directory with `/` replaced by `-`, prefixed with `-` (e.g. `/home/user/Desktop` ->
/// `-home-user-Desktop`). Undocumented/internal to Claude Code, not something Loki
/// controls — observed directly from this very project's own memory path
/// (`~/.claude/projects/-home-user-Desktop/memory/`). Fragile if that convention ever
/// changes, but this targets one fixed personal machine, not something meant to generalize.
fn memory_dir(routine_working_dir: &str) -> PathBuf {
    let slug = format!("-{}", routine_working_dir.trim_start_matches('/').replace('/', "-"));
    dirs::home_dir().unwrap_or_default().join(".claude/projects").join(slug).join("memory")
}

/// Builds the identity/memory block to append to the local-model system prompt. Empty string
/// if `routine_working_dir` isn't configured, or if neither file is readable — `agent::mod`'s
/// `system_prompt` just appends whatever this returns, so an empty block is a no-op there.
pub fn build(routine_working_dir: Option<&str>) -> String {
    let Some(dir) = routine_working_dir else { return String::new() };

    let claude_md = std::fs::read_to_string(PathBuf::from(dir).join("CLAUDE.md")).ok();
    let memory_index = std::fs::read_to_string(memory_dir(dir).join("MEMORY.md")).ok();

    let mut block = String::new();
    if let Some(content) = claude_md.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        block.push_str("\n\n--- Project instructions (CLAUDE.md) ---\n");
        block.push_str(content);
    }
    if let Some(content) = memory_index.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        block.push_str("\n\n--- Persistent memory index (auto-memory system) ---\n");
        block.push_str(content);
        block.push_str(
            "\n\nThis is the index only — individual memory files aren't loaded here. If a memory \
             file seems relevant and you'd need its full content, say so and ask the owner rather than \
             guessing at it.",
        );
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_dir_matches_claude_codes_own_slug_convention() {
        assert_eq!(
            memory_dir("/home/user/Desktop"),
            dirs::home_dir().unwrap().join(".claude/projects/-home-user-Desktop/memory")
        );
    }

    #[test]
    fn build_returns_empty_when_no_working_dir_configured() {
        assert_eq!(build(None), "");
    }

    #[test]
    fn build_returns_empty_when_working_dir_has_neither_file() {
        assert_eq!(build(Some("/nonexistent/path/for/this/test")), "");
    }
}
