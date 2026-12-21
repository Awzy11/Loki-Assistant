#!/usr/bin/env bash
# Preview layout A on this computer, with nothing real behind it: a throwaway home folder, the dummy vault served by
# the mock Obsidian server, a fake model, and a local loki-server. Nothing here talks to loki-host or any other host:
# ssh and tailscale are stubs that fail, and every web request that isn't to this computer goes to a dead proxy.
# (A temp HOME alone is not enough: ssh finds its keys and config through the user database, not $HOME.)
#   dev/layout-a-preview.sh          then open the URL it prints (sign in as  demo / layout-a-preview)
#   Ctrl+C stops everything and deletes the temp folder.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PORT=${PORT:-8494}
T=$(mktemp -d); trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$T"' EXIT
INNER=$((PORT+1))
for p in "$PORT" "$INNER" 27128 11501 8432; do ss -ltn | grep -q ":$p " && { echo "port $p is already in use"; exit 2; }; done
[ -x "$ROOT/src-tauri/target/debug/loki-server" ] || (cd "$ROOT/src-tauri" && cargo build --bin loki-server) || exit 1
[ -f "$ROOT/dist/index.html" ] || (cd "$ROOT" && npm run build) || exit 1

export HOME=$T/home XDG_CONFIG_HOME=$T/cfg XDG_DATA_HOME=$T/data
mkdir -p "$T/bin"; for c in scp; do printf '#!/bin/sh\necho "preview: $0 is switched off" >&2\nexit 1\n' > "$T/bin/$c"; chmod +x "$T/bin/$c"; done
# ssh and tailscale stand-ins print made-up Home lab data (dev/preview/); they connect nowhere and run nothing.
cp "$ROOT/dev/preview/ssh" "$ROOT/dev/preview/tailscale" "$T/bin/"
export PATH="$T/bin:$PATH"
export HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9 NO_PROXY=127.0.0.1,localhost
export http_proxy=$HTTP_PROXY https_proxy=$HTTPS_PROXY all_proxy=$ALL_PROXY no_proxy=$NO_PROXY
mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"
cp -r "$ROOT/dev/dummy-vault" "$T/vault"
TODAY=$(date +%F); WEEK=$(date +%G-W%V); WD=$(date +%A); TOMORROW=$(date -d tomorrow +%F); TWD=$(date -d tomorrow +%A)
# Made-up data only, in the folders a fresh setup uses (Daily/, Weeks/, MOCs/, Backlog/), so every panel has something.
mkdir -p "$T/vault/Daily" "$T/vault/Weeks" "$T/vault/MOCs" "$T/vault/15 - Training"
cat > "$T/vault/Daily/$TODAY.md" <<EOD
---
date: $TODAY
---

# $TODAY

## Today's 3
1. Patch the NAS
2. Draft the reading notes
3. Easy run, 30 minutes

## Tasks

### Home
- [ ] Renew car registration
- [ ] Book the dentist

### Projects
- [ ] Sketch the garden shed plan

## Captures
- Idea: a shelf for the router and the switch
- Read later: an article on spaced repetition
- Ask about the warranty on the dishwasher
EOD
cat > "$T/vault/Weeks/$WEEK.md" <<EOW
# $WEEK

**Active this sprint:**
1. Patch the NAS
2. Draft the reading notes
3. Garden shed plan
EOW
cat > "$T/vault/MOCs/Upcoming Events.md" <<EOE
# Upcoming Events

## ${TODAY:0:7}

### $TODAY — $WD
- 1600 Pick up the kids from practice

### $TOMORROW — $TWD
- 0900 Car inspection
EOE
printf -- '---\ntags: [training]\ndate: %s\n---\n\n# Easy Run — %s\n\n## Main Event\n30 min easy, conversational pace.\n' "$TODAY" "$TODAY" > "$T/vault/15 - Training/$TODAY — Easy Run Day.md"
for n in "Renew car registration|Open the DMV site and pay the renewal|Home" "Patch the NAS|Run the update from the admin page|Tech" "Draft the reading notes|Open the lesson card and list three questions|School"; do
  IFS='|' read -r name next area <<<"$n"
  for dir in "Backlog/$area" "30 - Backlog/$area"; do
    mkdir -p "$T/vault/$dir"
    printf -- '---\ntags: [action]\nestimate: 30m\nnext_action: %s\nsprint: active\n---\n\n# %s\n\nMade-up item for the layout preview.\n' "$next" "$name" > "$T/vault/$dir/$name.md"
  done
done

FAKE_LLM_OLLAMA=1 FAKE_LLM_DELAY=${FAKE_LLM_DELAY:-6} python3 "$ROOT/dev/fake_llm_server.py" 11501 >/dev/null 2>&1 &
python3 "$ROOT/dev/mock_obsidian_server.py" --root "$T/vault" --port 27128 --token preview >/dev/null 2>&1 &
sleep 1
python3 "$ROOT/dev/preview/fake_meeting_server.py" 8432 >/dev/null 2>&1 &
LOKI_MEETING_URL=http://127.0.0.1:8432 LOKI_PORT=$INNER LOKI_STATIC_DIR=$ROOT/dist "$ROOT/src-tauri/target/debug/loki-server" >"$T/server.log" 2>&1 &
# The browser talks to a renaming proxy, so real host names in Loki's labels show as made-up ones (dev/preview/rename_proxy.py).
python3 "$ROOT/dev/preview/rename_proxy.py" "$PORT" "$INNER" >/dev/null 2>&1 &
for i in $(seq 1 40); do curl -s -o /dev/null "localhost:$PORT/healthz" && break; sleep 0.5; done
curl -s -o /dev/null -X POST "localhost:$PORT/api/setup/commit" -H 'content-type: application/json' -d '{"local":{"host":"127.0.0.1","port":11501,"model":"local:1b"},"cloud":null,"routing":"local","accept_cloud_only":false,"obsidian":{"host":"127.0.0.1","port":27128,"api_key":"preview"},"pack":"none","account":{"username":"demo","password":"layout-a-preview"}}'
echo "Layout A preview: http://localhost:$PORT/chat?layout=a   (sign in: demo / layout-a-preview)"
echo "Classic layout:   http://localhost:$PORT/?layout=classic"
echo "Ctrl+C to stop. Server log: $T/server.log"
wait
