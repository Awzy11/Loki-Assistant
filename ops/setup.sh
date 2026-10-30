#!/usr/bin/env bash
# Guided first-time setup for a self-hosted Loki. Safe to re-run: it never overwrites an existing config.toml or profile.toml.
#   ops/setup.sh              ask a few questions, write ~/.config/loki/config.toml, optionally install a starter pack
#   ops/setup.sh --build      ...and then build the web app and the server
# Non-interactive (for scripts and tests): SETUP_NONINTERACTIVE=1 with SETUP_LOCAL (y|n), SETUP_OLLAMA_HOST, SETUP_OLLAMA_PORT, SETUP_MODEL,
# SETUP_CLOUD (none|anthropic|openai), SETUP_CLOUD_KEY, SETUP_CLOUD_MODEL, SETUP_CLOUD_BASE_URL, SETUP_CLOUD_OK (y to accept the cloud-only notice),
# SETUP_ROUTING (1 local first | 2 cloud first), SETUP_OBSIDIAN_HOST, SETUP_OBSIDIAN_PORT, SETUP_OBSIDIAN_KEY and SETUP_PACK (none | a folder under packs/).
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

yn() { # yn VAR "Question" default(y|n)  -> VAR=y or n
  local var="$1" q="$2" def="$3" ans=""
  if [ "$noni" = 1 ]; then ans="${!var:-$def}"; else read -r -p "$q [$def] " ans || true; ans="${ans:-$def}"; fi
  case "$ans" in y|Y|yes|YES|Yes) printf -v "$var" '%s' y;; *) printf -v "$var" '%s' n;; esac
}
secret() { # secret VAR "Prompt"
  local var="$1" q="$2" ans=""
  if [ "$noni" = 1 ]; then ans="${!var:-}"; else read -r -s -p "$q (typing is hidden): " ans || true; echo; fi
  printf -v "$var" '%s' "$ans"
}

if [ -e "$conf" ]; then
  say "$conf already exists, so I will not touch it."
else
  say ""
  say "1. Which models should Loki use? You can give it a local model, a cloud provider, or both."
  say "   - A local model (through Ollama) keeps everything on your machine, free and private."
  say "   - A cloud provider (Anthropic, OpenAI or any OpenAI-compatible service) is usually stronger but sends your messages to that company."
  say "   - With both, Loki keeps anything sensitive (mail, money, passwords) on the local model."

  # ---- local ----
  SETUP_LOCAL="${SETUP_LOCAL:-y}"; local_ok=n; models=""
  yn SETUP_LOCAL "   Do you have a local model server (Ollama) to use?" "y"
  if [ "$SETUP_LOCAL" = y ]; then
    SETUP_OLLAMA_HOST="${SETUP_OLLAMA_HOST:-localhost}"; SETUP_OLLAMA_PORT="${SETUP_OLLAMA_PORT:-11434}"
    ask SETUP_OLLAMA_HOST "   Ollama host" "$SETUP_OLLAMA_HOST"
    ask SETUP_OLLAMA_PORT "   Ollama port" "$SETUP_OLLAMA_PORT"
    tags="$(curl -fsS -m 5 "http://$SETUP_OLLAMA_HOST:$SETUP_OLLAMA_PORT/api/tags" 2>/dev/null || true)"
    if [ -n "$tags" ]; then
      models="$(printf '%s' "$tags" | python3 -c 'import sys,json; print(" ".join(m["name"] for m in json.load(sys.stdin).get("models",[])))' 2>/dev/null || true)"
      say "   Reached Ollama. Models installed: ${models:-none yet}"
    else
      say "   I could not reach Ollama there. I will write the settings anyway; start Ollama before you run Loki."
    fi
    chat_models="$(printf '%s' "$models" | tr ' ' '\n' | grep -v -i embed | head -1 || true)"
    SETUP_MODEL="${SETUP_MODEL:-${chat_models:-llama3.1:8b}}"
    ask SETUP_MODEL "   Chat model" "$SETUP_MODEL"
    local_ok=y
  fi

  # ---- cloud ----
  SETUP_CLOUD="${SETUP_CLOUD:-none}"; cloud_ok=n
  if [ "$noni" != 1 ]; then
    say ""
    say "   Cloud provider:  1) none   2) Anthropic (Claude API key)   3) OpenAI or any OpenAI-compatible service"
    ask SETUP_CLOUD "   Choose" "1"
  fi
  case "$SETUP_CLOUD" in 2|anthropic) SETUP_CLOUD=anthropic;; 3|openai|openai_compatible) SETUP_CLOUD=openai;; *) SETUP_CLOUD=none;; esac
  if [ "$SETUP_CLOUD" != none ]; then
    if [ "$SETUP_CLOUD" = anthropic ]; then
      SETUP_CLOUD_MODEL="${SETUP_CLOUD_MODEL:-claude-sonnet-4-5}"; ask SETUP_CLOUD_MODEL "   Model" "$SETUP_CLOUD_MODEL"
    else
      SETUP_CLOUD_BASE_URL="${SETUP_CLOUD_BASE_URL:-https://api.openai.com/v1}"; ask SETUP_CLOUD_BASE_URL "   Base URL" "$SETUP_CLOUD_BASE_URL"
      SETUP_CLOUD_MODEL="${SETUP_CLOUD_MODEL:-gpt-4o}"; ask SETUP_CLOUD_MODEL "   Model" "$SETUP_CLOUD_MODEL"
    fi
    secret SETUP_CLOUD_KEY "   API key"
    if [ -z "${SETUP_CLOUD_KEY:-}" ]; then say "   No key entered, so I will skip the cloud provider."; SETUP_CLOUD=none; else cloud_ok=y; fi
  fi

  # ---- what we ended up with ----
  if [ "$local_ok" = n ] && [ "$cloud_ok" = n ]; then
    say ""; say "Loki needs at least one model: a local one (install Ollama from ollama.com) or a cloud provider's API key. Run this again when you have one."
    exit 1
  fi
  routing=local
  if [ "$local_ok" = y ] && [ "$cloud_ok" = y ]; then
    say ""; say "   You gave me both. Which should Loki use first?"
    say "     1) Local first: your local model answers, the cloud provider is the backup if it fails (most private)"
    say "     2) Cloud first: the cloud provider answers normal requests; anything sensitive stays on the local model"
    SETUP_ROUTING="${SETUP_ROUTING:-1}"; ask SETUP_ROUTING "   Choose" "$SETUP_ROUTING"
    case "$SETUP_ROUTING" in 2|cloud) routing=cloud;; *) routing=local;; esac
  fi
  if [ "$local_ok" = n ]; then
    prov="Anthropic"; [ "$SETUP_CLOUD" = openai ] && prov="your OpenAI-compatible provider"
    say ""
    say "   NOTE: you have no local model. That means everything you ask Loki, including anything it reads from your notes, mail or"
    say "   finances to answer you, will be sent to $prov. Loki's privacy routing (keeping sensitive requests on your machine)"
    say "   cannot work without a local model. You can add one later by running this setup again on a fresh config."
    SETUP_CLOUD_OK="${SETUP_CLOUD_OK:-n}"
    yn SETUP_CLOUD_OK "   Are you OK with sending everything to $prov?" "n"
    if [ "$SETUP_CLOUD_OK" != y ]; then say "   Okay, I have changed nothing. Install Ollama (ollama.com) for a local model and run this again, or run it again and say yes."; exit 1; fi
  fi

  # ---- obsidian ----
  say ""
  say "2. Your notes. Loki reads and writes an Obsidian vault through the 'Local REST API' community plugin (enable it in Obsidian, copy its API key)."
  SETUP_OBSIDIAN_HOST="${SETUP_OBSIDIAN_HOST:-127.0.0.1}"; SETUP_OBSIDIAN_PORT="${SETUP_OBSIDIAN_PORT:-27123}"
  ask SETUP_OBSIDIAN_HOST "   Obsidian REST host" "$SETUP_OBSIDIAN_HOST"
  ask SETUP_OBSIDIAN_PORT "   Obsidian REST port (the plugin's plain-HTTP port)" "$SETUP_OBSIDIAN_PORT"
  SETUP_OBSIDIAN_KEY="${SETUP_OBSIDIAN_KEY:-}"; secret SETUP_OBSIDIAN_KEY "   Obsidian REST API key"
  key="${SETUP_OBSIDIAN_KEY:-REPLACE_ME}"
  if [ "$key" != "REPLACE_ME" ]; then
    code="$(curl -s -m 5 -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $key" "http://$SETUP_OBSIDIAN_HOST:$SETUP_OBSIDIAN_PORT/vault/" 2>/dev/null || echo 000)"
    case "$code" in 200) say "   Reached your vault.";; 401) say "   The plugin answered but refused that key; check it.";; *) say "   Could not reach the plugin (code $code). I will write the settings anyway.";; esac
  else
    say "   No key entered: edit [obsidian] api_key in $conf before you start Loki."
  fi

  # ---- write config ----
  mkdir -p "$cfg_dir"; chmod 700 "$cfg_dir"
  umask 077
  {
    echo "# Written by ops/setup.sh. See config.example.toml in the repository for every option."
    [ "$routing" = cloud ] && echo "cloud_first = true"
    echo ""
    cloud_block() {
      if [ "$SETUP_CLOUD" = anthropic ]; then
        printf 'vendor = "anthropic"\napi_key = "%s"\nmodel = "%s"\n' "$SETUP_CLOUD_KEY" "$SETUP_CLOUD_MODEL"
      else
        printf 'vendor = "openai_compatible"\nbase_url = "%s"\napi_key = "%s"\nmodel = "%s"\n' "$SETUP_CLOUD_BASE_URL" "$SETUP_CLOUD_KEY" "$SETUP_CLOUD_MODEL"
      fi
    }
    if [ "$local_ok" = y ]; then
      printf '[llm]\nvendor = "ollama"\nhost = "%s"\nport = %s\nmodel = "%s"\n\n' "$SETUP_OLLAMA_HOST" "$SETUP_OLLAMA_PORT" "$SETUP_MODEL"
      printf '[embedding]\nvendor = "ollama"\nhost = "%s"\nport = %s\nmodel = "nomic-embed-text"\n\n' "$SETUP_OLLAMA_HOST" "$SETUP_OLLAMA_PORT"
      if [ "$cloud_ok" = y ]; then echo "[[fallbacks]]"; cloud_block; echo ""; fi
    else
      echo "[llm]"; cloud_block; echo ""
      if [ "$SETUP_CLOUD" = openai ]; then
        printf '[embedding]\nvendor = "openai_compatible"\nbase_url = "%s"\napi_key = "%s"\nmodel = "text-embedding-3-small"\n\n' "$SETUP_CLOUD_BASE_URL" "$SETUP_CLOUD_KEY"
      fi
    fi
    printf '[obsidian]\nhost = "%s"\nport = %s\napi_key = "%s"\n' "$SETUP_OBSIDIAN_HOST" "$SETUP_OBSIDIAN_PORT" "$key"
  } > "$conf"
  chmod 600 "$conf"
  say ""; say "Wrote $conf (readable only by you; it holds your keys)."
  if [ "$local_ok" = y ] && ! printf '%s' "$models" | grep -q "nomic-embed-text"; then
    say "   Tip: for meaning-based search of your notes, run:  ollama pull nomic-embed-text"
  fi
  if [ "$local_ok" = n ] && [ "$SETUP_CLOUD" = anthropic ]; then
    say "   Note: Anthropic has no embeddings service, so meaning-based search of your notes stays off; keyword search still works."
  fi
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
