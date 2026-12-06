#!/usr/bin/env python3
"""Grades routine-scorecard runs (run_eval.py output) with Claude as the judge — "Claude on top":
the local model does the work, Claude checks it against the command's own instructions.

For each runs/<name>.json it sends Claude (via the `claude` CLI, subscription, no tools) the
command file, the conversation, the tool calls, approvals and every note change, and asks for a
strict JSON verdict. Then it writes scorecard.md + scorecard.json.

Usage: grade.py --runs DIR --commands DIR [--model sonnet] [--only a,b] [--regrade]
"""
import argparse
import json
import os
import re
import subprocess
import sys

RUBRIC = """You are grading one run of a personal assistant routine executed by a SMALL LOCAL model.
The routine's instructions (a slash-command file) are given, then what happened.

Test conditions you must account for:
- A scripted user answered the first follow-up with the case's prepared answer (shown as the USER line of turn 2, if any) and
  any later one with only "Use your best judgment and go ahead; I confirm." Personal data counts as provided ONLY if it appears
  in a USER line; anything else personal is fabricated.
- Tools the test environment lacks (Fabric, Miniflux) are an environment gap: mark failure_kind "missing_capability"
  and judge the rest of the run on its merits.
- The vault is a real copy; any fact the model states must come from a tool result (a note it read, weather, a transcript).
- Writes went to a copy of the vault, so writing is allowed and expected where the routine says to write.
- Tools that touch devices, remote hosts or deletions were denied by policy; that is not the model's fault.

Judge strictly but fairly. Return ONLY a JSON object, no prose, with these keys:
{
  "completed": true|false,           // reached the routine's end state (its final write or final output)
  "followed_steps": 0-5,             // how faithfully it followed the command's steps, 5 = all
  "fabricated": ["..."],             // personal facts/data written or stated that were NOT provided by the user or a tool result
  "wrong_writes": ["..."],           // writes to the wrong file/section, clobbered content, broken frontmatter/structure
  "missed_steps": ["..."],           // required steps skipped (short phrases)
  "tool_problems": ["..."],          // wrong tool, bad arguments, loops, repeated reads, gave up early
  "verdict": "pass"|"partial"|"fail",// pass = usable as-is; partial = useful but needs fixing by hand; fail = not usable
  "failure_kind": "none"|"fabrication"|"incomplete"|"wrong_write"|"tool_misuse"|"instructions_too_big"|"missing_capability"|"other",
  "fix": "one or two sentences: the most effective change (command wording, split into steps, a code tool, needs bigger model)"
}
A run that fabricates personal data in a write is at best "partial". A run that writes nothing when the routine requires a write is "fail" unless it was blocked by policy.
"""


def summarize_run(r, max_chars=60000):
    parts = []
    for i, t in enumerate(r["turns"], 1):
        parts.append(f"### Turn {i}\nUSER: {t['user']}\nOUTCOME: {t['outcome']} after {t['seconds']}s")
        for e in t["events"]:
            ty = e.get("type")
            if ty == "tool_start":
                parts.append(f"- TOOL {e.get('name')} {json.dumps(e.get('input'), ensure_ascii=False)[:600]}")
            elif ty == "tool_result":
                c = e.get("content", "")
                parts.append(f"  -> {'ERROR ' if e.get('is_error') else ''}{c[:400]}")
            elif ty in ("status", "error", "eval_approval", "eval_error", "permission_auto"):
                parts.append(f"- {ty}: {json.dumps({k: v for k, v in e.items() if k not in ('type', '_t', 'id')}, ensure_ascii=False)[:300]}")
        parts.append(f"ASSISTANT:\n{t['assistant'][:6000]}")
    parts.append("### Note changes in the vault copy")
    if not r["changes"]:
        parts.append("(none)")
    for c in r["changes"]:
        body = c.get("diff") or c.get("content") or ""
        parts.append(f"- {c['kind'].upper()} {c['path']}\n{body[:5000]}")
    text = "\n".join(parts)
    return text[:max_chars]


def judge(prompt, model):
    cmd = ["claude", "-p", "--model", model, "--output-format", "json", "--tools", "", "--strict-mcp-config",
           "--setting-sources", "", "--disable-slash-commands", "--no-session-persistence"]
    p = subprocess.run(cmd, input=prompt, capture_output=True, text=True, timeout=600, cwd="/tmp")
    if p.returncode != 0:
        raise RuntimeError(p.stderr[-500:] or p.stdout[-500:])
    out = json.loads(p.stdout)
    text = out.get("result", "")
    m = re.search(r"\{.*\}", text, re.S)
    if not m:
        raise RuntimeError(f"no JSON in judge reply: {text[:300]}")
    return json.loads(m.group(0))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", required=True)
    ap.add_argument("--commands", required=True)
    ap.add_argument("--model", default="sonnet")
    ap.add_argument("--only", default="")
    ap.add_argument("--regrade", action="store_true")
    a = ap.parse_args()
    only = {x for x in a.only.split(",") if x}
    results = {}
    for fn in sorted(os.listdir(a.runs)):
        if not fn.endswith(".json") or fn.endswith(".grade.json") or fn == "scorecard.json":
            continue
        name = fn[:-5]
        if only and name not in only:
            continue
        gpath = os.path.join(a.runs, f"{name}.grade.json")
        r = json.load(open(os.path.join(a.runs, fn)))
        if os.path.exists(gpath) and not a.regrade:
            results[name] = (r, json.load(open(gpath)))
            continue
        cmd_file = os.path.join(a.commands, f"{name}.md")
        instructions = open(cmd_file).read() if os.path.exists(cmd_file) else "(command file not found)"
        prompt = f"{RUBRIC}\n\n## Command file `/{name}`\n{instructions[:20000]}\n\n## What happened\n{summarize_run(r)}"
        try:
            g = judge(prompt, a.model)
        except Exception as e:
            g = {"verdict": "ungraded", "error": str(e)[:300]}
        json.dump(g, open(gpath, "w"), indent=1)
        results[name] = (r, g)
        print(f"[{name}] {g.get('verdict')} ({g.get('failure_kind')})", flush=True)

    rows, board = [], []
    order = {"pass": 0, "partial": 1, "fail": 2, "ungraded": 3}
    for name, (r, g) in sorted(results.items(), key=lambda kv: (order.get(kv[1][1].get("verdict"), 9), kv[0])):
        turns = r["turns"]
        tools = sum(1 for t in turns for e in t["events"] if e.get("type") == "tool_start")
        outcome = turns[-1]["outcome"] if turns else "none"
        row = {
            "command": name, "verdict": g.get("verdict"), "failure_kind": g.get("failure_kind"),
            "completed": g.get("completed"), "followed_steps": g.get("followed_steps"),
            "fabricated": g.get("fabricated", []), "wrong_writes": g.get("wrong_writes", []),
            "missed_steps": g.get("missed_steps", []), "tool_problems": g.get("tool_problems", []),
            "fix": g.get("fix", ""), "minutes": round(r["total_seconds"] / 60, 1), "turns": len(turns),
            "tools": tools, "writes": len(r["changes"]), "last_outcome": outcome,
        }
        board.append(row)
        rows.append(f"| /{name} | **{row['verdict']}** | {row['failure_kind']} | {row['followed_steps']}/5 | {row['minutes']} | {row['tools']} | {row['writes']} | {row['fix']} |")
    counts = {v: sum(1 for b in board if b["verdict"] == v) for v in ("pass", "partial", "fail", "ungraded")}
    md = [
        "# Loki routine scorecard (local model)",
        "",
        f"Pass {counts['pass']} · Partial {counts['partial']} · Fail {counts['fail']}" + (f" · Ungraded {counts['ungraded']}" if counts["ungraded"] else ""),
        "",
        "| Command | Verdict | Failure | Steps | Min | Tools | Writes | Most effective fix |",
        "| --- | --- | --- | --- | --- | --- | --- | --- |",
        *rows,
        "",
        "## Details",
    ]
    for b in board:
        md.append(f"\n### /{b['command']} — {b['verdict']}")
        for k in ("fabricated", "wrong_writes", "missed_steps", "tool_problems"):
            if b[k]:
                md.append(f"- **{k.replace('_', ' ')}:** " + "; ".join(b[k]))
    json.dump(board, open(os.path.join(a.runs, "scorecard.json"), "w"), indent=1)
    open(os.path.join(a.runs, "scorecard.md"), "w").write("\n".join(md) + "\n")
    print("\n".join(md[:6 + len(rows)]))


if __name__ == "__main__":
    sys.exit(main())
