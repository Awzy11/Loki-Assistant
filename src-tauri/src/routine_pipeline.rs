//! Routines run by specialist workers instead of one model doing everything (scorecard 2026-12-06:
//! 0/27 routines passed on the local 12B when it had to read, judge, ask, write and report in one
//! loop; it invented personal data, retyped notes and stopped half way).
//!
//! Each turn of a routine conversation goes through four stages:
//! 1. **Reader** (local model, read-only tools): gathers the notes and data the routine needs.
//!    Its results are cached per conversation, so answering a question doesn't re-read the vault.
//! 2. **Drafter** (local model, no tools): turns the command, the gathered evidence and the user's
//!    own words into a JSON plan — questions to ask, the reply, and the note edits.
//! 3. **Checker** (Claude when allowed and available — "Claude on top" — else skipped): checks the
//!    plan against the command and the evidence and returns a corrected plan. Then a code check
//!    drops any personal value that appears nowhere in the evidence or the user's words.
//! 4. **Writer** (code, no model): applies the edits with `note_ops` (one field / one heading at a
//!    time, new notes only created, nothing deleted) and reports exactly what happened.

use crate::events::{emit, ChatEvent, EventSink};
use crate::providers::{LlmProvider, Message};
use crate::agent::tools::{ToolCtx, ToolRegistry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Routines that run through the pipeline (the rest keep the ordinary agent loop).
pub const DEFAULT_ROUTINES: &[&str] = &[
    "bod", "eod", "bow", "eow", "bom", "boq", "haid", "low-cap", "depth-block", "depth-pause", "batch-block", "batch-pause", "journal", "lc", "align",
    "inbox-triage", "backlog-triage", "csc-schedule",
];

/// Tools the reader may use: reads only.
fn reader_allows(name: &str) -> bool {
    matches!(
        name,
        "read_file" | "list_files_in_dir" | "list_files_in_vault" | "simple_search" | "semantic_search_vault" | "read_guidance" | "read_memory" | "calendar_events" | "web_fetch" | "read_skill"
    ) || name.starts_with("mcp__openweather__")
        || name.starts_with("mcp__youtube-transcript__")
        || name.starts_with("mcp__fetch__")
        || name.starts_with("mcp__gutenberg__")
}

const MAX_READER_ROUNDS: usize = 10;
const MAX_RESULT_CHARS: usize = 14_000;
const MAX_PACKET_CHARS: usize = 90_000;

/// One piece of gathered evidence.
#[derive(Debug, Clone)]
struct Evidence {
    source: String,
    content: String,
}

fn packets() -> &'static Mutex<HashMap<String, Vec<Evidence>>> {
    static P: OnceLock<Mutex<HashMap<String, Vec<Evidence>>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A planned change to the vault.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Edit {
    /// set_field | set_section | append | create
    pub op: String,
    pub path: String,
    #[serde(default)]
    pub field: String,
    #[serde(default)]
    pub heading: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub mode: String,
    /// The drafter's claim of where the value came from: "user", "note:<path>", "tool", "derived".
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Plan {
    #[serde(default)]
    pub ask: Vec<String>,
    #[serde(default)]
    pub reply: String,
    #[serde(default)]
    pub edits: Vec<Edit>,
    #[serde(default)]
    pub done: bool,
    /// The checker's notes (not shown verbatim).
    #[serde(default)]
    pub issues: Vec<String>,
}

pub struct Workers<'a> {
    pub local: &'a dyn LlmProvider,
    /// Claude as the checker; `None` when the turn must stay local or Claude is unavailable.
    pub checker: Option<Arc<dyn LlmProvider>>,
}

/// Runs one routine turn through the pipeline. `history` already ends with the user's message;
/// the first user message holds the expanded command. Returns the updated history and reply.
pub async fn run_turn(
    workers: Workers<'_>,
    registry: &ToolRegistry,
    ctx: &ToolCtx<'_>,
    session_id: &str,
    mut history: Vec<Message>,
    sink: Option<&EventSink>,
) -> anyhow::Result<(Vec<Message>, String)> {
    let command = history.iter().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();
    let anchor = crate::agent::routine_anchor().unwrap_or_default();
    let convo = conversation_text(&history);

    // 1. Reader (once per conversation).
    let cached = packets().lock().unwrap().get(session_id).cloned();
    let evidence = match cached {
        Some(e) => e,
        None => {
            emit(sink, ChatEvent::Status { message: "Reading what this routine needs…".into() });
            let e = read(workers.local, registry, ctx, &command, &anchor, sink).await?;
            packets().lock().unwrap().insert(session_id.to_string(), e.clone());
            e
        }
    };
    let packet = packet_text(&evidence);

    // 2. Drafter.
    emit(sink, ChatEvent::Status { message: "Drafting…".into() });
    let mut plan = draft(workers.local, &command, &anchor, &packet, &convo).await?;

    // 3. Checker: Claude on top, then the code provenance check.
    if let Some(checker) = &workers.checker {
        if !plan.edits.is_empty() || !plan.reply.is_empty() {
            emit(sink, ChatEvent::Status { message: format!("Checking the draft with {}…", checker.name()) });
            match check(checker.as_ref(), &command, &anchor, &packet, &convo, &plan).await {
                Ok(p) => plan = p,
                Err(e) => emit(sink, ChatEvent::Status { message: format!("The check didn't run ({e}); using the local draft with the code checks only.") }),
            }
        }
    }
    let user_words = user_text(&history);
    let dropped = provenance_filter(&mut plan, &user_words, &packet);

    // 4. Writer.
    let mut report: Vec<String> = Vec::new();
    for (i, e) in plan.edits.iter().enumerate() {
        let id = format!("pipe-{i}");
        let input = serde_json::to_value(e).unwrap_or(Value::Null);
        emit(sink, ChatEvent::ToolStart { id: id.clone(), name: format!("write:{}", e.op), input });
        let r = apply(ctx, e).await;
        let (ok, msg) = match r {
            Ok(m) => (true, m),
            Err(err) => (false, format!("error: {err}")),
        };
        emit(sink, ChatEvent::ToolResult { id, content: msg.clone(), is_error: !ok });
        report.push(if ok { format!("- ✓ {msg}") } else { format!("- ✗ {} — {}", describe(e), msg.trim_start_matches("error: ")) });
    }

    let mut reply = plan.reply.trim().to_string();
    if !plan.ask.is_empty() {
        // The questions are listed below; keep only the reply's lead-in.
        reply = reply.split("\n\n").next().unwrap_or("").trim().to_string();
        if reply.ends_with(':') || reply.lines().count() > 3 {
            reply = reply.lines().next().unwrap_or("").trim_end_matches(':').to_string();
        }
        let qs: Vec<String> = plan.ask.iter().map(|q| format!("- {}", q.trim())).collect();
        if !reply.is_empty() {
            reply.push_str("\n\n");
        }
        reply.push_str(&qs.join("\n"));
    }
    if !report.is_empty() {
        reply.push_str("\n\n**Changes made:**\n");
        reply.push_str(&report.join("\n"));
    }
    if !dropped.is_empty() {
        reply.push_str("\n\n**Left blank (not something you said or a note showed):** ");
        reply.push_str(&dropped.join("; "));
    }
    if reply.trim().is_empty() {
        reply = "I couldn't put this routine together. Try again, or run it with a stronger model from the engine menu.".into();
    }
    if plan.done {
        packets().lock().unwrap().remove(session_id);
    }
    emit(sink, ChatEvent::TextDelta { text: reply.clone() });
    history.push(Message::assistant(reply.clone()));
    Ok((history, reply))
}

/// OpenWeather wants "City,ST,US" with no spaces; "City, ST" returns an empty (all-zero) report.
fn weather_city(name: &str) -> String {
    let parts: Vec<&str> = name.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [city, st] if st.len() == 2 && st.chars().all(|c| c.is_ascii_uppercase()) => format!("{city},{st},US"),
        _ => parts.join(","),
    }
}

/// Today's and yesterday's daily notes, this week's sprint note and the events file.
fn standard_reads() -> Vec<String> {
    use crate::conversation_log::{date_format, date_format_for};
    let v = &crate::profile::get().vault;
    let mut out = Vec::new();
    if let Some(today) = date_format("%Y-%m-%d") {
        let yesterday = date_format_for(&format!("{today} -1 day"), "%Y-%m-%d").unwrap_or_default();
        let week = date_format_for(&today, "%G-W%V").unwrap_or_default();
        out.push(format!("{}/{today}.md", v.daily));
        if !yesterday.is_empty() {
            out.push(format!("{}/{yesterday}.md", v.daily));
        }
        if !week.is_empty() {
            out.push(format!("{}/{week}.md", v.weeks));
        }
    }
    out.push(crate::profile::get().events_path());
    out
}

/// Forget a conversation's gathered evidence (conversation reset or deleted).
pub fn forget(session_id: &str) {
    packets().lock().unwrap().remove(session_id);
}

const READER_PROMPT: &str = "You are the READER for a personal routine. Your only job is to gather what the routine below needs, using the read-only tools. \
Read the notes the routine names (today's and yesterday's daily notes, the sprint note, events, findings files, templates, reference docs), using the exact paths given in the dates block. \
If a note is missing, list its folder or check the archive once, then move on. Get the weather if the routine asks for it. \
Do not write anything, do not answer the user, do not ask questions. Call several tools at once when you can. When you have what the routine needs (or after about 8 reads), reply with just: DONE";

async fn read(local: &dyn LlmProvider, registry: &ToolRegistry, ctx: &ToolCtx<'_>, command: &str, anchor: &str, sink: Option<&EventSink>) -> anyhow::Result<Vec<Evidence>> {
    let tools: Vec<_> = registry.definitions().into_iter().filter(|t| reader_allows(&t.function.name)).collect();
    let mut msgs = vec![
        Message::system(READER_PROMPT.to_string()),
        Message::user(format!("{command}\n\n[{anchor}]\n\nGather what this routine needs now.")),
    ];
    let mut evidence: Vec<Evidence> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    // The notes nearly every routine needs, read by code so they're never missed or guessed.
    let mut pre: Vec<(String, Value)> = standard_reads().into_iter().map(|p| ("read_file".to_string(), serde_json::json!({ "path": p }))).collect();
    let city = weather_city(&crate::profile::get().location.name);
    if command.to_lowercase().contains("weather") && !city.is_empty() {
        if let Some(t) = registry.definitions().into_iter().find(|t| t.function.name.starts_with("mcp__openweather__")) {
            pre.push((t.function.name.clone(), serde_json::json!({ "city": city })));
        }
    }
    let mut preread = String::new();
    for (k, (name, args)) in pre.into_iter().enumerate() {
        let (name, args) = registry.resolve(&name, &args);
        seen.insert(format!("{name}{args}"));
        let id = format!("pre-{k}");
        emit(sink, ChatEvent::ToolStart { id: id.clone(), name: name.clone(), input: args.clone() });
        let result = registry.execute(&name, &args, ctx).await;
        emit(sink, ChatEvent::ToolResult { id, content: clip(&result, 400), is_error: result.starts_with("error:") });
        let label = source_label(&name, &args);
        if result.starts_with("error:") {
            preread.push_str(&format!("- {label}: not available ({})\n", clip(&result, 120)));
        } else {
            preread.push_str(&format!("- {label}: already read\n"));
            evidence.push(Evidence { source: label, content: clip(&result, MAX_RESULT_CHARS) });
        }
    }
    msgs[1].content.push_str(&format!("\n\nAlready read for you (don't read these again):\n{preread}"));
    for round in 0..MAX_READER_ROUNDS {
        let last = round + 1 == MAX_READER_ROUNDS;
        let reply = timed(local.chat_stream(&msgs, if last { &[] } else { &tools }, &mut |_t: &str| {})).await?;
        let calls = reply.tool_calls.clone().unwrap_or_default();
        msgs.push(reply);
        if calls.is_empty() {
            break;
        }
        for (k, call) in calls.iter().enumerate() {
            let (name, args) = registry.resolve(&call.function.name, &call.function.arguments);
            let key = format!("{name}{args}");
            let id = format!("read-{round}-{k}");
            emit(sink, ChatEvent::ToolStart { id: id.clone(), name: name.clone(), input: args.clone() });
            let result = if !reader_allows(&name) {
                format!("error: the reader can only read; '{name}' is not available here")
            } else if !seen.insert(key) {
                "error: you already read this; use what you have".to_string()
            } else {
                match registry.precheck(&name, &args) {
                    Err(e) => format!("error: {e}"),
                    Ok(()) => registry.execute(&name, &args, ctx).await,
                }
            };
            emit(sink, ChatEvent::ToolResult { id, content: clip(&result, 400), is_error: result.starts_with("error:") });
            if !result.starts_with("error:") {
                evidence.push(Evidence { source: source_label(&name, &args), content: clip(&result, MAX_RESULT_CHARS) });
            }
            msgs.push(Message::tool_result(name.clone(), clip(&result, MAX_RESULT_CHARS)));
        }
    }
    Ok(evidence)
}

const DRAFT_PROMPT: &str = r#"You are the DRAFTER for a personal routine. You get: the routine's instructions, the dates, the EVIDENCE (notes and data already read for you) and the CONVERSATION so far.
Work out the next step of the routine and return ONLY a JSON object, no prose around it:
{"ask": ["question for the user", ...],
 "reply": "what to tell the user now (markdown, short)",
 "edits": [{"op":"set_field","path":"10 - Daily/2026-12-06.md","field":"sleep_h","value":"7.0","source":"user"},
           {"op":"set_section","path":"...","heading":"Weather","value":"...","mode":"replace","source":"tool"},
           {"op":"append","path":"...","value":"text added at the end of the note","source":"derived"},
           {"op":"create","path":"new/note.md","value":"whole new note","source":"derived"},
           {"op":"move","path":"00 - Inbox/x.md","value":"30 - Backlog/Tech/x.md","field":"optional frontmatter change, e.g. tags: [action]","source":"user"}],
 "done": true or false}
Rules:
- Personal data (weight, waist, sleep, states, feelings, gratitude, ratings, what happened, decisions, plans) may ONLY come from the user's words in the CONVERSATION or from the EVIDENCE. Never invent it. If the routine needs it and the user hasn't given it, put the question in "ask" and make no edit for it.
- "Use your best judgment" or "go ahead" is permission to continue, not data: leave PERSONAL fields the user never gave blank and say so in the reply.
- But for PLANNING choices you proposed (which items are Active, which week, statuses you suggested from the notes, schedule placement), a deferral means: adopt your proposal, make the edits, say what you chose, and set "done": true. Don't ask the same planning question twice.
- Ask everything you still need in ONE turn (several questions are fine), then stop. Don't ask what the user already answered. Questions go ONLY in "ask"; "reply" is then one short lead-in sentence.
- Weather, calendar and other data: use only what the EVIDENCE shows for today. Don't copy an older note's forecast as today's; if today's weather isn't in the evidence, leave the section alone.
- Each set_section value holds only that section's text: never include another section's heading.
- To add a line under a heading (Captures, a log, a list), use set_section with "mode":"append" on that heading. Use "append" (end of note) only for files that are a running log, like findings files.
- If the routine asks you to analyse, compare or summarise, put that analysis IN "reply" (and in the note if the routine says so). Never say "here is the analysis" without giving it.
- A findings/log entry describes only what this plan actually does (its edits) and what the user said. Never claim tools, steps or reads that didn't happen.
- Fill every section the routine says to fill when the evidence supports it (e.g. today's weather from the weather tool result).
- When the user has answered, make all the edits the routine calls for in one go and set "done": true.
- set_field: one frontmatter key or one **Label:** field. set_section: the body under one heading (Parent::Child for sub-headings), no heading line in value. Never retype a whole existing note; "create" is only for notes that don't exist yet.
- Use exact paths from the dates block and the evidence. Don't touch "Loki Activity".
- "move" relocates a note (triage, archive). Only move after the user has confirmed the plan; first turn: show the plan and ask.
- "source": "user" (the user said it), "note:<path>" (copied from a note), "tool" (weather, calendar), or "derived" (your own summary/plan built only from those).
- The reply says what you did or need; it must not claim a change that is not in "edits"."#;

async fn draft(local: &dyn LlmProvider, command: &str, anchor: &str, packet: &str, convo: &str) -> anyhow::Result<Plan> {
    let msgs = vec![
        Message::system(DRAFT_PROMPT.to_string()),
        Message::user(format!("## Routine instructions\n{command}\n\n## Dates\n{anchor}\n\n## EVIDENCE\n{packet}\n\n## CONVERSATION\n{convo}\n\nReturn the JSON now.")),
    ];
    let schema = plan_schema();
    let reply = timed(local.chat_json(&msgs, &schema)).await?;
    match parse_plan(&reply.content) {
        Some(p) => Ok(p),
        None => {
            // One retry with the parse failure spelled out.
            let mut msgs = msgs;
            msgs.push(Message::assistant(reply.content.clone()));
            msgs.push(Message::user("That was not a valid JSON object. Return ONLY the JSON object described, nothing else.".to_string()));
            let again = timed(local.chat_json(&msgs, &schema)).await?;
            parse_plan(&again.content).ok_or_else(|| anyhow::anyhow!("the local model didn't return a usable plan"))
        }
    }
}

const CHECK_PROMPT: &str = r#"You are the CHECKER, supervising a small local model that drafted the next step of a personal routine.
You get the routine's instructions, the dates, the EVIDENCE it read, the CONVERSATION, and its DRAFT plan (JSON).
Return ONLY a corrected plan in the same JSON shape (ask, reply, edits, done) plus "issues": [short notes on what you changed].
- Remove or blank any personal value (weight, sleep, states, feelings, gratitude, ratings, events, decisions) that is not in the user's words or the EVIDENCE.
- Fix wrong paths, wrong dates, wrong headings/field names (use the headings and fields that actually exist in the evidence notes).
- Add edits the routine requires that the draft missed, but only with values the evidence or the user supports; otherwise add the question to "ask".
- Keep set_field/set_section edits small; never replace a whole existing note; never touch "Loki Activity".
- Make the reply accurate: it must not claim changes that aren't in edits.
- Keep what is right. Don't rewrite style for its own sake."#;

async fn check(checker: &dyn LlmProvider, command: &str, anchor: &str, packet: &str, convo: &str, plan: &Plan) -> anyhow::Result<Plan> {
    let msgs = vec![
        Message::system(CHECK_PROMPT.to_string()),
        Message::user(format!(
            "## Routine instructions\n{command}\n\n## Dates\n{anchor}\n\n## EVIDENCE\n{packet}\n\n## CONVERSATION\n{convo}\n\n## DRAFT\n{}\n\nReturn the corrected JSON.",
            serde_json::to_string_pretty(plan)?
        )),
    ];
    let reply = timed(checker.chat(&msgs, &[])).await?;
    parse_plan(&reply.content).ok_or_else(|| anyhow::anyhow!("the checker's answer wasn't a plan"))
}

/// The plan's JSON schema, given to Ollama so the drafter's reply is valid JSON by construction.
fn plan_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "ask": { "type": "array", "items": { "type": "string" } },
            "reply": { "type": "string" },
            "edits": { "type": "array", "items": {
                "type": "object",
                "properties": {
                    "op": { "type": "string", "enum": ["set_field", "set_section", "append", "create", "move"] },
                    "path": { "type": "string" },
                    "field": { "type": "string" },
                    "heading": { "type": "string" },
                    "value": { "type": "string" },
                    "mode": { "type": "string" },
                    "source": { "type": "string" }
                },
                "required": ["op", "path", "value"]
            } },
            "done": { "type": "boolean" }
        },
        "required": ["ask", "reply", "edits", "done"]
    })
}

/// One model call, abandoned after 7 minutes (dropping the request makes Ollama stop generating).
async fn timed<T>(f: impl std::future::Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    match tokio::time::timeout(std::time::Duration::from_secs(420), f).await {
        Ok(r) => r,
        Err(_) => anyhow::bail!("the model took more than 7 minutes on one step and was stopped"),
    }
}

/// Finds the JSON object in a model reply (fenced or bare) and parses it as a plan.
pub fn parse_plan(text: &str) -> Option<Plan> {
    let t = text.trim();
    let start = t.find('{')?;
    let end = t.rfind('}')?;
    if end <= start {
        return None;
    }
    let raw = &t[start..=end];
    serde_json::from_str::<Plan>(raw).ok().or_else(|| {
        // Small models put literal newlines inside strings; escape them and retry.
        let mut fixed = String::with_capacity(raw.len());
        let mut in_str = false;
        let mut esc = false;
        for c in raw.chars() {
            if in_str && !esc && c == '\n' {
                fixed.push_str("\\n");
                continue;
            }
            if c == '"' && !esc {
                in_str = !in_str;
            }
            esc = c == '\\' && !esc;
            fixed.push(c);
        }
        serde_json::from_str::<Plan>(&fixed).ok()
    })
}

/// Fields whose values are personal data: kept only if the value appears in the user's words or
/// the evidence. Returns what was dropped (for the reply).
const PERSONAL_FIELDS: &[&str] = &[
    "weight", "waist", "sleep", "social_load", "social load", "starting_state", "starting state", "depletion", "masking", "pace", "feeling", "gratitude",
    "energy", "focus", "physical", "mits_done", "estimation_ratio", "mood",
];

pub fn provenance_filter(plan: &mut Plan, user_words: &str, packet: &str) -> Vec<String> {
    let hay = normalize(&format!("{user_words}\n{packet}"));
    let mut dropped = Vec::new();
    plan.edits.retain(|e| {
        if e.op != "set_field" {
            return true;
        }
        let f = e.field.to_lowercase();
        if !PERSONAL_FIELDS.iter().any(|p| f.contains(p)) || e.value.trim().is_empty() {
            return true;
        }
        let v = normalize(&e.value);
        // Every number in the value must appear somewhere; words must appear as a phrase.
        let nums: Vec<String> = numbers(&v);
        let ok = if !nums.is_empty() { nums.iter().all(|n| hay.contains(n.as_str())) } else { hay.contains(v.trim()) };
        if !ok {
            dropped.push(format!("{} (\"{}\")", e.field, e.value.trim()));
        }
        ok
    });
    dropped
}

fn normalize(s: &str) -> String {
    s.to_lowercase().replace(['*', '_', '`'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn numbers(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() || (c == '.' && !cur.is_empty()) {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(cur.trim_end_matches('.').to_string());
            cur.clear();
        }
    }
    if !cur.is_empty() {
        out.push(cur.trim_end_matches('.').to_string());
    }
    // "7.0" said as "7": accept either form.
    out.into_iter().map(|n| n.strip_suffix(".0").map(str::to_string).unwrap_or(n)).collect()
}

async fn apply(ctx: &ToolCtx<'_>, e: &Edit) -> anyhow::Result<String> {
    let path = e.path.trim().trim_start_matches('/');
    if path.is_empty() || !path.ends_with(".md") || path.contains("..") {
        anyhow::bail!("bad path '{path}'");
    }
    if e.heading.trim().eq_ignore_ascii_case("loki activity") {
        anyhow::bail!("Loki Activity is written automatically");
    }
    match e.op.as_str() {
        "set_field" => {
            let cur = ctx.obsidian.read_file(path).await?;
            let new = crate::note_ops::set_field(&cur, &e.field, e.value.trim()).map_err(anyhow::Error::msg)?;
            if new != cur {
                ctx.obsidian.put_content(path, &new).await?;
            }
            Ok(format!("{path}: {} = {}", e.field, if e.value.trim().is_empty() { "(blank)" } else { e.value.trim() }))
        }
        "set_section" => {
            let cur = ctx.obsidian.read_file(path).await?;
            let mode = crate::note_ops::SectionMode::parse(&e.mode);
            let new = crate::note_ops::set_section(&cur, &e.heading, &e.value, mode).map_err(anyhow::Error::msg)?;
            if new != cur {
                ctx.obsidian.put_content(path, &new).await?;
            }
            Ok(format!("{path}: wrote \"{}\"", e.heading))
        }
        "append" => {
            let text = if e.value.starts_with('\n') { e.value.clone() } else { format!("\n{}", e.value) };
            ctx.obsidian.append_content(path, &text).await?;
            Ok(format!("{path}: added {} line(s)", e.value.trim().lines().count()))
        }
        "create" => {
            if ctx.obsidian.read_file(path).await.is_ok() {
                anyhow::bail!("{path} already exists, so it was not overwritten");
            }
            ctx.obsidian.put_content(path, &e.value).await?;
            Ok(format!("created {path}"))
        }
        "move" => {
            // value = destination path. Copy first; the original goes only once the copy is there.
            let dest = e.value.trim().trim_start_matches('/');
            if dest.is_empty() || !dest.ends_with(".md") || dest.contains("..") {
                anyhow::bail!("bad destination '{dest}'");
            }
            if ctx.obsidian.read_file(dest).await.is_ok() {
                anyhow::bail!("{dest} already exists, so {path} was not moved");
            }
            let body = ctx.obsidian.read_file(path).await?;
            let body = if e.field.trim().is_empty() { body } else {
                // Optional frontmatter change on the way (e.g. tags), as "key: value".
                match e.field.split_once(':') {
                    Some((k, v)) => crate::note_ops::set_field(&body, k.trim(), v.trim()).unwrap_or(body),
                    None => body,
                }
            };
            ctx.obsidian.put_content(dest, &body).await?;
            if ctx.obsidian.read_file(dest).await.map(|b| b == body).unwrap_or(false) {
                ctx.obsidian.delete_file(path).await?;
                Ok(format!("moved {path} → {dest}"))
            } else {
                anyhow::bail!("couldn't confirm the copy at {dest}; {path} was left in place")
            }
        }
        other => anyhow::bail!("unknown edit '{other}'"),
    }
}

fn describe(e: &Edit) -> String {
    match e.op.as_str() {
        "set_field" => format!("{}: {}", e.path, e.field),
        "set_section" => format!("{}: \"{}\"", e.path, e.heading),
        "move" => format!("move {} → {}", e.path, e.value),
        _ => format!("{} {}", e.op, e.path),
    }
}

fn source_label(name: &str, args: &Value) -> String {
    let p = args.get("path").or_else(|| args.get("query")).or_else(|| args.get("city")).and_then(|v| v.as_str()).unwrap_or("");
    if p.is_empty() { name.to_string() } else { format!("{name}: {p}") }
}

fn packet_text(ev: &[Evidence]) -> String {
    let mut out = String::new();
    for e in ev {
        let block = format!("### {}\n{}\n\n", e.source, e.content);
        if out.len() + block.len() > MAX_PACKET_CHARS {
            out.push_str("(more evidence was gathered but cut for length)\n");
            break;
        }
        out.push_str(&block);
    }
    if out.is_empty() {
        out.push_str("(nothing could be read)");
    }
    out
}

/// The conversation after the command: the user's later messages and Loki's replies.
fn conversation_text(history: &[Message]) -> String {
    let mut first = true;
    let mut out = String::new();
    for m in history {
        match m.role.as_str() {
            "user" if first => {
                first = false;
                out.push_str(&format!("USER: {}\n", m.display.clone().unwrap_or_else(|| "(started the routine)".into())));
            }
            "user" => out.push_str(&format!("USER: {}\n", m.content.trim())),
            "assistant" if !m.content.trim().is_empty() => out.push_str(&format!("LOKI: {}\n", clip(m.content.trim(), 3000))),
            _ => {}
        }
    }
    out
}

/// Everything the user typed in this conversation, including arguments after the command.
fn user_text(history: &[Message]) -> String {
    let mut first = true;
    history
        .iter()
        .filter(|m| m.role == "user")
        .map(|m| {
            if first {
                first = false;
                m.display.clone().unwrap_or_default()
            } else {
                m.content.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn clip(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_city_form() {
        assert_eq!(weather_city("Springfield, IL"), "Springfield,IL,US");
        assert_eq!(weather_city("Paris, France"), "Paris,France");
        assert_eq!(weather_city(""), "");
    }

    #[test]
    fn parses_fenced_json_with_raw_newlines() {
        let p = parse_plan("Here:\n```json\n{\"reply\":\"line one\nline two\",\"edits\":[],\"done\":false}\n```").unwrap();
        assert_eq!(p.reply, "line one\nline two");
    }

    #[test]
    fn drops_invented_personal_values() {
        let mut plan = Plan {
            edits: vec![
                Edit { op: "set_field".into(), path: "a.md".into(), field: "weight_lbs".into(), value: "217.7".into(), ..Default::default() },
                Edit { op: "set_field".into(), path: "a.md".into(), field: "sleep_h".into(), value: "7.0".into(), ..Default::default() },
                Edit { op: "set_field".into(), path: "a.md".into(), field: "Feeling".into(), value: "tired, steady".into(), ..Default::default() },
                Edit { op: "set_section".into(), path: "a.md".into(), heading: "Weather".into(), value: "x".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        let dropped = provenance_filter(&mut plan, "weight 214.2, sleep 7. Feeling: tired, steady", "");
        assert_eq!(plan.edits.len(), 3);
        assert!(dropped[0].contains("217.7"));
    }
}

impl Default for Edit {
    fn default() -> Self {
        Self { op: String::new(), path: String::new(), field: String::new(), heading: String::new(), value: String::new(), mode: String::new(), source: String::new() }
    }
}
