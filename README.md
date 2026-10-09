# Loki

A local-first agent harness for the owner's Obsidian vault and Personal Scrum system — the desktop-first slice of a larger "commercialize agentic AI for non-technical users" product vision (see `Long-Term Vision.md` → Projects/Creative Work in the vault itself).

**Status:** v0 shipped as a working thin client (desktop app + standalone web app, same frontend/Rust core, two front doors — now three, see below). Now mid-migration to the v1 three-layer architecture — see `/home/user/.claude/plans/build-a-plan-first-happy-karp.md` for the full plan. **Phases 0 through 3 are code-complete** (trait-based core refactor, BYOK model layer, owned knowledge store, external API/integration layer, vault migration). **The vault importer has not been run against the real vault yet** — that's a deliberate stop: importing the owner's actual life-management system is a real action worth his own call, ideally against a copy first (see "Vault import" below). Phase 4 (PKMS import) and Phase 5 (PKMS live-connect) are still ahead and need the owner to name a concrete second system to target before there's anything specific to build.

**Branding (2026-08-30):** replaced the default Tauri/Vite scaffold icon and favicon with a real Loki mark — `assets/icon-source.svg` (a blocky amber "L" monogram with a blue spark accent, using the app's own existing palette), regenerated via `npx tauri icon assets/icon-source.svg` into `src-tauri/icons/` (only the 5 files `tauri.conf.json` actually references — `32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.icns`, `icon.ico` — plus `icon.png`/`64x64.png`; the speculative iOS/Android/Windows-Store assets that command also generates were removed, since nothing in this project targets those platforms yet) and `public/loki.svg` (web favicon, replacing `vite.svg`). Also added a small logomark next to the header `<h1>`, and hover-state transitions on buttons that had none before (nav, Settings save, Send).

**Desktop app is now a thin client (2026-08-30):** previously the Tauri desktop app ran its own embedded `Core` — a separate knowledge store, separate in-memory session state, and its own `[llm]`/`[obsidian]`/`[claude]` config, entirely independent of `loki-server`'s. That meant "one Loki" was actually N separate instances the moment the desktop app ran anywhere other than the exact same machine as `loki-server`. Corrected to match the explicit goal — "one unified information pool, not separate instances" — by removing the embedded `Core`/Tauri-IPC commands entirely and having the desktop app open a window pointed at a real `loki-server` URL instead (`config::DesktopConfig`, `[desktop] server_url` in `config.toml`, defaults to `127.0.0.1:8420`). Tauri only injects its IPC bridge into locally-bundled content by default, not a remote origin the window navigates to, so the existing web-client code in `transport.ts` (bearer-token `fetch`) just works unmodified in that window — no frontend changes needed beyond removing the now-dead-and-broken Tauri-IPC branches (`isTauri()` checks, `invoke(...)` calls) that would have errored if ever reached, since the Rust-side commands they called no longer exist. See `lib.rs::run`'s and `config::DesktopConfig`'s doc comments for the full mechanics. **Not yet visually verified** — this machine has no attached display to actually launch the Tauri window from; needs a real run on a GUI machine (dovetails with the still-open "Desktop app testing" backlog item).

## Daily-driver layer (2026-10-08)

Loki's transcript is the source of truth for a conversation; every backend is a view onto it.

- **Failover + handoff** (`router.rs`, `core.rs`). Turns go to Claude Code (`--resume`, which keeps its prompt cache) unless the pre-turn classifier or `/exit` keeps them local. If Claude is out of usage (the CLI's limit notice, 429/overload) Loki switches to `[llm]` then each `[[fallbacks]]` entry, with a 15-minute Claude cooldown (`LOKI_CLAUDE_COOLDOWN_SECS` overrides). Whatever Claude's session missed — turns another model answered, or the whole transcript after a lost session — is prepended to its next message as a handoff block (`router::build_catchup`), so nothing is transferred by hand. **Turns that stayed local for privacy are never handed to Claude or summarized**; they appear as a placeholder.
- **Streaming** (`events.rs`, `POST /api/v1/chat/stream`, SSE). Text deltas, tool calls and results, status, and Claude usage (`rate_limit_event`) stream as they happen; the UI shows tool cards, a usage chip and a Stop button. Closing the stream cancels the turn and kills the Claude process.
- **Approvals and device tools** (`bridge.rs`, `device.rs`, `bin/bridge_mcp.rs`). Tier-2 tools (`delete_file`, anything outside Claude's allowlist) ask Yes / Yes-always / No in the UI; no client, a timeout or "no" means it never runs. `device_*` tools (read/list/write/edit/run) act on the machine running the desktop app via the `device_call` Tauri command. For Claude turns, `loki-bridge-mcp` is passed with `--mcp-config` and backs `--permission-prompt-tool`; Claude's own file/shell tools are disallowed so nothing silently touches the server's disk. Desktop-side policy lives in `~/.config/loki/config.toml` `[desktop]` (writes on, **shell off by default**) and a fixed list of credential paths (`~/.ssh`, `~/.config/loki`, …) is always refused. "Always" rules are client-side; deletes can never be "always".
- **Sessions** (`session_store.rs`). Per-session JSON under `~/.local/share/loki/sessions/` keeps the Claude session id (so `--resume` survives a restart), the handoff cursor, title, private-turn indices and a rolling summary (built in the background by a *local* model once 24 turns pile up; skipped if only cloud models are configured). The UI has a conversation sidebar (`GET /api/v1/sessions`).

- **Loki-owned MCP client and tool policy (phase 1 of "Loki is the harness; models are only cognition").** `mcp_hub.rs` connects Loki itself to every MCP server (stdio and Streamable HTTP; imports `~/.claude.json` user servers, maps mcp-proxy `/sse` to `/mcp`; `[mcp]` in config.toml adds/disables servers and sets `pinned_tools`). The model sees the vault tools plus `search_tools` / `call_tool` rather than ~250 schemas. `tool_policy.rs` is the single allowlist/tier policy (also used by the delegated Claude path; extend with `[claude] extra_allowed_tools`): allow-listed = free, everything else asks. Gating, the content classifier, approvals and always-rules act on the *resolved* tool, so `call_tool` can't bypass Tier 2. Status: `GET /api/v1/mcp`.

- **Claude as an inference engine + engine picker (phase 2).** `providers/claude_cli.rs` runs Claude as a pure model inside Loki's loop: lean `claude -p` (no built-in tools, no MCP, no settings/CLAUDE.md), tool calls as a `<<TOOL_CALLS>>` JSON line with one repair retry, prose streamed live. It runs in a **resumed CLI session used only as a cache vehicle** — measured: stateless prompts re-pay the whole transcript every call (appended prefixes don't hit the server cache), roughly 2x the cost of resume; with the session, a follow-up turn writes ~58 new cache tokens, same as Claude Code's own loop. **CLI quirk fixed (2026-10-09):** by default the CLI sends first-party requests in an experimental wire format whose only cache breakpoint is a trailing system-role message that is re-rendered as a string on the next request, so a resumed session's history was re-written to the cache on every call. Found by capturing the real requests with a TLS-intercepting proxy; `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` (set on every inference call) restores incremental caching — a follow-up turn writes ~58 tokens, same as Claude Code's own loop. Loki sends only messages the session hasn't seen, checks a fingerprint, and replays into a fresh session on any divergence (other engine answered, history rewritten, session lost). `[claude] mode = delegated | inference` sets what `Auto` does (default `delegated`). The engine picker (`GET/POST /api/v1/engines`, composer dropdown) chooses per conversation or server-wide: `auto`, `claude-code`, `claude:<alias>`, `configured`, `fallback:N`, `ollama:<any model on the server>`. Explicit engines never silently fail over, and an explicit cloud engine still refuses messages the privacy classifier flags. Per-call token usage is logged (`claude usage (delegated|inference)`).

- **One copy of each MCP server.** loki-host runs the heavy servers once, as always-on `mcp-*` proxy services (Streamable HTTP at `127.0.0.1:<port>/mcp`). Loki's hub connects to those (explicit `[[mcp.servers]]` url entries; an imported `…/sse` URL is mapped to `…/mcp`), and the delegated Claude path now takes its server list from the hub (`McpHub::claude_servers`) instead of re-reading `~/.claude.json`. Servers with no proxy (obsidian, odin, osint, fabric, gumroad, samsung-health) stay stdio inside the hub. Measured on loki-host: Loki's own subprocess tree 19 → 7 processes (~760 → ~370 MB), MCP containers 25 → 13.

- **Same app everywhere (docs/PROTOCOL.md).** Surfaces are thin clients of one server: web (`loki.lan`), the installable PWA on Android (served over Tailscale HTTPS: `tailscale serve --https=8443` on loki-host → `https://loki-host.example-tailnet.ts.net:8443`), the Tauri desktop app, and the Omarchy sidebar (`sidebar/`, v2 = QML over `loki-cli`). A per-conversation event bus (`bus.rs`) lets every attached client see every turn live (`GET /api/v1/sessions/events`), answer approvals (first answer wins, others get `resolved`), and receive device requests only if they declared `device_fs`. `loki-cli` is the protocol as a command line; `loki-device` runs the `device_*` tools under the same policy as the desktop app. Sidebar staging: `~/.config/omarchy/plugins/user.loki-sidebar/use-v2.sh` / `use-v1.sh`.

- **Loki as a machine agent, local-first.** The server default engine is `ollama:local-model-1.5:9b`; Claude (`claude:*`, `claude-code`) and Agy (`agy:*`, incl. Gemini 3.1 Pro and Claude via Agy) are manual plus-ups from the engine picker. **Skills** (`skills.rs`): `~/.claude/skills/*/SKILL.md` indexed in the system prompt, loaded with `read_skill` (sync Omarchy's with `ops/sync-skills.sh`). **Remote commands** (`remote_run_command`): only `[remote] hosts`, every command approved (host + exact command shown), impossible calls rejected *before* prompting (`Tool::validate`), per-host `[remote.preludes]` give SSH sessions the desktop environment (so `hyprctl`/`omarchy-*` work). The laptop is reached with a dedicated key (`~/.ssh/loki_agent` on loki-host, `from=` loki-host only, no forwarding). **Agy** (`providers/agy_cli.rs`): headless `agy -p`, which auto-denies its own tools (verified), run from an empty scratch folder with Loki's tool protocol in the prompt; stateless, ~12k fixed prompt tokens, so a plus-up not a default.

Test harness (no real models or quota): `dev/e2e_failover.sh` (failover/handoff), `--sessions` (privacy exclusion, restart), `--serve` (stack for the UI), `--inference` (CLI session reuse, divergence + lost-session recovery, picker rules; run with `CLAUDE_MODE=inference PRIMARY_MODEL=good`), `--remote` (SSH tool, allow-list), `--agy`, `--multi` (phone + desktop on one conversation), `--cli` (a whole turn through loki-cli), `--mcp` (MCP discovery/call/approval via `dev/fake_mcp.py`), `--rules`, `--client "<msg>"` (SSE client that plays the desktop; `REAL_CLAUDE=1` uses the real CLI).

## Architecture

- **`src-tauri/`** — Rust core. Nothing that matters is Tauri-specific:
  - `providers/` — the swappable **model layer** (Phase 1). `LlmProvider` trait (`chat`, `is_cloud`, `name`, `embed`); `ollama.rs`, `openai_compatible.rs` (covers OpenAI + any wire-compatible endpoint), `anthropic.rs` (Anthropic's Messages API — genuinely different tool-calling wire format from OpenAI's) each implement it. `factory.rs` builds a provider from `config::LlmBackend`. `types.rs` holds the provider-agnostic `Message`/`ToolCall`/`ToolDef` vocabulary every provider adapts to/from.
  - `knowledge/` — the swappable **knowledge/context store** (Phase 2). `KnowledgeStore` trait (`query`/`ingest`/`delete`); `sqlite_store.rs` is the real, owned implementation — one SQLite file (`~/.local/share/loki/knowledge.db`) holding both relational metadata and vector search (via the `sqlite-vec` `vec0` virtual table, no external Chroma server). `chunking.rs` (fixed-size + overlap, Muninn's pattern) and `tags.rs` (best-effort LLM auto-tagging) are its two helpers.
  - `obsidian.rs` — client for the Obsidian Local REST API (same plugin/API Claude Code uses against this vault). Still the only way Loki reads/writes the vault — Phase 3 is what teaches the knowledge store to actually hold vault content, not this file changing.
  - `claude.rs` — bridge to the owner's own Claude Code subscription, shelled out non-interactively. Two shapes: `ask()` (one question, no vault access — "Escalating to Claude" below) and `run_routine_turn()` (a resumable, multi-turn session with real scoped vault/MCP access, running an actual `~/.claude/commands/*.md` file — "Routine Mode" below). Deliberately **not** a `LlmProvider` impl — see "BYOK model layer" below for why that separation is structural, not just a convention.
  - `secrets.rs` — ChaCha20-Poly1305 encryption at rest for BYOK API keys saved through the Settings UI (`~/.config/loki/secret.key`, `0600`). The hand-edited `config.toml` bootstrap path stays plaintext, same as it always was for the Obsidian key.
  - `config.rs` / `config_api.rs` — `config.rs` loads `~/.config/loki/config.toml`; `config_api.rs` backs the Settings UI's read/write of `[llm]`/`[embedding]`, encrypting API keys into a separate `llm.secrets.toml` rather than the plaintext bootstrap file.
  - `permissions.rs` — the `Tier` enum (Ambient / FreeWrite / ConfirmRequired / LocalOnly), mirroring the vault's CLAUDE.md AI Permission Model. See "Permission tiers" below.
  - `conversation_log.rs` — writes every conversation (ordinary chat and Routine Mode alike) to `98 - Loki Conversations/` as a real vault note, then re-ingests it into the knowledge store. Replaced the old direct-to-SQLite `chat_message` logging. See "Conversation log" below.
  - `agent/mod.rs` — the tool-calling loop, now provider- and store-agnostic (`&dyn LlmProvider`, not a concrete Ollama client). Also owns the context-budget logic (Phase 2): only the most recent messages go to the model verbatim, older content is replaced by a retrieved-and-labeled summary from the knowledge store.
  - `agent/tools.rs` — the `Tool` trait + `ToolRegistry` (Phase 0). Adding a tool is one `impl Tool` + one registry line, not the three-file hand-edit v0 required. Fail-closed by construction: a tool name the registry doesn't recognize defaults to `Tier::LocalOnly`.
  - `core.rs` — `Core`, the transport-agnostic shared state. Holds `Arc<dyn LlmProvider>` and `Arc<dyn KnowledgeStore>` rather than concrete clients. Also does write-through chat logging: every user/assistant turn gets embedded into the knowledge store via a fire-and-forget `tokio::spawn`, never blocking the reply.
  - `lib.rs` — the **desktop front door**. As of 2026-08-30, a thin native shell only — no embedded `Core`, no Tauri commands, no local knowledge store or Ollama/Obsidian/Claude config. It reads `[desktop] server_url` (`config::DesktopConfig`, best-effort, defaults to `127.0.0.1:8420`) and opens a window pointed at a real `loki-server` instance's URL — "one unified information pool, not separate instances" per device, not a separate embedded `Core` per machine the way it worked before this date.
  - `server.rs` + `bin/server.rs` — the **web front door**: an axum HTTP server (`loki-server` binary) exposing `GET|POST /api/config/:section` and the versioned `/api/v1/chat|query|ingest|history` — every route behind bearer-token auth (`auth.rs`). Also serves the built frontend (`dist/`) as static files with an SPA fallback. (There used to also be an unauthenticated `POST /api/message`/`GET /api/history` pair from before sessions existed — removed 2026-08-30 once the frontend stopped calling it and it had no remaining justification for staying open; see "Known gaps" below.)
  - `mcp_server.rs` + `bin/mcp_server.rs` — the **MCP front door** (Phase 2.5): `loki-mcp`, a stdio MCP server (via the `rmcp` SDK) exposing `loki_chat`/`loki_query`/`loki_ingest` as MCP tools, for Claude Code, n8n, or any other MCP client — the same pattern as every other MCP server in the owner's stack. Calls the exact same `Core` methods the REST `/api/v1/*` handlers do.
  - `auth.rs` — bearer-token middleware for every HTTP route (`/api/config/*`, `/api/v1/*`). A single shared token, auto-generated at `~/.config/loki/api_token` (`0600`) on first use.
- **`src/`** — React frontend. `transport.ts` picks the right transport at runtime via Tauri's `isTauri()` check. `App.tsx` now has a Chat/Settings nav toggle; `Settings.tsx` is the new BYOK provider config screen (vendor dropdown, conditional fields, masked API key). Turn content renders as real markdown (`react-markdown` + `remark-gfm`, both roles — not just Loki's replies) rather than literal `**bold**`-style text; `.loki-turn` dropped its old `white-space: pre-wrap` in favor of letting rendered block elements (`p`, `li`, ...) provide their own spacing.

## BYOK model layer (Phase 1)

Any LLM, local or cloud, configured per-section in `config.toml`'s `[llm]` (chat) and `[embedding]` (defaults to `[llm]` if omitted) — see `config.example.toml` for all three vendor shapes. Switching providers is a config change + restart, no hot-swap yet.

**`crate::claude::ClaudeClient` is structurally excluded from this system, not just conventionally kept separate.** It doesn't implement `LlmProvider` and never appears in the `LlmBackend` config enum — a compile-time guarantee that the owner's personal Claude Code subscription shell-out can never be selected as a BYOK provider, even by accident. `providers::anthropic::AnthropicClient` is the real BYOK path to Claude models — a genuine HTTP client against Anthropic's Messages API using the user's own API key, a completely different code path and auth model from `claude.rs`.

**The local-only guard generalizes with BYOK.** Phase 0's guard only blocked the `escalate_to_claude` tool call from firing after local-only content was touched. Once the *primary chat model itself* can be cloud-backed, that's not enough — `agent::run_turn` now also refuses to send the next `llm.chat()` call if any `LocalOnly`-tiered tool fired earlier in the turn and the configured provider `is_cloud()`. Unlike the escalation case, there's no separate local fallback here (the cloud model *is* the daily driver), so the turn stops and says why instead of silently forwarding local-only content off-machine.

## Owned knowledge store (Phase 2)

One SQLite file (`~/.local/share/loki/knowledge.db`), `sqlite-vec`'s `vec0` virtual table for embeddings, a `knowledge_items` table for metadata — no external Chroma server, no second embedded engine. Same schema handles both vault notes and chat messages (`source_type` distinguishes them), which is the actual generalization relative to the two reference implementations this was designed against (Muninn: notes-shaped only, no chat; `vault-search-mcp`: thinner still, no tags/timestamps at all).

**Conversations live in the vault, not a hidden side-store (2026-08-30 migration).** Every turn used to be written straight into `knowledge.db` as a `chat_message`-typed row, invisible outside the app and scoped to one session (`agent::run_turn`'s context-window retrieval couldn't see other conversations). That's gone — see "Conversation log" below. `knowledge.db` is now purely a **derived search index** over the vault (same role it already had for ordinary notes), not a second source of truth for what was said. Old `chat_message` rows from before the migration are still sitting in the database, inert — not deleted, not migrated, just unused going forward (a deliberate "start fresh" call, not an oversight).

**Context-budget management.** `agent::run_turn` no longer sends the full conversation history to the model every round. The most recent 12 messages go verbatim; anything older is replaced by up to 5 retrieved, labeled excerpts from the knowledge store, scoped to the current session (`QueryFilter.session_id`) — this still works unchanged post-migration because `conversation_log`'s vault-note ingest sets `session_id` on the `IngestDoc` explicitly, same field the old `chat_message` rows used. Simple first cut, not re-ranked or tuned — the point was proving the mechanism, not optimizing it yet.

**Known limitation:** the vector table's dimension is fixed at first ingest (`vec0(embedding float[N])`) and recorded in a `knowledge_meta` row. Switching `[embedding]` to a model with a different output dimension after that point is a clear ingest error, not silent corruption — delete `knowledge.db` and re-ingest if you change embedding models.

**Vault content**: populated by Phase 3's importer (see "Vault import" below) plus incremental re-sync on every `read_file`/`append_content` — and, as of the conversation-log migration, on every conversation turn too, the same way.

## Conversation log

Every conversation (ordinary local-model chat and Routine Mode alike) is written to `98 - Loki Conversations/` as a real vault note — `YYYY-MM-DD - <full session_id>.md`, one file per session, appended to as the conversation continues. This replaced direct-to-SQLite `chat_message` logging (see above) specifically so **cross-conversation recall works**: any Loki session's existing tools already search the whole vault, not just the current session, so putting conversations there gets that for free — no change needed to how `semantic_search_vault`/`query_knowledge` work, just a different, visible place for the content to live.

**Frontmatter**: `tags: [loki-conversation]`, `session_id`, `started` (the machine's real local time, DST-aware — shelled out to the system `date` command rather than hardcoding a zone or adding a date/time crate; confirmed correct on this deployment, `America/New_York`, including the right EDT/EST label), and `routine: <name>` when the session started with a Routine Mode command (e.g. `routine: bod`) — set once, from what triggered the session, not retroactively added if a routine starts partway through an otherwise-ordinary conversation. The filename's date is local too, for the same reason — computed with the same `date` shell-out, not the UTC-based fallback math (`civil_from_days`) that only kicks in if the subprocess call ever fails.

**Both turns of an exchange are appended in one `append_content` call**, not two independent ones — the old logging fired two separate fire-and-forget writes (user, then assistant), which could race and land out of order; that's a bigger problem for a human-readable transcript than it ever was for a search index, so this migration fixed it along the way. After appending, the note's full current content is re-ingested via the same incremental-reingest path (`knowledge::import::vault::ingest_note_content`) `agent::tools`'s `ReadFile`/`AppendContent` already use for ordinary vault writes — just with `session_id` set, which that path otherwise leaves `None`.

**The full session_id is the filename, not a truncated suffix** — found the hard way in testing: an earlier version used "everything after the last hyphen," which collided for `/api/v1/chat`'s caller-supplied session_ids (e.g. `"my-test-1"` and `"other-1"` both truncate to `1.md`). Regression-tested (`conversation_log::tests`).

**Not backfilled**: conversations logged before 2026-08-30 exist only as inert `chat_message` rows in `knowledge.db` (see above) — a deliberate choice, not a data-loss accident.

## External API / MCP (Phase 2.5)

Loki can now be a thing other apps and agents plug into, not just a standalone chat client — Core gained real per-session state (`sessions: HashMap<SessionId, SessionState>`, replacing the old single global conversation) specifically so external callers don't share or block the owner's own chat window.

**REST**, behind bearer-token auth (`Authorization: Bearer <token>`, token at `~/.config/loki/api_token`):
- `POST /api/v1/chat` — `{session_id?, message}` → `{session_id, reply}`. Omit `session_id` to start a new conversation.
- `POST /api/v1/query` — `{query, n?, session_id?}` → ranked knowledge-store results, no chat loop involved.
- `POST /api/v1/ingest` — `{title?, content, tags?, session_id?}` → push content directly into the knowledge store.
- `GET /api/v1/history?session_id=...`

**MCP** (`loki-mcp` binary, stdio transport): `loki_chat`, `loki_query`, `loki_ingest` — same semantics as the REST routes, same underlying `Core` methods. Register it as an MCP server the way any other stdio MCP server gets registered (e.g. wrapped by `mcp-proxy` to match the rest of `~/.docker/mcp/config.yaml`, or directly in a Claude Code MCP config pointing at the built `loki-mcp` binary).

**Known gap, called out honestly rather than quietly left in**: `/api/config/*` predates this auth layer (added in Phase 1) and was flagged then as riskier than the pre-existing routes since a write there redirects Loki's model traffic/API key. It's retrofitted behind the same bearer-token middleware now.

### Webhook (voice-note capture, 2026-08-30)

`POST /api/v1/webhook/voice-note` — `webhook_voice_note` shares `v1_chat`'s underlying turn logic (`chat_turn`, `{session_id?, message} -> {session_id, reply, in_routine_mode}`), so conversation logging to `98 - Loki Conversations/` is automatic — a voice note is processed exactly like any other chat turn, no special-cased vault-inbox path. Always starts a fresh session (a voice note has no `session_id` to resume).

**Body shape confirmed live against a real Pebble Index 01 request (2026-08-30), not assumed**: `multipart/form-data` with three fields — `transcription` (the actual text, becomes the chat message), `recordedAt` (unix ms), `client` (device name, e.g. `"ring"` — the Index 01 is a ring). Only `transcription` reaches the model; `recordedAt`/`client` are parsed and logged (`[loki-debug] voice-note webhook: client=... recordedAt=...`) but not otherwise used yet. Getting here took two wrong guesses worth recording: first assumed JSON (got a 415 — no `TraceLayer` existed yet to see it clearly, which is why one got added, see below), then assumed plain text (a naive `String` body extractor "worked" — 200 OK — but the raw multipart boundary markers landed in the message text and confused the model; the real note that got written to the vault is what revealed the actual format). Moral: a webhook client you don't control needs its *actual* wire format confirmed against a real request, not inferred from the first error code.

**Separate token**, not the main `api_token`: `~/.config/loki/webhook_token` (same auto-generate-on-first-use mechanics, own file, own middleware — `auth::require_webhook_token`). Deliberately distinct so a lost/compromised phone only costs revoking this one token (delete the file, restart `loki-server` to regenerate), not every other integration relying on the main one.

**Request tracing added (2026-08-30)**, specifically to debug this: `loki-server` had zero request-level logging before this — no way to distinguish "request never arrived" from "arrived and got rejected" purely from `journalctl`. `tower_http::trace::TraceLayer`, wrapped outermost (so it logs even requests the auth middleware rejects), explicit `Level::INFO` on both span and response (the crate's own defaults are `DEBUG`, silently invisible under this app's default `info` log level — found the hard way, first deploy produced zero output against a real test request). `RUST_LOG` env var overrides the default if finer control is ever needed.

**No live push/desktop notification on the reply yet** — deliberately deferred (2026-08-30): `loki-server` and the Tauri desktop app are separate processes with no live channel between them today, and there's no phone app yet to push *to* either. The reply lands in `98 - Loki Conversations/` and is retrievable via `/api/v1/history` like any other session; check it next time you open Loki rather than expecting a push. Revisit once a notification channel (Telegram bot was the leading candidate discussed, given it's already named in the vault's own CLAUDE.md permission tiers) or a real phone app exists.

## Vault import (Phase 3)

`knowledge::import::vault::import_vault` walks the whole vault via the existing
`ObsidianClient` (no second vault-reading path) and ingests every note as
`source_type: "vault_note"`, idempotent by path — frontmatter tags (both `tags: [a, b]` and
block-list `tags:\n  - a` forms) and a title are extracted rather than discarded, fixing
`vault-search-mcp`'s documented gap. `99 - Archive/` **is included**, not skipped (an earlier
version matched vault-search-mcp's own convention of excluding it, but archived notes are
still real knowledge — closed-out projects, completed backlog items — worth being able to
search, not something to silently drop just because the vault's own workflow moved it out of
active status). Writes still go through the real vault files — Obsidian stays the source of
truth for note *content*; only read/search now goes through the owned knowledge store.

**Validated against a real copy of the vault, 2026-08-24**: 615 notes (excluding the archive,
before the include-archive change above) then all 1035 with the archive included, 0 failures
either way, ~7 minutes for the smaller run. Two real bugs were found and fixed in the
process, not just exercised: auto-tagging via the full reasoning model took 67s/note on real
content (fixed with a `think: false` fast path used only for tagging, not the main
conversational chat); and `ObsidianClient` never percent-encoded path segments, so filenames
containing `;` broke URL construction client-side before the request was even sent (fixed
with a proper per-segment `encode_path` helper — this would have hit the real Obsidian REST
API identically, not a mock-server artifact).

**Not wired up to run automatically anywhere** — no CLI flag, no startup hook, nothing calls
it yet. That's deliberate: running it is a real action against the owner's actual vault, not a
build step. **Recommended first run: against a copy of the vault, not the live one**, per the
migration plan's own verification step — spot-check note count roughly matches file count,
a known query (the README's own past example — "what have I written about my relationship
with Alex") returns results, and a note with a known tag is actually findable by it (wasn't
possible before this phase).

**Incremental re-sync, working today without running the importer at all**: `agent::tools`'s
`ReadFile` and `AppendContent` tools re-ingest whatever note they touch, fire-and-forget, via
`vault_import::ingest_note_content`. `AppendContent` re-fetches the note's full content first
(the tool's own `content` arg is only the appended fragment, not the whole note — ingesting
just that would silently drop everything ingested before it). This means notes Loki actually
reads or edits become searchable over time even before a full import ever runs — genuinely
useful on its own, not just a consolation prize while Phase 3's importer sits unexecuted.

## Escalating to Claude

Local-first doesn't mean local-only. Loki has one escape hatch: `escalate_to_claude`, a tool the model can call when a question needs better reasoning than it can reliably provide. It shells out to `claude -p "<prompt>"` — Claude Code's non-interactive mode — authenticated with whatever `claude` login session already exists on the machine running Loki. That's the owner's own Claude Pro/Max subscription; usage is billed the same as any other Claude Code session, no separate API key.

This is personal-use only, by design — the escalation path assumes the machine's `claude` login belongs to whoever's running Loki. It is **not** a BYOK story for other users; if Loki is ever handed to anyone else, their path to Claude is the real Anthropic BYOK provider (`providers/anthropic.rs`), not this one.

Mechanically: the Claude Agent SDK — the library that actually carries subscription billing — only ships for Python and TypeScript, and Loki's core is Rust. Shelling out to the CLI (`src-tauri/src/claude.rs`) sidesteps that without a second language runtime or a sidecar service. The escalated call gets **no vault access of its own** — the model is instructed to pass along whatever context it's already gathered, so Claude reasons over that directly rather than re-discovering it. Configurable via an optional `[claude]` section in `config.toml` (binary path, timeout) — omit it entirely and it defaults to `claude` on `PATH` with a 120s timeout.

**Not yet validated through Loki itself**: needs `claude` installed and logged in on whichever machine actually runs `loki-server` / the desktop app, and a real conversation where the model reaches for `escalate_to_claude` at the right moments.

## Routine Mode

the owner's periodic Personal Scrum routines (`/bod`, `/eod`, `/bow`, `/eow`, `/bom`, `/boq`, `/journal`, `/haid`, etc.) already exist as real Claude Code commands (`~/.claude/commands/*.md`) — rich, multi-turn workflows needing real back-and-forth (BOD alone asks for morning weight/SAVERS/capacity, MIT confirmation, and Focus Window placement decisions across separate steps), a weather MCP tool Loki doesn't have, and precise vault-patch conventions. `escalate_to_claude`'s one-shot, no-vault-access shape can't run these — so rather than reimplementing each routine against the local model, Loki **relays**: it hands the whole conversation to a real, resumable Claude Code CLI session running the actual command file, unmodified. This works uniformly for every command in `~/.claude/commands/`, with zero per-routine porting.

**Mechanics.** `ClaudeClient::run_routine_turn` spawns `claude -p "<message>" --session-id <uuid>` (starting) or `--resume <uuid>` (continuing), with `.current_dir(routine_working_dir)` so `CLAUDE.md`, command files, and MCP config resolve exactly as they do interactively. `Core::send_message_in_session` does the actual branching (see its doc comments): if a session isn't in Routine Mode and the message matches a name from `claude.list_available_commands()` (the real `~/.claude/commands/` directory, not a hardcoded list), it starts one; while active, every message on that session relays to the same Claude session until `/exit`; otherwise it's ordinary local-model chat, unchanged.

**Tool-call permissions**, not to be confused with conversational interactivity: the headless session runs with `--allowedTools` scoped to an explicit `TIER01_ALLOWED_TOOLS` list in `claude.rs` (Obsidian MCP read/search/append/patch + weather + `ToolSearch`) — Tier 0/1 only, per the vault's CLAUDE.md AI Permission Model, enumerated rather than wildcarded so it can't accidentally cover Tier 2 (`obsidian_delete_file`). A routine that ever needs something outside that list blocks rather than silently getting it, matching this codebase's fail-closed philosophy (`permissions.rs`). This has nothing to do with the routine's actual Q&A back-and-forth — that's the whole point of the `--resume` relay, and works exactly as it would in an interactive terminal regardless of the tool-call allowlist.

**Deliberately gated to bearer-token auth.** Routine Mode is a materially higher-trust surface than ordinary chat (real Claude Code session, real vault/MCP access), so it's reachable only through `/api/v1/chat` (`allow_routines: true`), enforced as an explicit parameter on `send_message_in_session`, not by convention. `loki-mcp`'s `loki_chat` stays `false` for now — a reasonable candidate to extend later, deliberately not assumed. (There used to also be an unauthenticated legacy chat path this was gated *against* — see "Architecture" above; it's gone now, not just excluded.)

**Reachable from Loki's own chat UI, not just curl.** `transport.ts`'s `isTauri()` branching (`sendMessageTauri`/`sendMessageWeb`) is now vestigial in practice — since the desktop app became a thin shell (2026-08-30) pointed at a remote `loki-server` with no IPC bridge injected into that remote origin, `isTauri()` evaluates `false` there too, same as a browser tab. Every real client (desktop, web) calls `/api/v1/chat`/`/api/v1/history` with a bearer token pasted once into Settings (`~/.config/loki/api_token`) and stored in `localStorage` — the Tauri-IPC code paths in `transport.ts` are dead code kept only in case a genuinely offline/local-only desktop mode is ever built again on purpose, not something currently reachable. Session id is also kept in `localStorage` so a reload doesn't orphan an in-progress routine (chat *history* now survives a `loki-server` restart too — see "Fixed" below). The chat UI shows an amber banner ("Routine mode active... type `/exit` to leave") whenever `in_routine_mode` comes back `true` on a response.

**Side-effect fix**: wiring the web Settings UI to send its bearer token also fixed a real pre-existing bug — `/api/config/*` has required auth since Phase 2.5, but the web frontend never sent a token, so BYOK config saves from the web deployment were silently 401ing before this. Confirmed via curl: 401 without a token, 200 with one.

**Fixed (2026-08-30)**: the routine-mode banner now restores correctly on page load. `/api/v1/history` (`v1_history`) and the Tauri `get_history_v1` command both now return `{ turns, in_routine_mode }` instead of a bare turn list — `Core::is_in_routine_mode` was already correct, it just wasn't being surfaced on the history read path or requested by the frontend's mount effect. Reloading mid-routine now shows the banner immediately, no extra reply needed.

Requires `claude.routine_working_dir` in `config.toml` — see `config.example.toml`. Errors clearly (not silently wrong-context) if unset when a routine is invoked.

### Permission tiers

Mirrors the vault's own CLAUDE.md AI Permission Model (Tier 3, "Local Only"): things like raw Firefly III transaction data, Gmail body content, or raw biometrics, once those get wired into Loki as tools. Every registered `Tool` (`agent/tools.rs`) declares its own `tier()`; `ToolRegistry::tier_of` is the single source of truth at runtime, falling back to `Tier::LocalOnly` for any name it doesn't recognize — fail-closed, tested (`permissions::tests`).

`agent::run_turn` tracks which `LocalOnly` tools were touched anywhere in the current turn and hard-refuses `escalate_to_claude` — and, as of Phase 1, any cloud-backed primary chat call — for the rest of that turn if any were. Enforced in code, checked before the call is ever made, not requested via the system prompt.

## Semantic search

Two search tools: `simple_search` is exact keyword matching (via Obsidian's own search API). `semantic_search_vault` is meaning-based, querying the owned knowledge store (see above) — currently chat-history-only; a full vault-wide semantic re-index was deliberately **not** built (see "Identity & memory grounding" below for why).

## Identity & memory grounding

Routine Mode (above) gets a real Claude Code session's identity and memory for free, just by relaying to `claude` running in `routine_working_dir` — that process loads the project's `CLAUDE.md` and Claude Code's own auto-memory system (`~/.claude/projects/<slug>/memory/`) automatically, as part of its own runtime. Local-model chat (`agent::run_turn`) went through neither and had none of that — just a hand-written static system prompt (`agent::SYSTEM_PROMPT_BASE`) describing Loki in the abstract, with no actual grounding in the owner's vault conventions or persistent memory.

`local_context.rs` closes that gap directly: reads `{routine_working_dir}/CLAUDE.md` and the memory system's `MEMORY.md` index (not the individual memory files — same as what a real session gets automatically without an explicit recall) once at startup, and appends both to the local-model system prompt. Read-once, not hot-reloaded, matching the rest of this codebase's config conventions. Best-effort: a missing/unreadable file degrades to an empty block, never a startup failure.

**Deliberately not a vault-wide RAG re-index.** The first attempt at "context parity" (2026-08-30) ran `import_production_vault` against the real vault — embedding all ~1069 notes into the knowledge store. Caught mid-run: this duplicates content the vault already holds and Loki can already query live (`simple_search` hits the Obsidian REST API on demand, no copy needed) — the actual ask was identity + memory + commands, not a second copy of everything. Aborted, the ~313 partial rows it wrote were cleaned up, and `local_context.rs` above is the corrected, much smaller fix. Commands were already solved (Routine Mode's `--resume` relay reads `~/.claude/commands/*.md` live, no duplication needed either).

Confirmed live: asked local-model chat (no Routine Mode) what vault folder daily notes live in (`CLAUDE.md`-sourced) and about the AuDHD diagnosis (memory-index-sourced) — both answered correctly.

## Setup

```bash
cp config.example.toml ~/.config/loki/config.toml
# edit in your real values — see config.example.toml for all three [llm] vendor shapes

npm install
```

### Desktop app

```bash
npm run tauri dev
```

Requires Rust (`rustup`) and, on Linux, `libwebkit2gtk-4.1-dev` + friends (see Tauri's Linux prerequisites).

### Web app (standalone deployment)

```bash
npm run build                              # builds src/ into dist/
cargo build --release --bin loki-server    # from src-tauri/
LOKI_PORT=8420 ./target/release/loki-server  # run from the project root, or set LOKI_STATIC_DIR
```

Then visit `http://<host>:8420/` from any browser on the network (or over Tailscale). Env vars: `LOKI_BIND` (default `0.0.0.0`), `LOKI_PORT` (default `8420`), `LOKI_STATIC_DIR` (default `dist`, relative to CWD). CORS is wide open (`Any`) — fine for a personal LAN/Tailscale deployment, explicitly not meant for a public-facing one yet. Every route requires a bearer token (`~/.config/loki/api_token`, see "External API / MCP" above) — including the chat UI itself, via a token pasted into Settings, on the web or the desktop app equally (the desktop app is a thin client of this same server as of 2026-08-30 — no more IPC-bypasses-auth path).

## Known gaps / next slices

- **The vault importer hasn't been run yet** (see "Vault import" above) — `semantic_search_vault` only has whatever the incremental re-sync has picked up (notes Loki has actually read/edited since Phase 3 landed) until the owner runs it, ideally against a copy first.
- **Phase 4 (PKMS import) / Phase 5 (PKMS live-connect)** — not started, and can't really be scoped further without the owner naming a concrete second system to target (the plan is deliberately narrow here — "whatever the owner's actual next system is," not speculative universal import machinery).
- **The REST half of Phase 2.5's surface is well-exercised now** (`curl`/token round trips against `/api/v1/*`, repeatedly, across multiple features) — but **`loki-mcp` itself has never been pointed at by a real MCP client**, only compiled and registered. Session busy-guard behavior also isn't covered by a test yet.
- **Fixed (2026-08-30): `[claude]` config now has a Settings UI.** `config_api::get_claude_config`/`save_claude_config` read/write the `[claude]` table directly (the vendor/api_key-shaped `get_backend`/`save_backend` used by `[llm]`/`[embedding]` doesn't fit plain fields like these), exposed via `GET|POST /api/config/claude`, with a small `ClaudeConfigForm` in Settings alongside the two `BackendForm`s. (Note: this endpoint config only matters for `loki-server` — the desktop app is a thin client with no `[claude]`/`[llm]`/`[obsidian]` config of its own since the thin-shell refactor later the same day.)
- The single-shared-token auth model doesn't scale past "the owner's own integrations" — fine for now, would need real per-caller tokens for anything wider.
- No delete capability (by design, for now — `ObsidianClient::delete_file` exists but isn't registered as an agent tool)
- No `patch_content` (targeted heading/frontmatter edits) — only whole-file append
- No confirmation-gating UI yet for anything above Tier 1 (append) — needs building before delete or any Tier 2-equivalent capability gets wired in
- No streaming — replies land all at once after the full tool-calling loop completes
- **Fixed (2026-08-30): display history now survives a restart.** `Core::ensure_session_seeded` reads a session's `98 - Loki Conversations/*.md` log back into `SessionState.history` the first time that session is looked up in a fresh process (`conversation_log::find_log_path_for_session` + `load_history_from_log`, an exact inverse of the writer's `frontmatter`/`turn_block` format, round-trip tested). Restores display history only, deliberately — live Routine Mode state (the separate Claude CLI session UUID used for `--resume`) still isn't persisted and a restart still drops it; that's a bigger, separate problem.
- **Fixed (2026-08-30): deleting a vault note no longer leaves a permanently orphaned knowledge-store row.** Deletion still happens entirely outside Loki's process (via the raw Obsidian MCP tool in an interactive Claude Code session — no delete tool is registered in Loki's own `ToolRegistry`, and Routine Mode's `TIER01_ALLOWED_TOOLS` explicitly excludes `obsidian_delete_file`), so there's still no event to hook. `knowledge::reconcile::reconcile_deleted_notes` instead sweeps periodically (once on startup, then every 6 hours — `Core::spawn_knowledge_reconciliation`): diffs `knowledge_items`' indexed vault paths against what's actually in the vault and removes rows (item + chunks, via the new `KnowledgeStore::delete_by_source`) for notes that are gone. Confirmed live.
- **Routine Mode confirmed working end-to-end live** (2026-08-30): `/bod` starts a real BOD conversation against the actual vault, `--resume` genuinely continues it, `/exit` returns to local-model chat, the legacy unauthenticated endpoint confirmed unable to trigger it, and the conversation-log migration's frontmatter/append-ordering/reingest all verified live too.
- `TIER01_ALLOWED_TOOLS` (in `claude.rs`) was enumerated from CLAUDE.md's documented Tier 0/1 Obsidian/weather tools, not verified against every routine's actual needs live — a routine that reaches for something outside that list will block; expect to extend the list as more commands get exercised through Routine Mode.
- `escalate_to_claude` confirmed working live (2026-08-29): real CLI invocation, correct output, the local model reaching for it appropriately when asked to.
- BYOK providers (`openai_compatible.rs`, `anthropic.rs`) are untested against real endpoints/keys — compiled and unit-testable-in-isolation only; the actual scenario matrix (real Ollama unchanged, real OpenAI-compatible round trip, real Anthropic round trip, the cloud-guard safety scenario) needs the owner's live infra to run
- No MCP resources/prompts exposed, only tools — `ServerHandler`'s other capabilities (resources, prompts, completions) are all still the `rmcp` defaults (unimplemented/empty), which is fine for the three tools Loki exposes today but worth knowing if a future MCP client expects more
