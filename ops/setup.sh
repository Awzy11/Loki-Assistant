#!/usr/bin/env bash
# Guided first-time setup for a self-hosted Loki. Safe to re-run: it never overwrites an existing config.toml or profile.toml.
#   ops/setup.sh              ask a few questions, write ~/.config/loki/config.toml, optionally install a starter pack
#   ops/setup.sh --build      ...and then build the web app and the server
# Non-interactive (for scripts and tests): SETUP_NONINTERACTIVE=1 with SETUP_OLLAMA_HOST, SETUP_OLLAMA_PORT, SETUP_MODEL,
# SETUP_OBSIDIAN_HOST, SETUP_OBSIDIAN_PORT, SETUP_OBSIDIAN_KEY and SETUP_PACK (none | a folder name under packs/).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cfg_dir="${XDG_CONFIG_HOME:-$HOME/.config}/loki"
conf="$cfg_dir/config.toml"
noni="${SETUP_NONINTERACTIVE:-0}"

say() { printf '%s\n' "$*"; }
ask() { # ask VAR "Question" default
  local var="$1" q="$2" def="$3" ans=""
  if [ "$noni" = 1 ]; then ans="${!var:-$def}"; else read -r -p "$q [$def] " ans || true; ans="${ans:-$def}"; fi
  printf -v "$var" '%s' "$ans"
}

say "Loki setup. Nothing leaves this machine: there are no accounts and no telemetry."
for tool in curl; do command -v "$tool" >/dev/null || { say "Missing required tool: $tool"; exit 1; }; done
for tool in node npm cargo; do command -v "$tool" >/dev/null || say "Note: '$tool' is not installed; you will need it to build Loki (see README)."; done

if [ -e "$conf" ]; then
  say "$conf already exists, so I will not touch it."
else
  say ""
  say "1. The model. Loki talks to Ollama on this machine or another one on your network."
  SETUP_OLLAMA_HOST="${SETUP_OLLAMA_HOST:-localhost}"; SETUP_OLLAMA_PORT="${SETUP_OLLAMA_PORT:-11434}"
  ask SETUP_OLLAMA_HOST "   Ollama host" "$SETUP_OLLAMA_HOST"
  ask SETUP_OLLAMA_PORT "   Ollama port" "$SETUP_OLLAMA_PORT"
  tags="$(curl -fsS -m 5 "http://$SETUP_OLLAMA_HOST:$SETUP_OLLAMA_PORT/api/tags" 2>/dev/null || true)"
  models=""
  if [ -n "$tags" ]; then
    models="$(printf '%s' "$tags" | python3 -c 'import sys,json; print(" ".join(m["name"] for m in json.load(sys.stdin).get("models",[])))' 2>/dev/null || true)"
    say "   Reached Ollama. Models installed: ${models:-none yet}"
  else
    say "   I could not reach Ollama there. I will write the settings anyway; start Ollama before you run Loki."
  fi
  first_model="${models%% *}"
  SETUP_MODEL="${SETUP_MODEL:-${first_model:-llama3.1:8b}}"
  ask SETUP_MODEL "   Chat model" "$SETUP_MODEL"

  say ""
  say "2. Your notes. Loki reads and writes an Obsidian vault through the 'Local REST API' community plugin (enable it in Obsidian, copy its API key)."
  SETUP_OBSIDIAN_HOST="${SETUP_OBSIDIAN_HOST:-127.0.0.1}"; SETUP_OBSIDIAN_PORT="${SETUP_OBSIDIAN_PORT:-27123}"
  ask SETUP_OBSIDIAN_HOST "   Obsidian REST host" "$SETUP_OBSIDIAN_HOST"
  ask SETUP_OBSIDIAN_PORT "   Obsidian REST port (the plugin's plain-HTTP port)" "$SETUP_OBSIDIAN_PORT"
  if [ "$noni" = 1 ]; then key="${SETUP_OBSIDIAN_KEY:-REPLACE_ME}"; else read -r -s -p "   Obsidian REST API key (typing is hidden): " key || true; echo; key="${key:-REPLACE_ME}"; fi
  if [ "$key" != "REPLACE_ME" ]; then
    code="$(curl -s -m 5 -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $key" "http://$SETUP_OBSIDIAN_HOST:$SETUP_OBSIDIAN_PORT/vault/" 2>/dev/null || echo 000)"
    case "$code" in 200) say "   Reached your vault.";; 401) say "   The plugin answered but refused that key; check it.";; *) say "   Could not reach the plugin (code $code). I will write the settings anyway.";; esac
  else
    say "   No key entered: edit [obsidian] api_key in $conf before you start Loki."
  fi

  mkdir -p "$cfg_dir"; chmod 700 "$cfg_dir"
  umask 077
  cat > "$conf" <<TOML
# Written by ops/setup.sh. See config.example.toml in the repository for every option.
[llm]
vendor = "ollama"
host = "$SETUP_OLLAMA_HOST"
port = $SETUP_OLLAMA_PORT
model = "$SETUP_MODEL"

[obsidian]
host = "$SETUP_OBSIDIAN_HOST"
port = $SETUP_OBSIDIAN_PORT
api_key = "$key"
TOML
  chmod 600 "$conf"
  say ""; say "Wrote $conf (readable only by you)."
fi

say ""
say "3. Your vault layout. A blank vault is the default: Loki uses plain folder names (Inbox, Daily, Weeks, Backlog, Notes...) and no routines."
SETUP_PACK="${SETUP_PACK:-none}"
if [ "$noni" != 1 ]; then ask SETUP_PACK "   Install the 'scrum-zettelkasten' starter pack (numbered folders, daily/weekly notes, 11 routines)? Type its name, or 'none'" "none"; fi
if [ "$SETUP_PACK" != "none" ]; then "$here/ops/install-pack.sh" "$SETUP_PACK"; else say "   Skipped. You can add one later with ops/install-pack.sh <pack>."; fi
say "   To say who you are and where (weather, mail prompts), edit $cfg_dir/profile.toml; docs/PROFILE.md lists every field."

if [ "${1:-}" = "--build" ]; then
  say ""; say "4. Building (a few minutes the first time)."
  (cd "$here" && npm install --no-audit --no-fund && npm run build)
  (cd "$here/src-tauri" && cargo build --release --bin loki-server)
fi

say ""
say "Start it with:  cd $here && ./src-tauri/target/release/loki-server"
say "It listens on 127.0.0.1:8420 by default (set LOKI_BIND to change it) and prints a one-time login on first run."
