/// Mirrors the four-tier AI Permission Model defined in the vault's CLAUDE.md. Loki only
/// touches the Obsidian vault today, so only two tiers are actually in use below — this
/// module exists now, ahead of need, so that when Firefly III, Gmail, raw biometrics, or
/// any other Tier-3-shaped tool gets wired into Loki, tagging it `LocalOnly` here is the
/// only change required to keep its output out of `escalate_to_claude`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Tier 0 — pure reads, no side effects, non-sensitive.
    Ambient,
    /// Tier 1 — low-consequence or easily reversible writes.
    FreeWrite,
    /// Tier 2 — external effects or hard-to-reverse actions. Not used by any Loki tool yet —
    /// there's no confirmation-gating UI (see README "Known gaps").
    #[allow(dead_code)]
    ConfirmRequired,
    /// Tier 3 — sensitive data that must never reach a cloud model. Enforced in
    /// `agent::run_turn`: `escalate_to_claude` refuses outright if any tool tagged
    /// `LocalOnly` was called earlier in the same turn.
    LocalOnly,
}

/// The tier for every tool Loki registers. New tools must be added here explicitly —
/// unrecognized names default to `LocalOnly` (fail closed) rather than `Ambient`, so a
/// tool added to `agent.rs` and forgotten here blocks escalation instead of silently
/// allowing whatever it returns to leak to Claude.
pub fn tier_of(tool_name: &str) -> Tier {
    match tool_name {
        "list_files_in_vault" | "list_files_in_dir" | "read_file" | "simple_search"
        | "semantic_search_vault" => Tier::Ambient,
        "append_content" => Tier::FreeWrite,
        _ => Tier::LocalOnly,
    }
}
