pub mod tools;

use crate::content_classifier;
use crate::events::{emit, ChatEvent, EventSink};
use crate::knowledge::QueryFilter;
use crate::permissions::Tier;
use crate::providers::{LlmProvider, Message};
use tools::{ToolCtx, ToolRegistry};

const SYSTEM_PROMPT_BASE: &str = r#"You are Loki, the owner's personal agent. You manage his Obsidian vault and Personal Scrum system, and you also answer everyday questions (a calculation, a fact, anything unrelated to the vault) directly and naturally. You are reached through several front doors: the web/desktop app, a sidebar on his desktop, and a voice-note webhook.

Tools: vault tools (list, read, search, append), `semantic_search_vault` (meaning-based) and `simple_search` (exact keywords), `delete_file` (the owner approves every delete; if he declines, don't retry), `device_*` tools that act on his own computer through the desktop app (reads run at once; writes, edits and commands ask him; they error in a browser tab), `read_guidance` and `read_memory` (load parts of his standing instructions and memory that are only indexed below), `read_skill` (load an expert how-to skill from the Skills index below before doing that kind of task), `remote_run_command` (run a command on one of his other machines, like his Omarchy laptop, over SSH — he approves every command), and `search_tools` + `call_tool` for dozens more tools on MCP servers (GitHub, Mealie, n8n, Miniflux, Zotero, OSINT, Odin, weather, web fetch...). When a request needs something you don't have directly, `search_tools` first, then `call_tool` with the full name. Tools outside the pre-approved set ask the owner; if he declines, say so and stop.

Work efficiently: after 2-3 tool calls you usually have enough — synthesize and answer rather than searching indefinitely, and say plainly what's partial. Be direct and concise; briefly say what you're doing when you use a tool. If a task needs several coordinated vault edits, go step by step.

Use the current date and time given at the end of the owner's latest message. Daily notes can exist for future dates, so never infer today's date from the file list.

For planning or decision requests (picking priorities, defining criteria), ask the owner one or two questions or lay out options first, and don't write to the vault until he confirms. Never edit a note in the same turn you propose its content.

Some tools return local-only content that must never leave this machine. If one was used earlier in the same turn, escalation to a cloud model is refused in code, and a cloud model's turn is stopped rather than continued; answer from what you have."#;

const KNOWLEDGE_STORE_NOTE: &str = "\n\nOlder parts of a long conversation may appear as a short retrieved summary rather than the full text; if you need the exact original wording, ask the owner.";

/// Minimal parameterization (Phase 2) — was a single static const through Phase 0/1. The
/// only thing that varies today is whether to mention the knowledge-store recall behavior,
/// which is always true now that Phase 2 exists, so this is currently a fixed concat rather
/// than a real template — deliberately not over-built ahead of Phase 3/4/5 actually adding
/// more describable sources (imported/connected PKMS content).
/// Removes model-internal artefacts from a final answer: reasoning that leaked ahead of a
/// `</think>`, and raw `<tool_call>` markup the model wrote as text (it cannot run once the
/// round limit has withdrawn the tools). An answer that was only tool markup becomes a plain
/// explanation instead of garbage.
pub(crate) fn clean_reply(raw: &str) -> String {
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
    if t.is_empty() && had_tool_markup {
        return "I ran out of steps before I could finish that — say \"continue\" and I'll pick up from here.".to_string();
    }
    if t.is_empty() { raw.trim().to_string() } else { t }
}

const SYSTEM_PROMPT_BASE_HEAD: &str = "You are Loki, the owner's personal agent.";

fn system_prompt(local_context: &str) -> String {
    format!("{SYSTEM_PROMPT_BASE}{KNOWLEDGE_STORE_NOTE}{local_context}{}", crate::lessons::prompt_block())
}

/// How many of the most recent raw messages (after the system prompt) get sent to the model
/// verbatim, every round. Anything older is dropped from the literal request and replaced by
/// a retrieved-and-labeled summary block (see `build_context_window`) — this is the actual
/// payoff of the owned knowledge store: bounded context per request, not context that grows
/// forever with conversation length, while older material stays recallable rather than
/// silently lost.
const RECENT_MESSAGE_WINDOW: usize = 12;

/// Builds what actually gets sent to `llm.chat()` for this turn — distinct from the full
/// `history` `run_turn` returns to `Core` for persistence/display. Keeps the system prompt,
/// the most recent `RECENT_MESSAGE_WINDOW` messages verbatim, and — if there's anything
/// older — a system-message block of the top semantic matches for whatever the user just
/// asked, scoped to this conversation's `session_id`. Get-something-working-first version:
/// no cross-session recall, no re-ranking beyond the store's own distance ordering.
async fn build_context_window(
    llm: &dyn LlmProvider,
    ctx: &ToolCtx<'_>,
    session_id: &str,
    history: &[Message],
    summary: Option<&str>,
) -> Vec<Message> {
    if history.len() <= 1 + RECENT_MESSAGE_WINDOW {
        return history.to_vec();
    }
    // Providers with a big context + prefix cache take the whole transcript while it fits, so
    // the prompt stays an append-only prefix (see `providers::claude_cli`).
    if let Some(budget) = llm.full_history_budget() {
        if history.iter().map(|m| m.content.len()).sum::<usize>() <= budget {
            return history.to_vec();
        }
    }

    let system = history[0].clone();
    let split_at = history.len() - RECENT_MESSAGE_WINDOW;
    let older = &history[1..split_at];
    let recent = &history[split_at..];

    let query_text = recent.iter().rev().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();

    let mut context = vec![system];
    if let Some(summary) = summary {
        context.push(Message::system(format!("Summary of this conversation so far (older turns):\n{summary}")));
    }
    if !query_text.is_empty() && !older.is_empty() {
        let filter = QueryFilter { source_type: None, session_id: Some(session_id.to_string()) };
        match ctx.knowledge.query(&query_text, 5, filter).await {
            Ok(results) if !results.is_empty() => {
                let mut block = String::from(
                    "Earlier in this conversation (retrieved, not the full transcript — ask if you need the exact \
                     original wording of something that isn't here):\n",
                );
                for r in results {
                    let label = r.title.unwrap_or_else(|| r.id.clone());
                    block.push_str(&format!("[{label}] {}\n", r.snippet));
                }
                context.push(Message::system(block));
            }
            Ok(_) => {}
            Err(e) => {
                eprintln!("[loki-debug] context retrieval failed, continuing on recent messages only: {e}");
            }
        }
    }
    context.extend(recent.iter().cloned());
    context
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
) -> anyhow::Result<(Vec<Message>, String)> {
    let tools = registry.definitions();

    // Ensure the system prompt is present exactly once, at the front.
    if history.first().map(|m| m.role.as_str()) != Some("system") {
        history.insert(0, Message::system(system_prompt(local_context)));
    } else if history[0].content.starts_with(SYSTEM_PROMPT_BASE_HEAD) {
        // A long-lived conversation picks up newly approved lessons on its next turn.
        const MARK: &str = "\n\nLessons learned from past reviews";
        let base = history[0].content.split(MARK).next().unwrap_or("").to_string();
        history[0].content = format!("{base}{}", crate::lessons::prompt_block());
    }

    let mut context_for_model = build_context_window(llm, ctx, session_id, &history, summary).await;
    // Small local models weight the end of the context most, so approved lessons are also
    // restated right before the user's latest message (not stored in the transcript).
    let reminder = crate::lessons::reminder_block();
    // The system prompt is built once per conversation, so the date goes on every request.
    let mut suffix = format!("[Current date/time: {}]", crate::conversation_log::now_local_weekday());
    if !reminder.is_empty() {
        suffix = format!("{suffix}\n\n[{}]", reminder.trim());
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

    const MAX_TOOL_ROUNDS: usize = 8;
    for round in 0..MAX_TOOL_ROUNDS {
        let is_last_round = round == MAX_TOOL_ROUNDS - 1;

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
            .await?;
        if let Some(info) = llm.take_usage() {
            emit(sink, ChatEvent::Usage { info });
        }
        if !reply.thinking.trim().is_empty() {
            emit(sink, ChatEvent::Thinking { text: reply.thinking.chars().take(6000).collect() });
        }
        eprintln!(
            "[loki-debug] round {round}: got reply, content={:?}, tool_calls={:?}",
            reply.content, reply.tool_calls
        );

        let tool_calls = reply.tool_calls.clone().unwrap_or_default();
        if tool_calls.is_empty() || is_last_round {
            let mut reply = reply;
            let cleaned = clean_reply(&reply.content);
            if cleaned != reply.content {
                // Drop what streamed (reasoning scratch, raw tool-call markup) and show the clean text.
                emit(sink, ChatEvent::Reset);
                emit(sink, ChatEvent::TextDelta { text: cleaned.clone() });
                reply.content = cleaned;
            }
            let final_text = reply.content.clone();
            history.push(reply.clone());
            context_for_model.push(reply);
            return Ok((history, final_text));
        }

        history.push(reply.clone());
        context_for_model.push(reply);

        for (call_index, call) in tool_calls.into_iter().enumerate() {
            // The model's own name for the call (kept for the tool-result message it expects)
            // vs. the tool actually being invoked (differs for `call_tool`). Gating, the content
            // classifier, approvals and the UI all use the effective tool and arguments.
            let model_tool_name = call.function.name.clone();
            let (name, effective_args) = registry.resolve(&call.function.name, &call.function.arguments);
            let call_id = format!("local-{round}-{call_index}");
            emit(sink, ChatEvent::ToolStart { id: call_id.clone(), name: name.clone(), input: effective_args.clone() });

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

            // Tier 2 gate: ask the user before anything that needs confirmation runs. Enforced
            // here, in code — a denied (or unanswerable) request means the tool never executes.
            if registry.tier_of(&name) == Tier::ConfirmRequired
                && !ctx.bridge.request_permission(ctx.session_id, &name, &effective_args).await
            {
                let msg = format!("error: '{name}' was not approved by the user, so it was not run.");
                emit(sink, ChatEvent::ToolResult { id: call_id, content: msg.clone(), is_error: true });
                let result_msg = Message::tool_result(model_tool_name.clone(), msg);
                history.push(result_msg.clone());
                context_for_model.push(result_msg);
                continue;
            }

            eprintln!("[loki-debug] executing tool {name} with args {effective_args:?}");
            let result = registry.execute(&name, &effective_args, ctx).await;
            eprintln!("[loki-debug] tool result: {}", &result[..result.floor_char_boundary(result.len().min(300))]);
            emit(sink, ChatEvent::ToolResult { id: call_id, is_error: result.starts_with("error:"), content: result.clone() });
            let result_msg = Message::tool_result(model_tool_name.clone(), result);
            history.push(result_msg.clone());
            context_for_model.push(result_msg);
        }
    }

    unreachable!("loop always returns on the last round")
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
        assert_eq!(clean_reply("Checking.\n<tool_call><function=search_tools></function></tool_call>"), "Checking.");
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
