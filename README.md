# Loki

A local-first agent harness for the owner's Obsidian vault and Personal Scrum system — the desktop-first slice of a larger "commercialize agentic AI for non-technical users" product vision (see `Long-Term Vision.md` → Projects/Creative Work in the vault itself).

**v0 status:** a working thin client, available as both a desktop app and a standalone web app — same frontend, same Rust core, two front doors. Chat with a local model (via Ollama on the workstation) that can read, search, and append to the vault. No delete capability yet — deliberately not wired up. Not yet doing any of the actual Personal Scrum skill logic (BOD/EOD/BOW/EOW/bom/boq/etc.) — that's the next slice, once this foundation is proven.

## Architecture

- **`src-tauri/`** — Rust core. Nothing that matters is Tauri-specific:
  - `ollama.rs` — client for Ollama's `/api/chat`, including tool-calling
  - `obsidian.rs` — client for the Obsidian Local REST API (same plugin/API Claude Code uses against this vault)
  - `chroma.rs` — client for the vault's Chroma semantic-search index (same collection the `vault-search` MCP server on `loki-host` already queries for Hermes — see `/home/user/vault-search-mcp/server.py` for the reference implementation this was ported from)
  - `agent.rs` — the tool-calling loop: system prompt, tool definitions, execute-and-loop-until-final-answer
  - `config.rs` — loads `~/.config/loki/config.toml` (never committed — see Setup below)
  - `core.rs` — `Core`, the transport-agnostic shared state (Ollama client + Obsidian client + conversation history). Both front doors below wrap this in an `Arc` and call the same two methods — one implementation, not two that can drift apart.
  - `lib.rs` — the **desktop front door**: Tauri commands (`send_message`, `get_history`) that call `Core` directly, in-process, over Tauri's IPC.
  - `server.rs` + `bin/server.rs` — the **web front door**: an axum HTTP server (`loki-server` binary) exposing `POST /api/message` and `GET /api/history`, plus serving the built frontend (`dist/`) as static files with an SPA fallback. A genuine standalone deployment — one binary + one `dist/` folder, run it anywhere on the network.
- **`src/`** — React frontend, used unchanged by both front doors. `transport.ts` picks the right transport at runtime via Tauri's `isTauri()` check — `invoke()` inside the desktop app, `fetch()` against `/api/*` everywhere else. Everything above that file (the actual UI) doesn't know or care which one it's using.

## Why local-first (Ollama/workstation), not Claude API

Deliberate choice, made 2026-08-06: the sovereignty story matters more than v0 polish. Real tradeoff worth remembering — local open-weight models are meaningfully weaker than Claude at complex, multi-step tool orchestration. The agent loop and system prompt are written with that honestly in mind: keep tasks simple and let the model say when something's beyond it, rather than pretending it has Claude-level reliability.

**Target model:** `qwen3.6:35b-a3b` on `gpu-box` (the workstation AI Workstation 300, reachable via Tailscale). Confirmed working with native tool-calling as of 2026-08-06. One real perf note: Ollama unloads idle models after 5 minutes by default — a cold reload measured at ~46s against this model. The client sets `keep_alive: "30m"` on every request to avoid paying that penalty mid-conversation.

## Semantic search (Chroma)

Two search tools, deliberately different: `simple_search` is exact keyword matching (via Obsidian's own search). `semantic_search_vault` is meaning-based — embeds the query with `nomic-embed-text` (same Ollama instance as the chat model) and queries the vault's existing Chroma index, the same one the `vault-search` MCP server already serves to Hermes. The system prompt tells the model when to prefer each. Validated end-to-end 2026-08-07: confirmed via trace logging that the model correctly picks `semantic_search_vault` for conceptual queries ("what have I written about my relationship with Alex") and grounds its answer in real, relevant journal content — not just plausible-sounding output.

## Setup

```bash
cp config.example.toml ~/.config/loki/config.toml
# edit in your real Obsidian API key (same one used in ~/.docker/mcp/config.yaml)

npm install
```

### Desktop app

```bash
npm run tauri dev
```

Requires Rust (`rustup`) and, on Linux, `libwebkit2gtk-4.1-dev` + friends (see Tauri's Linux prerequisites) — both already installed on the Pi 500+ as of 2026-08-06.

### Web app (standalone deployment)

```bash
npm run build                              # builds src/ into dist/
cargo build --release --bin loki-server    # from src-tauri/
LOKI_PORT=8420 ./target/release/loki-server  # run from the project root, or set LOKI_STATIC_DIR
```

Then visit `http://<host>:8420/` from any browser on the network (or over Tailscale). Env vars: `LOKI_BIND` (default `0.0.0.0`), `LOKI_PORT` (default `8420`), `LOKI_STATIC_DIR` (default `dist`, relative to CWD). CORS is wide open (`Any`) — fine for a personal LAN/Tailscale deployment, not meant for a public-facing one yet.

Validated end-to-end 2026-08-06: real tool-calling round trip through the HTTP API, confirmed via server-side trace logging (`agent.rs` currently has `eprintln!` tracing left in intentionally — genuinely useful for a v0 this young, not just debug noise to strip later without thought).

## Known gaps / next slices

- No delete capability (by design, for now — `ObsidianClient::delete_file` exists but isn't registered as an agent tool)
- No `patch_content` (targeted heading/frontmatter edits) — only whole-file append, which is the lower-risk operation to start with
- No confirmation-gating UI yet for anything above Tier 1 (append) — needs building before delete or any Tier 2-equivalent capability gets wired in, mirroring the vault's own AI Permission Model
- No streaming — replies land all at once after the full tool-calling loop completes
- No conversation persistence across app restarts — history lives in memory only
- The actual Personal Scrum skill logic (BOD/EOD/BOW/EOW/bom/boq/journal/backlog-triage/etc.) isn't ported yet — this version is a general vault-chat client, not yet a Claude Code replacement
