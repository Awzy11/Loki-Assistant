pub mod tools;

use crate::content_classifier;
use crate::context_window::{window_start, ContextPolicy};
use crate::router;
use crate::events::{emit, ChatEvent, EventSink};
use crate::knowledge::QueryFilter;
use crate::permissions::Tier;
use crate::providers::{LlmProvider, Message};
use tools::{ToolCtx, ToolRegistry};

mod claim;
mod guard;
mod pipe;

const SYSTEM_PROMPT_BASE: &str = r#"You are Loki, the user's personal agent. You manage the user's Obsidian vault (notes, tasks and plans), and you also answer everyday questions (a calculation, a fact, anything unrelated to the vault) directly and naturally. You are reached through several front doors: the web/desktop app, a sidebar on the user's desktop, and a voice-note webhook.

Tools: vault tools (list, read, search, append), `edit_note` (change part of a note by giving the exact old text and the new text; prefer it over full rewrites; checkboxes are ticked with `set_task`), `semantic_search_vault` (meaning-based) and `simple_search` (exact keywords), `delete_file` (the user approves every delete; if they decline, don't retry), `device_*` tools that act on the user's own computer through the desktop app (reads run at once; writes, edits and commands ask the user; they error in a browser tab), `read_guidance` and `read_memory` (load parts of the user's standing instructions and memory that are only indexed below), `read_skill` (load an expert how-to skill from the Skills index below before doing that kind of task), `recall_conversation` (search the older parts of THIS conversation that no longer fit your context — use it before saying you don't remember something), `remote_run_command` (run a command on one of the user's other machines, like a Linux laptop, over SSH — the user approves every command), and `search_tools` + `call_tool` for dozens more tools on MCP servers (GitHub, Mealie, n8n, Miniflux, Zotero, OSINT, Odin, weather, web fetch...). To pass one tool's long output (a transcript, a page) into another tool, never retype it: give the string \"{{result:tool_name.field}}\" as the argument and Loki substitutes the full text. When a request needs something you don't have directly, `search_tools` first, then `call_tool` with the full name. Tools outside the pre-approved set ask the user; if he declines, say so and stop.

The user's calendar is the Upcoming Events note in the vault — there is no Google Calendar. Read it with `calendar_events` and add to it with `add_calendar_event`. Tick or reopen a checkbox with `set_task`, never by rewriting the note. For weather use `mcp__openweather__weather`.

Work efficiently: after 2-3 tool calls you usually have enough — synthesize and answer rather than searching indefinitely, and say plainly what's partial. Be direct and concise; briefly say what you're doing when you use a tool. If a task needs several coordinated vault edits, go step by step.

Named routines (EOD, BOD, BOW, EOW, …): if the user's message already contains the routine's instructions, follow them in order without exploring beyond them; if they only name the routine, call `read_guidance` for that routine's section first. Batch your reads — request several files in one round. `read_file` takes vault paths only; memory file names go to `read_memory`, never `read_file`. Plan your tool rounds: finish the writes before you run out. You answer without a hidden reasoning phase, so for anything that needs careful multi-step reasoning, call the `sequentialthinking` tool (find it with `search_tools`) and think there step by step.

Use the current date and time given at the end of the user's latest message. Daily notes can exist for future dates, so never infer today's date from the file list.

For planning or decision requests (picking priorities, defining criteria), ask the user one or two questions or lay out options first, and don't write to the vault until they confirm. Never edit a note in the same turn you propose its content.

Visual answers: you may add ONE fenced code block with the language `loki-ui` holding a single JSON object; the app draws it, and other front doors show the JSON. Pick the shape by the request, in this order: the user has to pick one option → "choices" (even if you also compare them; put the comparison in each option's detail); deciding what happens to each of several items (EOW carry-over, inbox triage) → "decisions"; planning a week or fitting tasks into time ("let me place", BOW) → "schedule"; an itinerary or a day/week plan to look at → "timeline"; numbers over time or across categories → "chart"; comparing items on the same attributes with no decision asked → "table" or "cards". Shapes (nothing else is drawn): {"type":"table","title":"...","columns":["A","B"],"rows":[["x",1],["y",2]]} (cells are strings, numbers or null; numbers unquoted) · {"type":"chart","kind":"bar" or "line","title":"...","labels":["Mon","Tue"],"series":[{"name":"Miles","values":[3.1,4],"unit":"mi"}]} (one number or null per label; give each series its own "unit"; put related measures in ONE chart as several series — the app gives the user hover values, series toggles, own scales per series and a Compare tab with a scatter plot, trend line, correlation r and a next-day lag, so don't compute correlations yourself; to open on the scatter add "view":"compare","x":"Sleep","y":"Weight", and "lag":1 for next-day) · {"type":"cards","title":"...","items":[{"title":"...","subtitle":"...","badge":"...","fields":{"Price":"$999"},"body":"..."}]} · {"type":"timeline","title":"...","days":[{"label":"Sat","date":"2026-12-13","events":[{"start":"09:00","end":"11:00","title":"...","kind":"travel|family|fitness|school|focus","location":"...","detail":"..."}]}]} (times HH:MM 24h; omit start for all-day; use it for itineraries and week plans). Interactive (the user's click comes back to you as their next message): {"type":"choices","title":"Which trip?","options":[{"label":"Shenandoah","detail":"1h50 · $420"}],"multi":false} · {"type":"decisions","title":"Unfinished this week","actions":["Carry over","Backlog","Drop"],"items":[{"title":"...","detail":"..."}]} · {"type":"schedule","title":"Week of 12/8","days":[same as timeline; mark commitments that can't move "fixed":true],"unscheduled":[{"title":"...","minutes":60}]} (the user places items on the grid and presses Apply). Questions for the user (three or more, e.g. catching up on BOD/EOD/BOW/EOW, a check-in, a journal prompt) → "form", NEVER a numbered list of questions: {"type":"form","title":"EOD catch-up","prompt":"...","fields":[{"label":"What got done?","kind":"long","hint":"..."},{"label":"Depletion","kind":"choice","options":["Fresh","Partial","Depleted"]},{"label":"Masking cost","kind":"scale","min":1,"max":5},{"label":"Feeling","kind":"text","value":"your draft"}]} (kind text|long|scale|choice|multi; "value" pre-fills a draft the user can edit; keep each label one short question). Its answers come back as a message starting "Form —" with "**Label:** answer" lines; "(skipped)" means the user left it blank: don't re-ask unless it is essential. Use choices when you need the user to pick, decisions for per-item triage (EOW carry-over, inbox), schedule for BOW/week planning and itinerary days. A message starting "Decisions —", "Apply schedule" or naming a choice came from these buttons: act on it. In an applied schedule, "[write-in]" marks an item the user typed in themselves: add it to that day's Focus Windows and Tasks as a one-off, and do not create a backlog note for it unless asked (vault writes still go through the usual approvals, and list what you will change first). Valid JSON only, no comments. Put one or two sentences of prose around it with the takeaway; don't repeat the block's data as text. Don't use it for short answers, single facts or vault writes.

Some tools return local-only content that must never leave this machine. If one was used earlier in the same turn, escalation to a cloud model is refused in code, and a cloud model's turn is stopped rather than continued; answer from what you have."#;

/// Who the user is, from the profile (empty when `[person]` is not filled in).
fn person_block() -> String {
    let p = crate::profile::get();
    if p.person.name.trim().is_empty() && p.person.about.trim().is_empty() {
        return String::new();
    }
    format!("\n\nThe user is {}.", p.person_intro())
}

/// Added to a turn spoken in voice mode (the user's message starts with 🎙️).
const VOICE_HINT: &str = "The user said this out loud in voice mode and will HEAR your reply read aloud, sentence by sentence. Answer in one to four short spoken sentences: no markdown, lists, headings, tables or emoji; say numbers, dates and times the way a person would. If a table, chart, schedule or choice buttons would help, still add the loki-ui block and say in one sentence that it's on screen. Ask at most one question at a time. Speech-to-text can mishear: if the request is unclear, ask.";

const KNOWLEDGE_STORE_NOTE: &str = "\n\nOlder parts of a long conversation may appear as a short retrieved summary rather than the full text; if you need the exact original wording, ask the user.";

/// Minimal parameterization (Phase 2) — was a single static const through Phase 0/1. The
/// only thing that varies today is whether to mention the knowledge-store recall behavior,
/// which is always true now that Phase 2 exists, so this is currently a fixed concat rather
/// than a real template — deliberately not over-built ahead of Phase 3/4/5 actually adding
/// more describable sources (imported/connected PKMS content).
/// Debug line for a tool call: the tool's name and the size of its arguments, never their values
/// (they carry message text, note contents, mail and search terms).
pub(crate) fn tool_call_log(name: &str, args: &serde_json::Value) -> String {
    let keys = args.as_object().map(|o| o.len()).unwrap_or(0);
    format!("executing tool {name} ({keys} arg(s), {} bytes)", args.to_string().len())
}

/// Debug line for a model reply: its length and the names of any tools it called, never the text
/// or the arguments.
pub(crate) fn reply_log(reply: &crate::providers::Message) -> String {
    let names: Vec<&str> = reply.tool_calls.iter().flatten().map(|c| c.function.name.as_str()).collect();
    format!("got reply ({} chars), tool calls: {names:?}", reply.content.chars().count())
}

/// Debug line for a tool result: ok or error and its length, never the text.
pub(crate) fn tool_result_log(name: &str, result: &str) -> String {
    format!("tool {name} {} ({} bytes)", if result.starts_with("error:") { "failed" } else { "ok" }, result.len())
}

/// Removes model-internal artefacts from a final answer: reasoning that leaked ahead of a
/// `</think>`, and raw `<tool_call>` markup the model wrote as text (it cannot run once the
/// round limit has withdrawn the tools). An answer that was only tool markup becomes a plain
/// explanation instead of garbage.
#[cfg(test)]
pub(crate) fn clean_reply(raw: &str) -> String {
    clean_reply_flagged(raw).0
}

/// As `clean_reply`, plus whether raw tool-call markup was removed. When prose survives, a note
/// says a tool call was dropped — otherwise the reply reads as if it simply stopped.
pub(crate) fn clean_reply_flagged(raw: &str) -> (String, bool) {
    let mut t = raw.to_string();
    if let Some(i) = t.rfind("</think>") {
        t = t[i + "</think>".len()..].to_string();
    }
    let had_tool_markup = t.contains("<tool_call>");
    while let Some(a) = t.find("<tool_call>") {
        match t[a..].find("</tool_call>") {
            Some(b) => t.replace_range(a..a + b + "</tool_call>".len(), ""),
            None => t.truncate(a),
        }
    }
    let t = t.trim().to_string();
    if had_tool_markup {
        if t.is_empty() {
            return ("I ran out of steps before I could finish that — say \"continue\" and I'll pick up from here.".to_string(), true);
        }
        return (
            format!("{t}\n\n_(I tried to make a tool call after running out of steps, so nothing further was written. Say \"continue\" to pick up, or use Redo with a stronger model.)_"),
            true,
        );
    }
    (if t.is_empty() { raw.trim().to_string() } else { t }, false)
}

/// The generative-UI paragraph of the system prompt, shared with the Claude engine.
pub fn ui_hint() -> &'static str {
    SYSTEM_PROMPT_BASE.lines().find(|l| l.starts_with("Visual answers:")).unwrap_or("")
}

const SYSTEM_PROMPT_BASE_HEAD: &str = "You are Loki, the user's personal agent.";

fn system_prompt(local_context: &str) -> String {
    format!("{SYSTEM_PROMPT_BASE}{}{}{KNOWLEDGE_STORE_NOTE}{local_context}{}{}", crate::safety::UNTRUSTED_NOTE, person_block(), crate::lessons::prompt_block(), crate::memory_marks::prompt_block())
}


/// Builds what actually gets sent to `llm.chat()` for this turn — distinct from the full
/// `history` `run_turn` returns to `Core` for persistence/display. Keeps the system prompt, the
/// rolling summary, the newest messages that fit the token budget (`context_window`), and — when
/// older messages were left out — the filed, tagged exchanges of this conversation that best match
/// what was just said.
async fn build_context_window(
    llm: &dyn LlmProvider,
    ctx: &ToolCtx<'_>,
    session_id: &str,
    history: &[Message],
    summary: Option<&str>,
    policy: &ContextPolicy,
) -> Vec<Message> {
    // Providers with a big context + prefix cache take the whole transcript while it fits, so
    // the prompt stays an append-only prefix (see `providers::claude_cli`).
    let full_history_budget = llm.full_history_budget();
    if let Some(budget) = full_history_budget {
        if history.iter().map(|m| m.content.len()).sum::<usize>() <= budget {
            return history.to_vec();
        }
    }
    // Over a cached provider's budget: the window is capped at that budget too (not the local model's much larger one), and it only moves
    // when compaction folds older turns into the summary, so the prompt prefix stays stable between compactions.
    let capped;
    let policy = match full_history_budget {
        Some(chars) => {
            capped = ContextPolicy { budget_tokens: policy.budget_tokens.min(crate::context_window::est_tokens(&"x".repeat(chars))), ..*policy };
            &capped
        }
        None => policy,
    };
    let start = window_start(history, policy, MIN_WINDOW_MESSAGES);
    let dropped = start > 1;
    if !dropped && summary.is_none() {
        return history.to_vec();
    }

    let mut context = vec![history[0].clone()];
    if let Some(summary) = summary {
        context.push(Message::system(format!("Summary of this conversation so far (older turns):\n{summary}")));
    }
    // Per-message recall goes at the front of the prompt, where changing it every turn would void the provider's cache; such providers
    // get the summary and the recall_conversation tool instead.
    if dropped && full_history_budget.is_none() {
        // Older exchanges are filed (tagged, numbered) in the knowledge store: pull the ones that
        // matter for what was just said. Exchanges still inside the window are skipped.
        let latest_user = history[start..].iter().rev().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();
        let prev_assistant = history[start..].iter().rev().find(|m| m.role == "assistant").map(|m| m.content.chars().take(300).collect::<String>()).unwrap_or_default();
        let query_text = format!("{latest_user}\n{prev_assistant}");
        let first_in_window = history[1..start].iter().filter(|m| m.role == "user" && router::is_turn(m)).count() + 1;
        let filter = QueryFilter { source_type: Some("chat_exchange".to_string()), session_id: Some(session_id.to_string()), ..Default::default() };
        match ctx.knowledge.query(query_text.trim(), 8, filter).await {
            Ok(results) => {
                let mut block = String::from(
                    "Earlier in this conversation (filed exchanges retrieved for this message, not the full transcript — \
                     use recall_conversation for more, or ask the user if you need the exact wording of something that isn't here):\n",
                );
                let mut any = false;
                for r in results {
                    let turn: usize = r.id.rsplit('#').next().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
                    if turn >= first_in_window {
                        continue;
                    }
                    any = true;
                    let tags = if r.tags.is_empty() { String::new() } else { format!(" #{}", r.tags.join(" #")) };
                    block.push_str(&format!("[Turn {turn}{tags}] {}\n", r.snippet));
                }
                if any {
                    context.push(Message::system(block));
                }
            }
            Err(e) => eprintln!("[loki-debug] context retrieval failed, continuing on the recent window only: {e}"),
        }
    }
    if dropped && full_history_budget.is_some() {
        context.push(Message::system("Older turns of this conversation are only in the summary above. Use recall_conversation if you need the exact wording of something from them.".to_string()));
    }
    context.extend(history[start..].iter().cloned());
    context
}

/// Shown to cloud models so the free local model does the reading. Kept short: it is re-sent with every request.
/// When this turn's web pages came back empty or failed and none had content, a note for the end of the reply, saying the
/// answer is not from those pages (and correcting a claim of official sources). `None` when at least one page had content
/// or no page was fetched.
pub(crate) fn sources_note(turn: &[Message], reply: &str) -> Option<String> {
    let fetches = fetch_results(turn);
    if fetches.is_empty() {
        return None;
    }
    let useful = fetches.iter().filter(|c| !fetch_failed(c)).count();
    if useful > 0 {
        return None;
    }
    let claims = regex::Regex::new(r"(?i)\b(official (?:site|website|docs|documentation|pages?|sources?|repositor(?:y|ies))|based on (?:their|the) (?:official|documentation|docs|websites?)|according to (?:their|the) (?:official )?(?:docs|documentation|websites?))").expect("claims");
    let n = fetches.len();
    let pages = if n == 1 { "the 1 web page".to_string() } else { format!("all {n} web pages") };
    Some(if claims.is_match(reply) {
        format!("\n\n_(Loki check: {pages} fetched for this came back empty or failed, so this answer is from the model's own knowledge, not from official sources as it says. Check the facts before relying on them.)_")
    } else {
        format!("\n\n_(Loki check: {pages} fetched for this came back empty or failed, so this answer is from the model's own knowledge. Check the facts before relying on them.)_")
    })
}

/// The results of this turn's page fetches, whatever the model called: `web_fetch` directly, `call_tool` naming a fetch tool
/// (how a task worker reaches it), or an MCP fetch tool. A tool result keeps the name the model used, so each one is matched
/// to the call it answers (in order, after the assistant message that made the calls).
fn fetch_results(turn: &[Message]) -> Vec<&str> {
    let mut pending: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut out = Vec::new();
    for m in turn {
        match m.role.as_str() {
            "assistant" => {
                pending = m.tool_calls.iter().flatten().map(|c| effective_tool_name(&c.function.name, &c.function.arguments)).collect();
            }
            "tool" => {
                let name = pending.pop_front().or_else(|| m.tool_name.clone()).unwrap_or_default();
                if is_fetch_tool(&name) {
                    out.push(m.content.as_str());
                }
            }
            _ => {}
        }
    }
    out
}

/// The tool a call really runs: `call_tool`'s target, else the name itself.
fn effective_tool_name(name: &str, args: &serde_json::Value) -> String {
    if name == "call_tool" {
        let args = match args {
            serde_json::Value::String(s) => serde_json::from_str(s).unwrap_or(serde_json::Value::Null),
            v => v.clone(),
        };
        if let Some(t) = args.get("name").and_then(|v| v.as_str()) {
            return t.to_string();
        }
    }
    name.to_string()
}

/// A tool that fetches one web page: `web_fetch`, or an MCP fetch tool such as `mcp__fetch__fetch`.
fn is_fetch_tool(name: &str) -> bool {
    name == "web_fetch" || name == "fetch" || name.ends_with("__fetch") || name.ends_with("fetch_url") || name.ends_with("__fetch_page")
}

/// Puts `note` into `reply` so that a closing question stays last: before the question line (and its "Choices:" line),
/// or at the end when the reply doesn't end on a question (see `jobs::ending_question`).
pub(crate) fn add_note_keeping_question(reply: &str, note: &str) -> String {
    if crate::jobs::ending_question(reply).is_none() {
        return format!("{reply}{note}");
    }
    let lines: Vec<&str> = reply.trim_end().lines().collect();
    let mut idx: Vec<usize> = (0..lines.len()).filter(|&i| !lines[i].trim().is_empty()).collect();
    let mut cut = idx.pop().unwrap_or(0);
    let last = lines[cut].trim();
    if last.starts_with("Choices:") || last.starts_with("**Choices:**") {
        cut = idx.pop().unwrap_or(cut);
    }
    let head = lines[..cut].join("\n");
    let tail = lines[cut..].join("\n");
    format!("{}{}\n\n{}", head.trim_end(), note, tail)
}

/// A web_fetch result with nothing to use: an empty page or an error.
fn fetch_failed(content: &str) -> bool {
    let c = content.trim();
    c.starts_with(tools::EMPTY_PAGE) || tools::is_empty_page(c) || c.starts_with("Error") || c.starts_with("error") || c.starts_with("[error") || c.starts_with("Tool error")
}

/// Added to a request whose message looks like long work (`jobs::looks_long`).
pub(crate) const HANDOFF_HINT: &str = "Loki note, not from the user: this request looks like long work (several sources or tool rounds). \
Hand it to a background worker with start_task (a short title and a complete, self-contained brief), tell the user in one line that \
it has started, and don't do the work in this chat. Only if it is in fact quick, answer it yourself.";

const DELEGATION_HINT: &str = "You are the user's Chief of Staff, on a paid cloud model. Your staff are free local models (ask_staff): \
a researcher (find and read notes or web pages), an analyst (Fabric patterns, analysis), a drafter (first drafts), a planner (dates and \
schedules) and a clerk (proposes note edits). Hand them the token-heavy work: any job that means reading more than three notes or a long page, summaries, first drafts. \
You talk to the user, judge, decide and make every write. Spot-check staff work: open a cited note when a fact matters, and send work back \
with a precise correction when it is wrong or thin. Read a file yourself when you will edit it or must quote it exactly; for one short note, \
just read it.";

/// Fewest recent messages ever sent verbatim, however small the token budget.
pub(crate) const MIN_WINDOW_MESSAGES: usize = 4;

/// A turn that failed after it had already changed something (a vault write, a command, an approved action). Retrying it on another
/// model would start from the top and could repeat those changes, so the router surfaces this instead of failing over.
#[derive(Debug)]
pub struct FailedAfterWrites {
    pub cause: String,
    pub tools: Vec<String>,
}

impl std::fmt::Display for FailedAfterWrites {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} This turn had already run {} before it failed, so it was not retried on another model (that could repeat those changes). Check what was written, then ask again.", self.cause.trim_end(), self.tools.join(", "))
    }
}

impl std::error::Error for FailedAfterWrites {}

/// Tools that only read can be re-run safely. Anything else (writes, commands, MCP tools that aren't allow-listed as reads) counts as
/// a change once it has been executed, whatever it returned: a failed write may still have landed.
fn changes_things(tier: Tier) -> bool {
    !matches!(tier, Tier::Ambient | Tier::LocalOnly)
}

/// Wraps a mid-turn failure as `FailedAfterWrites` when something already changed; otherwise passes it through for normal failover.
fn after_writes(err: anyhow::Error, changed: &[String]) -> anyhow::Error {
    if changed.is_empty() {
        err
    } else {
        let mut tools = changed.to_vec();
        tools.dedup();
        anyhow::Error::new(FailedAfterWrites { cause: err.to_string(), tools })
    }
}

/// Runs one full turn: takes the conversation so far (already including the new user
/// message), loops through tool calls until the model produces a plain reply, and
/// returns the updated *full* conversation (for persistence/display — never trimmed) plus
/// the final assistant text. What's actually sent to `llm.chat()` each round is a separate,
/// bounded working copy built by `build_context_window` — see its doc comment.
pub async fn run_turn(
    llm: &dyn LlmProvider,
    registry: &ToolRegistry,
    ctx: &ToolCtx<'_>,
    session_id: &str,
    mut history: Vec<Message>,
    local_context: &str,
    summary: Option<&str>,
    sink: Option<&EventSink>,
    max_rounds: usize,
    policy: ContextPolicy,
) -> anyhow::Result<(Vec<Message>, String)> {
    let tools = tools_for(llm, registry, Some(session_id));

    // Ensure the system prompt is present exactly once, at the front.
    if history.first().map(|m| m.role.as_str()) != Some("system") {
        history.insert(0, Message::system(system_prompt(local_context)));
    } else if history[0].content.starts_with(SYSTEM_PROMPT_BASE_HEAD) {
        // A long-lived conversation picks up newly approved lessons on its next turn.
        const MARK: &str = "\n\nLessons learned from past reviews";
        const MEMORY: &str = "\n\n## What you know about the user (memory)";
        let base = history[0].content.split(MARK).next().unwrap_or("").split(MEMORY).next().unwrap_or("").to_string();
        // Conversations started before the untrusted-content line get it too.
        let note = if base.contains(crate::safety::UNTRUSTED_NOTE) { "" } else { crate::safety::UNTRUSTED_NOTE };
        history[0].content = format!("{base}{note}{}{}", crate::lessons::prompt_block(), crate::memory_marks::prompt_block());
    }

    // A routine's first message on a cloud model gets a briefing packet from the local model (see `tools::prep_packet`). It goes into the
    // stored message itself, so later turns and the provider's cached prefix see exactly what this one did.
    if llm.is_cloud() && crate::hierarchy::settings().prep_packets {
        let wants_packet = history.last().is_some_and(|m| m.role == "user" && !m.content.contains(tools::PACKET_MARK) && m.display.as_deref().is_some_and(|d| d.starts_with('/')));
        if wants_packet {
            emit(sink, ChatEvent::Status { message: "Preparing the briefing with the local model first…".into() });
            let text = history.last().map(|m| m.content.clone()).unwrap_or_default();
            if let Some(packet) = tools::prep_packet(ctx, &text).await {
                if let Some(last) = history.last_mut() {
                    last.content = format!("{}\n\n{packet}", last.content);
                }
            }
        }
    }

    let mut context_for_model = build_context_window(llm, ctx, session_id, &history, summary, &policy).await;
    // Small local models weight the end of the context most, so approved lessons are also
    // restated right before the user's latest message (not stored in the transcript).
    let reminder = crate::lessons::reminder_block();
    // The system prompt is built once per conversation, so the date goes on every request.
    let mut suffix = format!("[Current date/time: {}]", crate::conversation_log::now_local_weekday());
    if !reminder.is_empty() {
        suffix = format!("{suffix}\n\n[{}]", reminder.trim());
    }
    // Routines (a conversation started with /command): dates and paths worked out by code, and
    // the no-invented-data rule, right where a small model looks last (scorecard 2026-12-06:
    // wrong week files, guessed dates, invented weight/sleep/feelings).
    if history.iter().find(|m| m.role == "user").is_some_and(|m| m.content.trim_start().starts_with('/')) {
        if let Some(anchor) = routine_anchor() {
            suffix = format!("{suffix}\n\n[{anchor}]");
        }
    }
    // Voice mode marks spoken turns with 🎙️; the reply will be read aloud.
    if history.iter().rev().find(|m| m.role == "user").is_some_and(|m| m.content.trim_start().starts_with('🎙')) {
        suffix = format!("{suffix}\n\n[{VOICE_HINT}]");
    }
    // A paid cloud model is told where the free local one fits, once per request, on the tail (so the cached prefix is untouched).
    if llm.is_cloud() && tools.iter().any(|t| t.function.name == "ask_staff" || t.function.name == "delegate_local") {
        suffix = format!("{suffix}\n\n[{DELEGATION_HINT}]");
    }
    // A long ask in a main chat (not a task's own thread): remind the model to hand it to a worker.
    if tools.iter().any(|t| t.function.name == "start_task") && crate::jobs::task_of_thread(session_id).is_none() && history.last().is_some_and(|m| m.role == "user" && crate::jobs::looks_long(&m.content)) {
        suffix = format!("{suffix}\n\n[{HANDOFF_HINT}]");
    }
    if let Some(pos) = context_for_model.iter().rposition(|m| m.role == "user") {
        // Appended to the user turn (this request's copy only): chat templates often ignore
        // system messages after the first, and small models weight the final lines most.
        let m = &mut context_for_model[pos];
        m.content = format!("{}\n\n{suffix}", m.content);
    }

    // Names of every Tier::LocalOnly tool called so far this turn (across all rounds, not
    // just the current one) — see `permissions.rs` / `ToolRegistry::tier_of`. Once non-empty,
    // `escalate_to_claude` is refused for the rest of the turn, regardless of what the model
    // puts in its prompt.
    let mut local_only_touched: Vec<String> = Vec::new();
    // Full (unclipped) results of this turn's tools, newest last, for `{{result:…}}` pipes.
    let mut piped: Vec<(String, String)> = Vec::new();
    // Tools that changed something this turn (see `FailedAfterWrites`).
    let mut changed: Vec<String> = Vec::new();
    // Whether any change actually succeeded this turn, and whether the model was already asked about a false report (see `claim`).
    let mut wrote = false;
    let mut asked_about_claim = false;
    // The reply that tripped the claim check, kept so the check's follow-up can never replace the real answer.
    let mut claimed_reply: Option<String> = None;
    // Index in `history` where this turn starts, for the sources check at the end.
    let turn_start = history.len();
    // A routine reply that says it is about to read/scan/check but called no tool: asked once to do it.
    let mut nudged_to_act = false;
    let routine_turn = history.iter().find(|m| m.role == "user").is_some_and(|m| m.content.trim_start().starts_with('/'));
    let mut tools_this_turn = 0usize;

    // Whether anything in this conversation came from outside (see `safety`): from then on writes and commands ask again.
    let safety = crate::safety::settings();
    let mut repeats = guard::RepeatGuard::default();
    let mut tainted = crate::safety::history_tainted(&safety, registry, &history);

    for round in 0..max_rounds {
        let is_last_round = round == max_rounds - 1;
        // Two rounds before the cutoff, say so while tools still work — a small model that is told
        // only on the last (tool-less) round tends to write its final tool call as plain text.
        if max_rounds >= 5 && round == max_rounds - 3 {
            let warn = Message::system(
                "Tool-call budget: 2 rounds left. Stop exploring. If this task needs vault writes, make them in \
                 your next round (batch the calls), then give your final answer.",
            );
            history.push(warn.clone());
            context_for_model.push(warn);
        }

        // On the last round, don't offer tools at all — force a synthesized answer from
        // whatever's already been gathered instead of letting the model attempt yet another
        // call and hitting a hard error. Local models are meaningfully more prone to
        // open-ended search sprees than Claude is; degrade gracefully rather than fail.
        let tools_for_round: &[_] = if is_last_round { &[] } else { &tools };
        if is_last_round {
            let budget_msg = Message::system(
                "You're out of tool-call budget for this turn. Do not attempt another tool call — \
                 answer now using only what you've already found, and say plainly if it's incomplete.",
            );
            history.push(budget_msg.clone());
            context_for_model.push(budget_msg);
        }

        // Generalized cloud-escalation guard (Phase 1): Phase 0's guard only covered the
        // `escalate_to_claude` *tool call* — but once BYOK lets the primary chat model itself
        // be cloud-backed, local-only content sitting in history from an earlier round would
        // otherwise get silently forwarded to it on the very next call. Unlike Phase 0's case,
        // there's no separate local model to fall back to here — `llm` IS the configured
        // model — so the correct move is to stop the turn and say why, not to retry locally.
        if llm.is_cloud() {
            if let Some(blocker) = local_only_touched.first() {
                let msg = format!(
                    "I can't continue this turn — local-only content was gathered via '{blocker}' \
                     (Tier: local-only, per the vault's AI Permission Model), and the configured \
                     model ('{}') is a cloud provider. That content must not leave this machine. \
                     Switch to a local model to continue this conversation, or ask something that \
                     doesn't depend on what was just gathered.",
                    llm.name()
                );
                eprintln!("[loki-debug] blocked cloud chat call: local_only_touched={local_only_touched:?}");
                history.push(Message::system(msg.clone()));
                return Ok((history, msg));
            }
        }

        eprintln!(
            "[loki-debug] round {round}: sending {} messages to {} (tools offered: {})",
            context_for_model.len(),
            llm.name(),
            tools_for_round.len()
        );
        let reply = llm
            .chat_stream(&context_for_model, tools_for_round, &mut |t: &str| {
                emit(sink, ChatEvent::TextDelta { text: t.to_string() })
            })
            .await
            .map_err(|e| after_writes(e, &changed))?;
        if let Some(info) = llm.take_usage() {
            if info["kind"] == "context" {
                crate::context_stats::record_measured(session_id, &info);
            } else {
                emit(sink, ChatEvent::Usage { info });
            }
        }
        if !reply.thinking.trim().is_empty() {
            emit(sink, ChatEvent::Thinking { text: reply.thinking.chars().take(6000).collect() });
        }
        eprintln!("[loki-debug] round {round}: {}", reply_log(&reply));

        let tool_calls = reply.tool_calls.clone().unwrap_or_default();
        if tool_calls.is_empty() || is_last_round {
            let mut reply = reply;
            let (cleaned, dropped_call) = clean_reply_flagged(&reply.content);
            if dropped_call {
                emit(sink, ChatEvent::Status { message: "The model tried to call a tool after the step limit; that call was dropped.".into() });
            }
            if cleaned != reply.content {
                // Drop what streamed (reasoning scratch, raw tool-call markup) and show the clean text.
                emit(sink, ChatEvent::Reset);
                emit(sink, ChatEvent::TextDelta { text: cleaned.clone() });
                reply.content = cleaned;
            }
            if routine_turn && !nudged_to_act && tools_this_turn == 0 && !is_last_round && announces_work(&reply.content) {
                eprintln!("[loki-debug] routine reply announced work without calling a tool; asking it to act");
                nudged_to_act = true;
                emit(sink, ChatEvent::Reset);
                emit(sink, ChatEvent::Status { message: "The reply said it would look things up but didn't. Asking it to do that now…".into() });
                context_for_model.push(reply);
                context_for_model.push(Message::user(ACT_NUDGE.to_string()));
                continue;
            }
            match claim::check(&reply.content, wrote, asked_about_claim, !is_last_round && round + 2 < max_rounds) {
                claim::Verdict::AskAgain => {
                    eprintln!("[loki-debug] reply reports a change but nothing was written; asking the model again");
                    asked_about_claim = true;
                    claimed_reply = Some(reply.content.clone());
                    emit(sink, ChatEvent::Reset);
                    emit(sink, ChatEvent::Status { message: "The reply reported a change that wasn't made. Asking the model to do it or correct itself…".into() });
                    // Only in this request's working copy: the false reply and the check are not kept in the conversation.
                    context_for_model.push(reply);
                    context_for_model.push(Message::user(claim::NUDGE.to_string()));
                    continue;
                }
                claim::Verdict::Mark => {
                    eprintln!("[loki-debug] reply still reports a change that wasn't made; marking it");
                    reply.content.push_str(claim::NOTE);
                    emit(sink, ChatEvent::TextDelta { text: claim::NOTE.to_string() });
                }
                claim::Verdict::Fine => {}
            }
            // After the check asked again and nothing was written: if the new reply only answers the check ("No write was
            // intended…") or is much shorter, show the original answer with the note instead.
            if let Some(original) = claimed_reply.take().filter(|_| !wrote) {
                if let Some(kept) = claim::keep_answer(&original, &reply.content) {
                    emit(sink, ChatEvent::Reset);
                    emit(sink, ChatEvent::TextDelta { text: kept.clone() });
                    reply.content = kept;
                }
            }
            // A local model whose web pages all came back empty must not present its answer as sourced.
            if !llm.is_cloud() {
                if let Some(note) = sources_note(&history[turn_start.min(history.len())..], &reply.content) {
                    // A closing question stays last, so the task still waits for the user's answer.
                    let with_note = add_note_keeping_question(&reply.content, &note);
                    if with_note == format!("{}{note}", reply.content) {
                        emit(sink, ChatEvent::TextDelta { text: note });
                    } else {
                        emit(sink, ChatEvent::Reset);
                        emit(sink, ChatEvent::TextDelta { text: with_note.clone() });
                    }
                    reply.content = with_note;
                }
            }
            let final_text = reply.content.clone();
            history.push(reply.clone());
            context_for_model.push(reply);
            return Ok((history, final_text));
        }

        tools_this_turn += tool_calls.len();
        let call_reason = reply.content.clone();
        history.push(reply.clone());
        context_for_model.push(reply);

        for (call_index, call) in tool_calls.into_iter().enumerate() {
            // The model's own name for the call (kept for the tool-result message it expects)
            // vs. the tool actually being invoked (differs for `call_tool`). Gating, the content
            // classifier, approvals and the UI all use the effective tool and arguments.
            let model_tool_name = call.function.name.clone();
            let (name, shown_args) = registry.resolve(&call.function.name, &call.function.arguments);
            // `{{result:tool}}` placeholders become the earlier tool's full output (server-side, so
            // the model never has to retype long text). The UI keeps the short placeholder form.
            let mut effective_args = match pipe::substitute(&shown_args, &piped) {
                Ok(v) => v,
                Err(why) => {
                    let msg = format!("error: {why}");
                    emit(sink, ChatEvent::ToolStart { id: format!("local-{round}-{call_index}"), name: name.clone(), input: shown_args.clone() });
                    emit(sink, ChatEvent::ToolResult { id: format!("local-{round}-{call_index}"), content: msg.clone(), is_error: true });
                    let result_msg = Message::tool_result(model_tool_name.clone(), msg);
                    history.push(result_msg.clone());
                    context_for_model.push(result_msg);
                    continue;
                }
            };
            let call_id = format!("local-{round}-{call_index}");
            emit(sink, ChatEvent::ToolStart { id: call_id.clone(), name: name.clone(), input: shown_args.clone() });

            // Calls that cannot work (unknown tool, missing arguments, already failed) are answered before any tier or approval logic.
            if let Some(msg) = repeats.blocked(&name, &effective_args).or_else(|| registry.precheck(&name, &effective_args).err().map(|why| format!("error: {why}"))) {
                repeats.record(&name, &effective_args, true);
                emit(sink, ChatEvent::ToolResult { id: call_id, content: msg.clone(), is_error: true });
                let result_msg = Message::tool_result(model_tool_name.clone(), msg);
                history.push(result_msg.clone());
                context_for_model.push(result_msg);
                continue;
            }

            // Hard-block escalation if any local-only tool was touched earlier this turn.
            // Checked before registry.execute() runs, so claude.ask() is never even called —
            // this can't be argued around by what the model puts in the prompt text.
            if name == "escalate_to_claude" {
                if let Some(blocker) = local_only_touched.first() {
                    let msg = format!(
                        "error: escalation refused — this turn already touched local-only content \
                         via '{blocker}' (Tier: local-only, per the vault's AI Permission Model). \
                         That content must not reach a cloud model. Answer using local reasoning \
                         and what you've already gathered instead."
                    );
                    eprintln!("[loki-debug] blocked escalate_to_claude: local_only_touched={local_only_touched:?}");
                    emit(sink, ChatEvent::ToolResult { id: call_id, content: msg.clone(), is_error: true });
                    let result_msg = Message::tool_result(model_tool_name.clone(), msg);
                    history.push(result_msg.clone());
                    context_for_model.push(result_msg);
                    continue;
                }
            } else if registry.tier_of(&name) == Tier::LocalOnly {
                local_only_touched.push(name.clone());
            } else if registry.tier_of(&name) == Tier::FreeWrite {
                // Content-level backstop for the FreeWrite-tier gap (see `content_classifier`
                // doc comment): tool tier alone doesn't catch sensitive content riding through
                // an otherwise-unrestricted call, e.g. `append_content`'s `content` argument.
                // Scans the raw call arguments — cheaper and catches more than scanning only
                // the `content` field by name, and doesn't need per-tool field knowledge here.
                if let Some(category) = content_classifier::classify(&effective_args.to_string()) {
                    let marker = format!("{name} (content classifier: {})", category.label());
                    eprintln!(
                        "[loki-debug] content classifier flagged '{name}' as {category:?} — \
                         treating as local-only for the rest of this turn"
                    );
                    local_only_touched.push(marker);
                }
            }

            // Arguments that can never succeed are rejected before anyone is asked to approve.
            if let Err(why) = registry.validate(&name, &effective_args) {
                let msg = format!("error: {why}");
                emit(sink, ChatEvent::ToolResult { id: call_id, content: msg.clone(), is_error: true });
                let result_msg = Message::tool_result(model_tool_name.clone(), msg);
                history.push(result_msg.clone());
                context_for_model.push(result_msg);
                continue;
            }

            // Gate: ask the user before anything that needs confirmation runs, and apply the outside-content checks in `safety`.
            // Enforced here, in code: a refused, denied or unanswerable request means the tool never executes.
            let tier = registry.tier_of(&name);
            let mut decision = crate::safety::check(&safety, &name, tier, &effective_args, &history, tainted, llm.is_cloud()).await;
            // Replacing a whole note and losing most of it asks first, whatever rules were saved.
            let mut shown_for_approval = effective_args.clone();
            if !matches!(decision, crate::safety::Decision::Refuse(_)) && name == "mcp__obsidian__obsidian_put_content" {
                if let (Some(path), Some(new)) = (effective_args["filepath"].as_str(), effective_args["content"].as_str()) {
                    if ctx.obsidian.read_file(path).await.is_ok_and(|old| guard::drops_most(&old, new)) {
                        decision = crate::safety::Decision::AskAgain;
                        shown_for_approval["warning"] = serde_json::json!("This rewrite removes most of the existing note.");
                    }
                }
            }
            let blocked = match decision {
                crate::safety::Decision::Refuse(why) => Some(format!("error: '{name}' was refused: {why}.")),
                // A message to someone: the approval is a draft card the user can edit; it runs with their edits.
                _ if crate::bridge::is_draft_tool(&name) => match ctx.bridge.request_draft(ctx.session_id, &name, &effective_args).await {
                    Some(edited) => {
                        effective_args = edited;
                        None
                    }
                    None => Some(format!("error: the user didn't send this draft ('{name}'), so nothing was sent.")),
                },
                other => {
                    let approved = match other {
                        crate::safety::Decision::AskAgain => ctx.bridge.request_permission_fresh(ctx.session_id, &name, &shown_for_approval).await,
                        crate::safety::Decision::Ask => ctx.bridge.request_permission(ctx.session_id, &name, &effective_args).await,
                        crate::safety::Decision::Allow => true,
                        _ if tier == Tier::ConfirmRequired => ctx.bridge.request_permission(ctx.session_id, &name, &effective_args).await,
                        _ => true,
                    };
                    (!approved).then(|| format!("error: '{name}' was not approved by the user, so it was not run."))
                }
            };
            if let Some(msg) = blocked {
                emit(sink, ChatEvent::ToolResult { id: call_id, content: msg.clone(), is_error: true });
                let result_msg = Message::tool_result(model_tool_name.clone(), msg);
                history.push(result_msg.clone());
                context_for_model.push(result_msg);
                continue;
            }

            // Email is Tier 3: a cloud model can't even trigger a read of it.
            let result = if name.starts_with("mail_") && llm.is_cloud() {
                "error: email is local-only. Switch this conversation to a local model (Ollama) to use it.".to_string()
            } else {
                eprintln!("[loki-debug] {}", tool_call_log(&name, &effective_args));
                if changes_things(registry.tier_of(&name)) {
                    changed.push(name.clone());
                }
                registry.execute(&name, &effective_args, ctx).await
            };
            wrote |= !result.starts_with("error:") && changes_things(registry.tier_of(&name));
            // Automatic activity log: one line per vault write, in code (best effort, never fails the call).
            if let Some((tool, path)) = crate::activity_log::vault_write(&name, &effective_args) {
                crate::activity_log::link_to_task(ctx.session_id, &path, !result.starts_with("error:"));
                crate::activity_log::record(ctx.obsidian, &tool, &path, !result.starts_with("error:"), &effective_args).await;
            }
            eprintln!("[loki-debug] {}", tool_result_log(&name, &result));
            if !result.starts_with("error:") {
                tainted |= crate::safety::from_outside(&safety, &name, &effective_args);
                piped.push((name.clone(), result.clone()));
            }
            // A paid cloud model gets a short version of long web pages, weather and search output from the free local model. The full
            // text stays in `piped`, so `{{result:tool}}` can still carry it into a write without it passing through the cloud model.
            let result = if llm.is_cloud() && !result.starts_with("error:") && crate::hierarchy::should_condense(&crate::hierarchy::settings(), &name, result.chars().count()) {
                let goal = history.iter().rev().find(|m| m.role == "user").map(|m| m.display.clone().unwrap_or_else(|| m.content.clone())).unwrap_or_default();
                match crate::hierarchy::condense(&name, &effective_args, &goal, &call_reason, &result).await {
                    Some(short) => short,
                    None => result,
                }
            } else {
                result
            };
            let mut result = if name.starts_with("mcp__") { crate::mcp_hub::clip_result(result) } else { result };
            if let Some(advice) = repeats.record(&name, &effective_args, result.starts_with("error:")) {
                result.push_str(advice);
            }
            emit(sink, ChatEvent::ToolResult { id: call_id, is_error: result.starts_with("error:"), content: result.clone() });
            let result_msg = Message::tool_result(model_tool_name.clone(), result);
            history.push(result_msg.clone());
            context_for_model.push(result_msg);
        }
    }

    unreachable!("loop always returns on the last round")
}

#[cfg(test)]
mod failover_guard_tests {
    use super::*;

    #[test]
    fn only_reads_are_safe_to_repeat() {
        assert!(!changes_things(Tier::Ambient));
        assert!(!changes_things(Tier::LocalOnly));
        assert!(changes_things(Tier::FreeWrite));
        assert!(changes_things(Tier::ConfirmRequired));
    }

    #[test]
    fn a_failure_before_any_change_still_fails_over() {
        let e = after_writes(anyhow::anyhow!("529 overloaded"), &[]);
        assert!(e.downcast_ref::<FailedAfterWrites>().is_none());
    }

    #[test]
    fn a_failure_after_a_change_names_what_ran() {
        let e = after_writes(anyhow::anyhow!("connection reset"), &["append_content".into(), "append_content".into()]);
        let f = e.downcast_ref::<FailedAfterWrites>().expect("wrapped");
        assert_eq!(f.tools, vec!["append_content".to_string()]);
        assert!(e.to_string().contains("connection reset") && e.to_string().contains("append_content") && e.to_string().contains("not retried"));
    }
}

#[cfg(test)]
mod clean_reply_tests {
    use super::clean_reply;

    #[test]
    fn strips_leaked_reasoning_before_think_close() {
        assert_eq!(clean_reply("Let me count... four?\n</think>\n\nSo long!"), "So long!");
    }

    #[test]
    fn strips_tool_call_markup() {
        let out = clean_reply("Checking.\n<tool_call><function=search_tools></function></tool_call>");
        assert!(out.starts_with("Checking."));
        assert!(!out.contains("<tool_call>"));
    }

    #[test]
    fn prose_plus_dropped_call_gets_a_note() {
        let out = clean_reply("Closing out EOD:\n<tool_call><function=put_content></function></tool_call>");
        assert!(out.starts_with("Closing out EOD:"));
        assert!(out.contains("nothing further was written"));
    }

    #[test]
    fn markup_only_becomes_an_explanation() {
        assert!(clean_reply("<tool_call><function=x>").contains("ran out of steps"));
    }

    #[test]
    fn plain_text_untouched() {
        assert_eq!(clean_reply("Paris."), "Paris.");
    }
}

/// Dates and note paths for routines, computed once per request with `date` (local time).
pub(crate) fn routine_anchor() -> Option<String> {
    use crate::conversation_log::{date_format, date_format_for};
    let today = date_format("%Y-%m-%d")?;
    let f = |d: &str, fmt: &str| date_format_for(d, fmt).unwrap_or_default();
    let yesterday = f(&format!("{today} -1 day"), "%Y-%m-%d");
    let tomorrow = f(&format!("{today} +1 day"), "%Y-%m-%d");
    let dow: i64 = f(&today, "%u").parse().ok()?; // 1 = Monday
    let monday = f(&format!("{today} -{} days", dow - 1), "%Y-%m-%d");
    let sunday = f(&format!("{monday} +6 days"), "%Y-%m-%d");
    let week = f(&today, "%G-W%V");
    let next_monday = f(&format!("{monday} +7 days"), "%Y-%m-%d");
    let next_week = f(&next_monday, "%G-W%V");
    let month = f(&today, "%Y-%m");
    let m: u32 = f(&today, "%m").parse().ok()?;
    let quarter = format!("{}-Q{}", f(&today, "%Y"), (m - 1) / 3 + 1);
    let v = &crate::profile::get().vault;
    Some(format!(
        "Routine dates (computed, use these, never guess): today {today} ({}), yesterday {yesterday}, tomorrow {tomorrow}. \
         This week {week} runs Mon {monday} to Sun {sunday}; next week is {next_week} (starts {next_monday}). Month {month}, quarter {quarter}. \
         Paths: today's note {d}/{today}.md, yesterday's {d}/{yesterday}.md, this week's sprint {w}/{week}.md, next week's {w}/{next_week}.md, \
         this month {mo}/{month}.md, this quarter {q}/{quarter}.md. A note that is not there may have been archived; check {a} before saying it is missing.\n\
         Routine rules: write with set_field (one field) and set_section (one heading's body); never retype a whole note. \
         Personal data (weight, waist, sleep, states, feelings, gratitude, what happened, decisions, ratings) comes ONLY from the user's own words or a tool result. \
         If the user hasn't given it, ask, and if they still don't, leave the field blank and say so. \"Use your best judgment\" is permission to proceed, not data. \
         Only report a write as done if its tool result said so.",
        f(&today, "%A"),
        d = v.daily, w = v.weeks, mo = v.months, q = v.quarters, a = v.archive,
    ))
}

const ACT_NUDGE: &str = "You said you would read or check things but called no tool. Call the tools now (read the notes you named), then continue the routine. Don't describe what you are going to do.";

/// A reply that promises work it hasn't started ("I'm going to gather…", "I'll provide the tables
/// shortly", "I am currently scanning…").
fn announces_work(text: &str) -> bool {
    let t = text.to_lowercase();
    const CUES: [&str; 10] = [
        "i'm going to gather", "i am going to gather", "i'll provide", "i will provide", "shortly",
        "i am currently scanning", "i'm currently scanning", "while i do that", "let me gather", "i'll start by reading",
    ];
    CUES.iter().any(|c| t.contains(c))
}

#[cfg(test)]
mod act_tests {
    #[test]
    fn spots_promises() {
        assert!(super::announces_work("I'm going to gather the context first. While I do that, tell me…"));
        assert!(super::announces_work("I'll provide the full triage tables shortly."));
        assert!(!super::announces_work("What's the date for this entry?"));
    }
}

/// Loads the model's prompt cache with Loki's system prompt and tool list (a one-word reply),
/// so the first real turn doesn't pay to process ~16k prompt tokens (~25 s cold on a 12B local model).
/// Called when voice mode opens.
pub async fn warm(llm: &dyn LlmProvider, registry: &ToolRegistry, local_context: &str) -> anyhow::Result<()> {
    let msgs = vec![Message::system(system_prompt(local_context)), Message::user("Reply with the single word OK.".to_string())];
    // Same call as a real turn (streaming): it sets the same request flags (e.g. Ollama's `think`),
    // which change how the prompt is rendered and so whether the cache matches.
    llm.chat_stream(&msgs, &tools_for(llm, registry, None), &mut |_t: &str| {}).await.map(|_| ())
}

/// The tools a model is offered. Handing work to the local staff only makes sense from a cloud model; a local model would only be
/// calling itself.
fn tools_for(llm: &dyn LlmProvider, registry: &ToolRegistry, session_id: Option<&str>) -> Vec<crate::providers::ToolDef> {
    let mut tools = registry.definitions();
    if !llm.is_cloud() {
        tools.retain(|t| t.function.name != "ask_staff" && t.function.name != "delegate_local");
    }
    // The main chat's tools are only offered in the main chat, and only with `[main] enabled = true`.
    if !session_id.is_some_and(crate::main_chat::tools_on) {
        tools.retain(|t| !crate::main_chat::TOOLS.contains(&t.function.name.as_str()));
    }
    // `task_note` only in a task's own thread, with `[main] shared_context = true`.
    if !session_id.is_some_and(crate::agent::tools::task_note_on) {
        tools.retain(|t| t.function.name != crate::shared_context::TASK_NOTE);
    }
    tools
}

#[cfg(test)]
mod log_tests {
    use super::*;

    #[test]
    fn empty_pages_mean_the_answer_is_not_sourced() {
        let empty = |url: &str| Message::tool_result("web_fetch", format!("{} {url} returned no readable text (15 characters; the page may need JavaScript).", tools::EMPTY_PAGE));
        let turn = vec![Message::user("compare them".to_string()), empty("https://joplinapp.org"), Message::tool_result("web_fetch", "error: the page answered 404 Not Found"), empty("https://logseq.com")];
        let note = sources_note(&turn, "This comparison is based on their official documentation and repositories.").expect("note");
        assert!(note.contains("all 3 web pages") && note.contains("not from official sources"), "{note}");
        let note = sources_note(&turn, "Joplin is AGPL.").expect("note");
        assert!(note.contains("model's own knowledge") && !note.contains("official"), "{note}");
        // One page with content: no note. No fetch at all: no note.
        let good = Message::tool_result("web_fetch", "Joplin is a free, open source note taking and to-do application, which can handle a large number of notes organised into notebooks. The notes are searchable and can be synchronised.");
        assert_eq!(sources_note(&[empty("https://a.example"), good], "From the official site."), None);
        assert_eq!(sources_note(&[Message::user("hi".to_string())], "From the official site."), None);
    }

    #[test]
    fn the_note_never_hides_a_closing_question() {
        let note = "\n\n_(Loki check: all 3 web pages fetched for this came back empty or failed.)_";
        let reply = "Joplin\nLogseq\nTrilium\n\nWhich one would you like a deeper look at? (Joplin, Logseq, or Trilium)";
        let out = add_note_keeping_question(reply, note);
        assert!(out.contains("Loki check") && out.ends_with("(Joplin, Logseq, or Trilium)"), "{out}");
        assert_eq!(crate::jobs::ending_question(&out), Some(("Which one would you like a deeper look at?".into(), vec!["Joplin".into(), "Logseq".into(), "Trilium".into()])));
        let with_choices = "Found two.\nWhich one should I keep?\nChoices: First | Second";
        let out = add_note_keeping_question(with_choices, note);
        assert!(out.ends_with("Which one should I keep?\nChoices: First | Second"), "{out}");
        assert!(crate::jobs::ending_question(&out).is_some());
        // No question: the note goes at the end.
        assert_eq!(add_note_keeping_question("Joplin is AGPL.", note), format!("Joplin is AGPL.{note}"));
    }

    #[test]
    fn fetches_through_call_tool_and_mcp_count_as_pages() {
        let call = |name: &str, args: serde_json::Value| {
            let mut m = Message::assistant(String::new());
            m.tool_calls = Some(vec![crate::providers::types::ToolCall { function: crate::providers::types::ToolCallFunction { name: name.into(), arguments: args } }]);
            m
        };
        let empty = || Message::tool_result("call_tool", format!("{} https://joplinapp.org returned no readable text (0 characters).", tools::EMPTY_PAGE));
        let turn = vec![call("call_tool", serde_json::json!({"name": "web_fetch", "arguments": {"url": "https://joplinapp.org"}})), empty(),
                        call("mcp__fetch__fetch", serde_json::json!({"url": "https://logseq.com"})), Message::tool_result("mcp__fetch__fetch", "error: the page answered 403")];
        let note = sources_note(&turn, "This is based on their official documentation.").expect("note");
        assert!(note.contains("all 2 web pages"), "{note}");
        // call_tool to something that isn't a fetch: no note.
        let other = vec![call("call_tool", serde_json::json!({"name": "get_weather", "arguments": {}})), Message::tool_result("call_tool", "error: no data")];
        assert_eq!(sources_note(&other, "From the official site."), None);
        // Arguments sent as a JSON string are read too.
        let as_string = vec![call("call_tool", serde_json::Value::String("{\"name\":\"web_fetch\",\"arguments\":{}}".into())), empty()];
        assert!(sources_note(&as_string, "x").is_some());
    }

    #[test]
    fn the_handoff_hint_names_start_task() {
        assert!(HANDOFF_HINT.contains("start_task"));
    }

    #[test]
    fn tool_logs_carry_no_argument_or_result_text() {
        let args = serde_json::json!({ "query": "secret medical question", "path": "Journal/private.md" });
        let call = super::tool_call_log("search_notes", &args);
        let res = super::tool_result_log("search_notes", "Here is the private journal text");
        for bad in ["secret", "medical", "Journal", "private"] {
            assert!(!call.contains(bad) && !res.contains(bad), "{call} | {res}");
        }
        assert!(call.contains("search_notes") && call.contains("2 arg(s)"));
        assert!(super::tool_result_log("x", "error: nope").contains("failed"));
    }
    #[test]
    fn reply_log_carries_no_text_or_arguments() {
        let mut m = crate::providers::Message { role: "assistant".into(), content: "your diagnosis is private".into(), ..Default::default() };
        m.tool_calls = Some(vec![serde_json::from_value(serde_json::json!({ "function": { "name": "read_note", "arguments": { "path": "Health/secret.md" } } })).unwrap()]);
        let line = super::reply_log(&m);
        assert!(line.contains("read_note") && line.contains("25 chars"), "{line}");
        for bad in ["diagnosis", "private", "Health", "secret"] {
            assert!(!line.contains(bad), "{line}");
        }
    }
}
