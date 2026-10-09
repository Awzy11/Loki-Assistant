use crate::config::ClaudeConfig;
use std::collections::HashSet;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

/// The exact set of tools a headless Routine Mode session is allowed to call, scoped to
/// Tier 0 (ambient read) and Tier 1 (free write) per the vault's CLAUDE.md AI Permission
/// Model — never Tier 2/3 tools like `obsidian_delete_file`. Enumerated explicitly rather
/// than wildcarded (`mcp__obsidian__*` would also grant delete) so a Tier change in
/// CLAUDE.md requires a deliberate, visible edit here too, not silent drift. `ToolSearch`
/// is included because the weather tool is deferred and BOD/EOD-style routines load it via
/// `ToolSearch` before first use (see `~/.claude/commands/bod.md`).
///
/// This list may need extending as more routines get exercised through Routine Mode — if a
/// routine needs a tool not on this list, it fails closed (blocked) rather than silently
/// reaching for something outside Tier 0/1. That's the intended behavior, not a bug to
/// work around by widening the list reflexively.
const TIER01_ALLOWED_TOOLS: &[&str] = &[
    "ToolSearch",
    // --- Obsidian — Tier 0 reads + Tier 1 writes (never delete_file, Tier 2) ---
    "mcp__obsidian__obsidian_list_files_in_vault",
    "mcp__obsidian__obsidian_list_files_in_dir",
    "mcp__obsidian__obsidian_get_file_contents",
    "mcp__obsidian__obsidian_batch_get_file_contents",
    "mcp__obsidian__obsidian_simple_search",
    "mcp__obsidian__obsidian_complex_search",
    "mcp__obsidian__obsidian_get_periodic_note",
    "mcp__obsidian__obsidian_get_recent_periodic_notes",
    "mcp__obsidian__obsidian_get_recent_changes",
    // Added since the original CLAUDE.md Tier 0 table was written — both pure reads.
    "mcp__obsidian__obsidian_get_frontmatter",
    "mcp__obsidian__obsidian_search_by_tag",
    "mcp__obsidian__obsidian_append_content",
    "mcp__obsidian__obsidian_patch_content",
    // Tier 1 full-note-rewrite tool — only reachable at all once the `uvx mcp-obsidian`
    // server (not the old Docker `mcp/obsidian` image) is registered; see CLAUDE.md's
    // Obsidian Vault Access section.
    "mcp__obsidian__obsidian_put_content",
    "mcp__openweather__weather",
    // Loki's own owned knowledge store (sqlite-vec embeddings), exposed to this shelled-out
    // Claude Code process via the `loki-mcp` stdio server (registered `-s user` on this
    // machine's Claude CLI, 2026-09-12) — semantic RAG over the vault *and* past conversation
    // logs (98 - Loki Conversations/), which obsidian_simple_search/complex_search can't do
    // (keyword/JsonLogic only, no embeddings). Read-only (`loki_query` bypasses the chat
    // loop, no side effects) — deliberately not `loki_chat` (would let this session recurse
    // into Loki's own chat loop) or `loki_ingest` (a write capability not needed here).
    "mcp__loki-mcp__loki_query",
    // --- Widened 2026-09-14: the rest of CLAUDE.md's Tier 0/1 table, previously left off
    // this allowlist entirely (Routine Mode had only ever gotten Obsidian + weather +
    // loki_query). Every tool name below was confirmed live and reachable on loki-host's
    // registered MCP servers before being added — names sometimes differ from what
    // CLAUDE.md's own tables say (e.g. Miniflux/GitHub/Mealie's tables predate tool
    // renames/additions on the actual running servers); the *names here* are ground truth,
    // not the prose tables. Tier 2 tools (create/delete/publish/merge/etc.) are still never
    // included — see each domain's Tier 2 row in CLAUDE.md for what's deliberately excluded.
    //
    // Miniflux — Tier 0 reads + Tier 1 (mark_entries_read, trivial even though irreversible).
    "mcp__miniflux__get_unread_entries",
    "mcp__miniflux__get_feeds",
    "mcp__miniflux__get_categories",
    "mcp__miniflux__get_entries_with_content",
    "mcp__miniflux__mark_entries_read",
    // Mealie — Tier 0 reads + Tier 1 writes (low-stakes, easily undone).
    "mcp__mealie__get_recipes",
    "mcp__mealie__get_recipe_concise",
    "mcp__mealie__get_recipe_detailed",
    "mcp__mealie__get_shopping_lists",
    "mcp__mealie__get_shopping_list",
    "mcp__mealie__get_shopping_list_items",
    "mcp__mealie__get_all_mealplans",
    "mcp__mealie__get_todays_mealplan",
    "mcp__mealie__get_tags",
    "mcp__mealie__get_categories",
    "mcp__mealie__create_shopping_list_item",
    "mcp__mealie__update_shopping_list_item",
    "mcp__mealie__create_mealplan",
    "mcp__mealie__update_recipe",
    // n8n — Tier 0 reads + Tier 1 (activate/deactivate *existing* flows only — never
    // create/update/delete_workflow, Tier 2).
    "mcp__n8n__list_workflows",
    "mcp__n8n__get_workflow",
    "mcp__n8n__list_executions",
    "mcp__n8n__get_execution",
    "mcp__n8n__activate_workflow",
    "mcp__n8n__deactivate_workflow",
    // Gumroad — Tier 0 reads + Tier 1 (update_product; CLAUDE.md scopes this to draft-state
    // edits only, which this allowlist can't itself enforce — never create_product, Tier 2).
    "mcp__gumroad__list_products",
    "mcp__gumroad__get_product",
    "mcp__gumroad__list_sales",
    "mcp__gumroad__update_product",
    // GitHub — Tier 0 reads only. Every write tool (create/update/delete/merge/push/comment/
    // review/assign) is Tier 2 and deliberately excluded.
    "mcp__github__get_file_contents",
    "mcp__github__list_issues",
    "mcp__github__list_pull_requests",
    "mcp__github__list_branches",
    "mcp__github__list_commits",
    "mcp__github__search_code",
    "mcp__github__search_issues",
    "mcp__github__search_pull_requests",
    "mcp__github__search_repositories",
    "mcp__github__search_users",
    "mcp__github__get_commit",
    "mcp__github__get_me",
    "mcp__github__list_releases",
    "mcp__github__get_release_by_tag",
    "mcp__github__get_label",
    "mcp__github__get_latest_release",
    "mcp__github__get_tag",
    "mcp__github__get_team_members",
    "mcp__github__get_teams",
    "mcp__github__issue_read",
    "mcp__github__list_issue_types",
    "mcp__github__list_tags",
    "mcp__github__pull_request_read",
    // Spotify — Tier 0 reads + Tier 1 (ambient playback control, no lasting effect). Playlist
    // mutation (addTracksToPlaylist, createPlaylist, saveOrRemoveAlbumForUser) is untiered in
    // CLAUDE.md, so deliberately left off rather than assumed Tier 1.
    "mcp__spotify__getNowPlaying",
    "mcp__spotify__searchSpotify",
    "mcp__spotify__getMyPlaylists",
    "mcp__spotify__getQueue",
    "mcp__spotify__getRecentlyPlayed",
    "mcp__spotify__getUsersSavedTracks",
    "mcp__spotify__getAvailableDevices",
    "mcp__spotify__checkUsersSavedAlbums",
    "mcp__spotify__getAlbums",
    "mcp__spotify__getAlbumTracks",
    "mcp__spotify__getPlaylistTracks",
    "mcp__spotify__playMusic",
    "mcp__spotify__pausePlayback",
    "mcp__spotify__resumePlayback",
    "mcp__spotify__skipToNext",
    "mcp__spotify__skipToPrevious",
    "mcp__spotify__setVolume",
    "mcp__spotify__adjustVolume",
    "mcp__spotify__addToQueue",
    // Samsung Health — Tier 0, all tools (data quality unreliable per CLAUDE.md — read
    // freely, trust cautiously).
    "mcp__samsung-health__get_health_summary",
    "mcp__samsung-health__get_recovery_trend",
    "mcp__samsung-health__get_today_health",
    "mcp__samsung-health__get_weekly_average",
    // Gutenberg, Airbnb, YouTube Transcript, Fetch — Tier 0, "all tools".
    "mcp__gutenberg__search_books",
    "mcp__gutenberg__search_books_by_subject",
    "mcp__gutenberg__get_book_info",
    "mcp__gutenberg__get_book_text",
    "mcp__airbnb__airbnb_search",
    "mcp__airbnb__airbnb_listing_details",
    "mcp__youtube-transcript__get_transcript",
    "mcp__youtube-transcript__get_timed_transcript",
    "mcp__youtube-transcript__get_video_info",
    "mcp__fetch__fetch",
];

/// Bridges Loki to the owner's own Claude Code subscription via the CLI, non-interactively.
/// Authenticates with whatever login session already exists on this machine (the owner's own
/// Claude Pro/Max account, via `claude /login`) — no API key involved, billed under the
/// subscription exactly like any other Claude Code session. This is the only practical way
/// to reach Claude from Loki's Rust core: the Claude Agent SDK that actually carries
/// subscription billing only ships as a Python/TypeScript library, so shelling out to the
/// CLI is the bridge rather than a second language runtime embedded in the app.
///
/// Two distinct call shapes:
/// - `ask()` — one-shot, no vault access, no session. "Answer this one hard question."
/// - `run_routine_turn()` — Routine Mode: a resumable, multi-turn session with real vault/MCP
///   tool access (scoped to `TIER01_ALLOWED_TOOLS`), running an actual `~/.claude/commands/`
///   file end to end. See `core.rs`'s `send_message_in_session` for the relay logic that
///   decides which one a given message uses.
pub struct ClaudeClient {
    config: ClaudeConfig,
}

impl ClaudeClient {
    pub fn new(config: ClaudeConfig) -> Self {
        Self { config }
    }

    /// Spawns `claude` with `args`, optionally in `cwd`, and returns trimmed stdout. Shared
    /// by `ask()` and `run_routine_turn()` — the only things that differ between them are the
    /// arguments and whether a working directory is set, not the process/timeout/error
    /// handling around the call.
    async fn spawn_and_capture(&self, args: &[String], cwd: Option<&str>) -> anyhow::Result<String> {
        let mut cmd = Command::new(&self.config.binary_path);
        cmd.args(args);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }

        let output = timeout(Duration::from_secs(self.config.timeout_secs), cmd.output())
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
            // The CLI reports subscription-limit notices on stdout, not stderr — include both so
            // `router::is_limit_error` can recognise them and fail over.
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            anyhow::bail!("claude CLI exited with {}: {} {}", output.status, stderr.trim(), stdout.trim());
        }

        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            anyhow::bail!("claude CLI returned no output");
        }
        Ok(text)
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
        let args = vec!["-p".to_string(), prompt.to_string(), "--output-format".to_string(), "text".to_string()];
        self.spawn_and_capture(&args, None).await
    }

    /// The set of routine names Loki will recognize as a Routine Mode trigger — the file
    /// stems under `~/.claude/commands/` (e.g. `bod`, `eod`, `bow`). Deliberately reads the
    /// real directory rather than hardcoding a list, so a new command the owner adds there works
    /// immediately with no Loki code change.
    pub fn list_available_commands(&self) -> anyhow::Result<HashSet<String>> {
        let dir = dirs::home_dir()
            .ok_or_else(|| anyhow::anyhow!("couldn't determine home directory"))?
            .join(".claude")
            .join("commands");
        let mut names = HashSet::new();
        for entry in std::fs::read_dir(&dir)
            .map_err(|e| anyhow::anyhow!("couldn't read {}: {e}", dir.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    names.insert(stem.to_lowercase());
                }
            }
        }
        Ok(names)
    }

    /// Runs one turn of a Routine Mode session — a real, resumable Claude Code conversation
    /// running an actual `~/.claude/commands/<name>.md` file, with scoped vault/MCP tool
    /// access (`TIER01_ALLOWED_TOOLS`). `is_new_session` picks `--session-id` (start) vs.
    /// `--resume` (continue) for `claude_session_id`; every reply on the same Loki
    /// conversation while Routine Mode is active should reuse the same id and pass `false`.
    ///
    /// Requires `config.routine_working_dir` — errors clearly if unset rather than running
    /// with an unpredictable cwd, since CLAUDE.md/command-file/MCP-config resolution depends
    /// on it (see the field's doc comment in `config.rs`).
    pub async fn run_routine_turn(
        &self,
        claude_session_id: &str,
        message: &str,
        is_new_session: bool,
    ) -> anyhow::Result<String> {
        let working_dir = self.config.routine_working_dir.as_deref().ok_or_else(|| {
            anyhow::anyhow!(
                "Routine Mode requires claude.routine_working_dir to be set in config.toml — \
                 point it at the vault-aware CLAUDE.md project directory (e.g. the directory \
                 containing ~/.claude/commands' matching project CLAUDE.md), so command files \
                 and MCP config resolve the same way they do in an interactive session."
            )
        })?;

        let mut args = vec!["-p".to_string(), message.to_string(), "--output-format".to_string(), "text".to_string()];
        if is_new_session {
            args.push("--session-id".to_string());
        } else {
            args.push("--resume".to_string());
        }
        args.push(claude_session_id.to_string());
        args.push("--permission-mode".to_string());
        args.push("acceptEdits".to_string());
        args.push("--allowedTools".to_string());
        args.push(TIER01_ALLOWED_TOOLS.join(" "));

        self.spawn_and_capture(&args, Some(working_dir)).await
    }
}
