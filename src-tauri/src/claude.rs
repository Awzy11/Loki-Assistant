use crate::config::ClaudeConfig;
use crate::events::{emit, ChatEvent, EventSink};
use serde_json::Value;
use std::collections::HashSet;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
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
    // Odin (Exercise A / School country studies) and OSINT (subsea cables, IXPs, ASNs, satellites,
    // outages) — keyless, read-only lookups.
    "mcp__odin__*",
    "mcp__osint__*",
];

/// MCP server name `loki-bridge-mcp` is registered under for a turn.
const BRIDGE_SERVER: &str = "loki-bridge";

/// Claude Code's built-in file/shell tools. Headless on `loki-server`'s host they would touch
/// the server's disk; with the bridge on, Claude uses the `device_*` tools instead.
const DISALLOWED_BUILTINS: &[&str] = &["Bash", "Read", "Write", "Edit", "MultiEdit", "Glob", "Grep", "NotebookEdit"];

const BRIDGE_SYSTEM_PROMPT: &str = "You are running inside Loki, the owner's personal agent app. You do not have Claude \
Code's built-in file or shell tools. To act on the owner's computer use the device_* tools: device_read_file, \
device_list_dir, device_write_file, device_edit_file, device_run_command. Reads run immediately; writes, edits and \
commands each ask the owner to approve in the Loki UI, so say briefly what you are about to do. The vault is reached \
through the Obsidian tools as usual.";

const BRIDGE_SYSTEM_PROMPT_SERVER_TOOLS: &str = "You are running inside Loki, the owner's personal agent app, on the Loki server (a Raspberry \
Pi). Your built-in Bash, Read, Write, Edit, Glob and Grep act on THAT server, and every call asks the owner to approve in \
the Loki UI, so say briefly what you are about to do and keep calls few. To act on the owner's own computer use the \
device_* tools instead: device_read_file, device_list_dir, device_write_file, device_edit_file, device_run_command \
(reads run immediately; writes, edits and commands ask him). The vault is reached through the Obsidian tools as usual.";

/// The user-scope MCP servers from `~/.claude.json` (what `claude mcp add -s user` writes).
fn user_mcp_servers() -> serde_json::Map<String, Value> {
    let Some(path) = dirs::home_dir().map(|h| h.join(".claude.json")) else { return Default::default() };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v["mcpServers"].as_object().cloned())
        .unwrap_or_default()
}

/// A per-turn MCP config file readable only by this user, deleted when the turn ends.
struct TempMcpConfig {
    path: std::path::PathBuf,
}

impl TempMcpConfig {
    fn write(value: &Value) -> anyhow::Result<Self> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let nonce: u64 = rand::random();
        let path = dir.join(format!("loki-mcp-{}-{nonce:x}.json", std::process::id()));
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        f.write_all(value.to_string().as_bytes())?;
        Ok(Self { path })
    }
}

impl Drop for TempMcpConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Identifies the Loki session a Claude turn belongs to, for the bridge helper.
pub struct BridgeSession<'a> {
    pub session_id: &'a str,
    pub token: &'a str,
}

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
        sink: Option<&EventSink>,
        bridge: Option<&BridgeSession<'_>>,
    ) -> anyhow::Result<String> {
        let working_dir = self.config.routine_working_dir.as_deref().ok_or_else(|| {
            anyhow::anyhow!(
                "Routine Mode requires claude.routine_working_dir to be set in config.toml — \
                 point it at the vault-aware CLAUDE.md project directory (e.g. the directory \
                 containing ~/.claude/commands' matching project CLAUDE.md), so command files \
                 and MCP config resolve the same way they do in an interactive session."
            )
        })?;

        // stream-json + --verbose + --include-partial-messages: one JSON object per line —
        // text deltas, tool_use / tool_result blocks, rate-limit info, and a final `result`.
        let mut args = vec![
            "-p".to_string(),
            message.to_string(),
            "--output-format".to_string(),
            "stream-json".to_string(),
            "--verbose".to_string(),
            "--include-partial-messages".to_string(),
        ];
        if is_new_session {
            args.push("--session-id".to_string());
        } else {
            args.push("--resume".to_string());
        }
        args.push(claude_session_id.to_string());
        args.push("--permission-mode".to_string());
        args.push("acceptEdits".to_string());
        let mut allowed: Vec<String> = TIER01_ALLOWED_TOOLS.iter().map(|t| t.to_string()).collect();
        allowed.extend(self.config.extra_allowed_tools.iter().cloned());
        // Loki owns this process's permissions: load NO settings files. Any of user, project
        // or local settings can carry allow rules (the vault working directory's
        // `.claude/settings.local.json` auto-allows delete and several Bash patterns) that
        // would silently bypass the approval gate — verified: `project,local` still honors
        // them, an empty list does not. MCP servers (`~/.claude.json`), CLAUDE.md and
        // `~/.claude/commands` still load.
        args.push("--setting-sources".to_string());
        args.push(String::new());

        // MCP servers: with no settings sources loaded the CLI no longer picks up the user-scope
        // servers in `~/.claude.json`, so Loki passes them explicitly — the server list is part
        // of what Loki owns. The bridge helper (approvals + device tools) is added when
        // configured and this turn has a client to ask (a streaming turn). Written to a 0600
        // temp file rather than argv so tokens in server env never show up in `ps`.
        let mut mcp_servers = user_mcp_servers();
        let bridge_on = matches!((self.config.bridge_binary.as_deref(), bridge), (Some(_), Some(_)));
        if let (Some(binary), Some(b)) = (self.config.bridge_binary.as_deref(), bridge) {
            mcp_servers.insert(
                BRIDGE_SERVER.to_string(),
                serde_json::json!({
                    "command": binary,
                    "env": { "LOKI_URL": self.config.bridge_url, "LOKI_TOKEN": b.token, "LOKI_SESSION_ID": b.session_id }
                }),
            );
        }
        let _mcp_file = if mcp_servers.is_empty() {
            None
        } else {
            let file = TempMcpConfig::write(&serde_json::json!({ "mcpServers": mcp_servers }))?;
            args.push("--mcp-config".to_string());
            args.push(file.path.display().to_string());
            Some(file)
        };
        if bridge_on {
            args.push("--permission-prompt-tool".to_string());
            args.push(format!("mcp__{BRIDGE_SERVER}__approve"));
            // `device_*` handle their own approval prompts server-side, so they can be
            // pre-allowed here without bypassing the gate. The CLI's own file/shell tools would
            // act on the server's disk, not the owner's computer, so they are removed outright.
            allowed.extend(crate::bridge::DEVICE_TOOLS.iter().map(|t| format!("mcp__{BRIDGE_SERVER}__{t}")));
            let server_tools = self.config.server_tools_with_approval;
            if !server_tools {
                args.push("--disallowedTools".to_string());
                args.push(DISALLOWED_BUILTINS.join(" "));
            }
            args.push("--append-system-prompt".to_string());
            args.push(if server_tools { BRIDGE_SYSTEM_PROMPT_SERVER_TOOLS } else { BRIDGE_SYSTEM_PROMPT }.to_string());
        }
        args.push("--allowedTools".to_string());
        args.push(allowed.join(" "));

        let mut cmd = Command::new(&self.config.binary_path);
        cmd.args(&args)
            .current_dir(working_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Dropping this future (client disconnected / Stop pressed) must not leave a
            // Claude process running tool calls in the background.
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| {
            anyhow::anyhow!(
                "couldn't run '{}': {e}. Is Claude Code installed and on PATH \
                 (or is claude.binary_path in config.toml pointing at the right binary)?",
                self.config.binary_path
            )
        })?;
        let stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        let stderr_task = tokio::spawn(async move {
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf).await;
            buf
        });

        // `timeout_secs` is an *idle* timeout here: a long tool-using turn that keeps
        // producing events is fine, a silent hang is not.
        let idle = Duration::from_secs(self.config.timeout_secs);
        let mut lines = BufReader::new(stdout).lines();
        let mut state = StreamState::default();
        loop {
            match timeout(idle, lines.next_line()).await {
                Err(_) => anyhow::bail!("claude CLI timed out after {}s of silence", self.config.timeout_secs),
                Ok(Err(e)) => anyhow::bail!("reading claude output failed: {e}"),
                Ok(Ok(None)) => break,
                Ok(Ok(Some(line))) => state.handle_line(&line, sink),
            }
        }
        let status = child.wait().await?;
        let stderr_text = stderr_task.await.unwrap_or_default();
        state.finish(status.success(), &stderr_text)
    }
}

/// Accumulates what a `stream-json` run tells us while forwarding live events.
#[derive(Default)]
struct StreamState {
    /// `result.result` of the final `result` event.
    final_text: Option<String>,
    /// Set when the run ended in an error `result`, or a rate-limit rejection was reported.
    error_text: Option<String>,
    /// Text seen via deltas, used only if the CLI never sent a `result`.
    streamed_text: String,
}

impl StreamState {
    fn handle_line(&mut self, line: &str, sink: Option<&EventSink>) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        match v.get("type").and_then(Value::as_str) {
            Some("stream_event") => {
                let delta = &v["event"]["delta"];
                if v["event"]["type"] == "content_block_delta" && delta["type"] == "text_delta" {
                    if let Some(t) = delta["text"].as_str() {
                        self.streamed_text.push_str(t);
                        emit(sink, ChatEvent::TextDelta { text: t.to_string() });
                    }
                }
            }
            Some("assistant") => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_use" {
                        emit(
                            sink,
                            ChatEvent::ToolStart {
                                id: block["id"].as_str().unwrap_or_default().to_string(),
                                name: block["name"].as_str().unwrap_or_default().to_string(),
                                input: block["input"].clone(),
                            },
                        );
                    }
                }
            }
            Some("user") => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_result" {
                        emit(
                            sink,
                            ChatEvent::ToolResult {
                                id: block["tool_use_id"].as_str().unwrap_or_default().to_string(),
                                content: tool_result_text(&block["content"]),
                                is_error: block["is_error"].as_bool().unwrap_or(false) || tool_result_text(&block["content"]).starts_with("error:"),
                            },
                        );
                    }
                }
            }
            Some("rate_limit_event") => {
                let info = v["rate_limit_info"].clone();
                if info["status"] == "rejected" {
                    self.error_text = Some(format!("Claude usage limit reached (rate limit rejected): {info}"));
                }
                emit(sink, ChatEvent::Usage { info });
            }
            Some("result") => {
                let text = v["result"].as_str().unwrap_or_default().to_string();
                if v["is_error"].as_bool().unwrap_or(false) {
                    self.error_text = Some(if text.is_empty() { v.to_string() } else { text });
                } else {
                    self.final_text = Some(text);
                }
            }
            _ => {}
        }
    }

    fn finish(self, exited_ok: bool, stderr: &str) -> anyhow::Result<String> {
        if let Some(e) = self.error_text {
            anyhow::bail!("claude CLI reported an error: {e}");
        }
        let text = self.final_text.unwrap_or(self.streamed_text);
        if !exited_ok && text.trim().is_empty() {
            anyhow::bail!("claude CLI failed: {}", stderr.trim());
        }
        let text = text.trim().to_string();
        if text.is_empty() {
            anyhow::bail!("claude CLI returned no output");
        }
        Ok(text)
    }
}

/// A tool_result's `content` is either a plain string or an array of `{type:"text", text}`.
fn tool_result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> (anyhow::Result<String>, Vec<ChatEvent>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut st = StreamState::default();
        for l in lines {
            st.handle_line(l, Some(&tx));
        }
        let res = st.finish(true, "");
        let mut evs = Vec::new();
        while let Ok(e) = rx.try_recv() {
            evs.push(e);
        }
        (res, evs)
    }

    #[test]
    fn parses_tool_use_text_and_result() {
        let (res, evs) = run(&[
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/a"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"1\thello"}]}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hel"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"lo"}}}"#,
            r#"{"type":"result","is_error":false,"result":"hello"}"#,
        ]);
        assert_eq!(res.unwrap(), "hello");
        assert!(matches!(&evs[0], ChatEvent::ToolStart { name, .. } if name == "Read"));
        assert!(matches!(&evs[1], ChatEvent::ToolResult { content, .. } if content == "1\thello"));
        assert!(matches!(&evs[3], ChatEvent::TextDelta { text } if text == "lo"));
    }

    #[test]
    fn error_result_becomes_limit_detectable_error() {
        let (res, _) = run(&[r#"{"type":"result","is_error":true,"result":"Claude AI usage limit reached|1760000000"}"#]);
        let msg = res.unwrap_err().to_string();
        assert!(crate::router::is_limit_error(&msg));
    }

    #[test]
    fn rejected_rate_limit_is_an_error() {
        let (res, _) = run(&[r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour"}}"#]);
        assert!(crate::router::is_limit_error(&res.unwrap_err().to_string()));
    }

    #[test]
    fn tool_result_array_content() {
        let v: Value = serde_json::from_str(r#"[{"type":"text","text":"a"},{"type":"text","text":"b"}]"#).unwrap();
        assert_eq!(tool_result_text(&v), "a\nb");
    }
}
