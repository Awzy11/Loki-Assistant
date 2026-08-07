# Loki

A local-first agent harness for the owner's Obsidian vault and Personal Scrum system — the desktop-first slice of a larger "commercialize agentic AI for non-technical users" product vision (see `Long-Term Vision.md` → Projects/Creative Work in the vault itself).

**v0 status:** a working thin client. Chat with a local model (via Ollama on the workstation) that can read, search, and append to the vault. No delete capability yet — deliberately not wired up. Not yet doing any of the actual Personal Scrum skill logic (BOD/EOD/BOW/EOW/bom/boq/etc.) — that's the next slice, once this foundation is proven.

## Architecture

- **`src-tauri/`** — Rust core. Everything that matters lives here, decoupled from the Tauri shell on purpose: a future web frontend or webhook listener (for wearable integration — Index 01) can reuse this same core instead of duplicating logic.
  - `ollama.rs` — client for Ollama's `/api/chat`, including tool-calling
  - `obsidian.rs` — client for the Obsidian Local REST API (same plugin/API Claude Code uses against this vault)
  - `agent.rs` — the tool-calling loop: system prompt, tool definitions, execute-and-loop-until-final-answer
  - `config.rs` — loads `~/.config/loki/config.toml` (never committed — see Setup below)
- **`src/`** — React frontend. A minimal chat UI for now.

## Why local-first (Ollama/workstation), not Claude API

Deliberate choice, made 2026-08-06: the sovereignty story matters more than v0 polish. Real tradeoff worth remembering — local open-weight models are meaningfully weaker than Claude at complex, multi-step tool orchestration. The agent loop and system prompt are written with that honestly in mind: keep tasks simple and let the model say when something's beyond it, rather than pretending it has Claude-level reliability.

**Target model:** `qwen3.6:35b-a3b` on `gpu-box` (the workstation AI Workstation 300, reachable via Tailscale). Confirmed working with native tool-calling as of 2026-08-06. One real perf note: Ollama unloads idle models after 5 minutes by default — a cold reload measured at ~46s against this model. The client sets `keep_alive: "30m"` on every request to avoid paying that penalty mid-conversation.

## Setup

```bash
cp config.example.toml ~/.config/loki/config.toml
# edit in your real Obsidian API key (same one used in ~/.docker/mcp/config.yaml)

npm install
npm run tauri dev
```

Requires Rust (`rustup`) and, on Linux, `libwebkit2gtk-4.1-dev` + friends (see Tauri's Linux prerequisites) — both already installed on the Pi 500+ as of 2026-08-06.

## Known gaps / next slices

- No delete capability (by design, for now — `ObsidianClient::delete_file` exists but isn't registered as an agent tool)
- No `patch_content` (targeted heading/frontmatter edits) — only whole-file append, which is the lower-risk operation to start with
- No confirmation-gating UI yet for anything above Tier 1 (append) — needs building before delete or any Tier 2-equivalent capability gets wired in, mirroring the vault's own AI Permission Model
- No streaming — replies land all at once after the full tool-calling loop completes
- No conversation persistence across app restarts — history lives in memory only
- The actual Personal Scrum skill logic (BOD/EOD/BOW/EOW/bom/boq/journal/backlog-triage/etc.) isn't ported yet — this version is a general vault-chat client, not yet a Claude Code replacement
