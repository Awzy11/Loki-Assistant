#!/usr/bin/env python3
"""Routine scorecard: runs each personal slash command on the local model against a COPY of the
vault and records what happened, so "do my commands run reliably on local models?" is measured,
not guessed.

Needs (see dev/routine_eval/README.md): a sandbox loki-server (cloud engines off), the mock vault
server (dev/mock_obsidian_server.py) and a pristine vault copy. For each case it:
  1. resets the vault copy from the pristine one,
  2. sends the command in a fresh session and plays a scripted user for follow-up questions,
  3. answers approvals by policy (vault tools allowed; device/remote/delete denied),
  4. records events, the transcript, timing and a diff of every note created/changed/deleted.
Grading is a separate step (grade.py), so runs can be re-graded without re-running.

Stdlib only. Usage:
  run_eval.py --base http://127.0.0.1:8494 --token-file T --cases cases.json \
              --pristine DIR --live DIR --out DIR [--only bod,eod] [--turn-timeout 600]
"""
import argparse
import difflib
import filecmp
import json
import os
import shutil
import sys
import time
import urllib.request

DENY_TOOLS = ("device_", "remote_run_command", "delete_file")
FOLLOW_UP = "Use your best judgment and go ahead; I confirm. Keep going until the routine is finished."
MAX_FOLLOW_UPS = 3


def post(base, token, path, body, timeout=30):
    req = urllib.request.Request(base + path, json.dumps(body).encode(), {"Content-Type": "application/json", "Authorization": f"Bearer {token}"})
    return urllib.request.urlopen(req, timeout=timeout)


def run_turn(base, token, session, message, turn_timeout):
    """One streamed turn. Returns (events, text, outcome)."""
    events, text = [], []
    t0 = time.time()
    resp = post(base, token, "/api/v1/chat/stream", {"session_id": session, "message": message, "client": {"id": "routine-eval", "kind": "cli", "capabilities": []}}, timeout=turn_timeout)
    buf = b""
    outcome = "no_done"
    while True:
        if time.time() - t0 > turn_timeout:
            outcome = "timeout"
            try:
                post(base, token, "/api/v1/chat/cancel", {"session_id": session})
            except Exception:
                pass
            break
        chunk = resp.read1(65536) if hasattr(resp, "read1") else resp.read(4096)
        if not chunk:
            break
        buf += chunk
        while b"\n\n" in buf:
            frame, buf = buf.split(b"\n\n", 1)
            data = "".join(l[5:].strip() for l in frame.decode("utf-8", "replace").split("\n") if l.startswith("data:"))
            if not data:
                continue
            try:
                ev = json.loads(data)
            except json.JSONDecodeError:
                continue
            ty = ev.get("type")
            if ty == "text_delta":
                text.append(ev.get("text", ""))
                continue
            if ty == "reset":
                text.clear()
            if ty == "thinking":
                continue
            ev["_t"] = round(time.time() - t0, 1)
            events.append(ev)
            if ty == "permission_request":
                tool = ev.get("tool", "")
                allow = not tool.startswith(DENY_TOOLS) and tool not in DENY_TOOLS
                try:
                    post(base, token, "/api/v1/bridge/respond", {"id": ev["id"], "value": {"allow": allow}})
                except Exception as e:
                    events.append({"type": "eval_error", "msg": f"respond failed: {e}"})
                events.append({"type": "eval_approval", "tool": tool, "allow": allow})
            elif ty == "device_request":
                post(base, token, "/api/v1/bridge/respond", {"id": ev["id"], "value": {"content": "not available in the scorecard sandbox", "is_error": True}})
            elif ty in ("done", "error"):
                outcome = ty
                final = ev.get("reply") if ty == "done" and isinstance(ev.get("reply"), str) else "".join(text)
                return events, final, outcome, round(time.time() - t0, 1)
    return events, "".join(text), outcome, round(time.time() - t0, 1)


def snapshot_diff(pristine, live, limit_chars=6000):
    """Notes created / changed / deleted in the live copy, with unified diffs (capped)."""
    changes = []

    def walk(root):
        out = {}
        for d, _, files in os.walk(root):
            for f in files:
                if f.endswith(".md"):
                    p = os.path.join(d, f)
                    out[os.path.relpath(p, root)] = p
        return out

    a, b = walk(pristine), walk(live)
    for rel in sorted(set(a) | set(b)):
        if rel.startswith("98 - Loki Conversations/"):
            continue  # Loki's own transcript log, not something the routine wrote
        if rel not in b:
            changes.append({"path": rel, "kind": "deleted"})
        elif rel not in a:
            body = open(b[rel], encoding="utf-8", errors="replace").read()
            changes.append({"path": rel, "kind": "created", "content": body[:limit_chars]})
        elif not filecmp.cmp(a[rel], b[rel], shallow=False):
            old = open(a[rel], encoding="utf-8", errors="replace").read().splitlines()
            new = open(b[rel], encoding="utf-8", errors="replace").read().splitlines()
            diff = "\n".join(difflib.unified_diff(old, new, "before", "after", lineterm="", n=2))
            changes.append({"path": rel, "kind": "changed", "diff": diff[:limit_chars]})
    return changes


def reset_vault(pristine, live):
    # Keep the directory itself (the mock server holds its path); replace the contents.
    for entry in os.listdir(live):
        p = os.path.join(live, entry)
        shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
    for entry in os.listdir(pristine):
        s, d = os.path.join(pristine, entry), os.path.join(live, entry)
        shutil.copytree(s, d) if os.path.isdir(s) else shutil.copy2(s, d)


def looks_like_question(text):
    tail = text.strip()[-400:]
    return "?" in tail


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True)
    ap.add_argument("--token-file", required=True)
    ap.add_argument("--cases", required=True)
    ap.add_argument("--pristine", required=True)
    ap.add_argument("--live", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--turn-timeout", type=int, default=600)
    ap.add_argument("--engine", default="", help="pin each test conversation to this engine (e.g. configured = the local model)")
    a = ap.parse_args()
    token = open(a.token_file).read().strip()
    cases = json.load(open(a.cases))
    only = {x for x in a.only.split(",") if x}
    os.makedirs(a.out, exist_ok=True)
    for case in cases:
        name = case["name"]
        if only and name not in only:
            continue
        out_path = os.path.join(a.out, f"{name}.json")
        reset_vault(a.pristine, a.live)
        session = f"eval-{name}-{int(time.time())}"
        turns = []
        if a.engine:
            post(a.base, token, "/api/v1/engines", {"engine": a.engine, "session_id": session}).read()
        message = case["message"]
        started = time.time()
        for i in range(MAX_FOLLOW_UPS + 1):
            try:
                events, text, outcome, secs = run_turn(a.base, token, session, message, a.turn_timeout)
            except Exception as e:
                events, text, outcome, secs = [{"type": "eval_error", "msg": str(e)}], "", "exception", 0
            turns.append({"user": message, "assistant": text, "outcome": outcome, "seconds": secs, "events": events})
            print(f"[{name}] turn {i + 1}: {outcome} in {secs}s, {sum(1 for e in events if e.get('type') == 'tool_start')} tools", flush=True)
            if outcome != "done" or i == MAX_FOLLOW_UPS or not looks_like_question(text):
                break
            # A case's own answer goes first (the data a real user would give), then the generic nudge.
            message = case["follow_up"] if i == 0 and case.get("follow_up") else FOLLOW_UP
        record = {
            "name": name,
            "message": case["message"],
            "turns": turns,
            "total_seconds": round(time.time() - started, 1),
            "changes": snapshot_diff(a.pristine, a.live),
        }
        json.dump(record, open(out_path, "w"), indent=1)
        print(f"[{name}] wrote {len(record['changes'])} note change(s); {record['total_seconds']}s total", flush=True)


if __name__ == "__main__":
    sys.exit(main())
