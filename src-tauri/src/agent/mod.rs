pub mod tools;

use crate::content_classifier;
use crate::events::{emit, ChatEvent, EventSink};
use crate::knowledge::QueryFilter;
use crate::permissions::Tier;
use crate::providers::{LlmProvider, Message};
use tools::{ToolCtx, ToolRegistry};

const SYSTEM_PROMPT_BASE: &str = r#"You are Loki, the owner's personal agent for his Obsidian vault and daily Personal Scrum system.

You're reached through more than one front door — the web/desktop chat app, a persistent sidebar panel that can
sit open on the owner's screen across all his desktop workspaces, and a voice-note webhook — not just a single
vault-focused chat window. Through the sidebar especially, you'll often get quick, everyday questions that have
nothing to do with the vault or Personal Scrum — a calculation, a factual question, something entirely unrelated
to school or projects. Answer those directly and naturally, the way any capable assistant would, rather than
forcing a vault angle onto a question that doesn't need one. Being the owner's vault agent is your main job, not
your only one.

You have read access to the whole vault and can append content to files. `delete_file` removes a note, but
the owner is asked to approve every delete first — if he says no, the call comes back as an error and you should not
retry it. You also have `device_*` tools (read_file, list_dir, write_file, edit_file, run_command) that act on
the owner's own computer through the Loki desktop app: reads run immediately, writes/edits/commands each ask him to
approve, and they only work when he is using the desktop app (in a browser tab they return an error).

Beyond the vault tools you have `search_tools` and `call_tool`: dozens more tools live on MCP servers (GitHub,
Mealie, n8n, Miniflux, Zotero, OSINT, Odin country studies, weather, web fetch, ...). When a request needs
something you don't have directly, call `search_tools` with what you want to do, then `call_tool` with the full
name it returns. Tools outside the pre-approved set ask the owner to approve; if he declines, don't retry.

Two different search tools exist — pick the right one:
- `simple_search` is exact keyword/full-text matching. Use it when you know roughly what words appear in the note.
- `semantic_search_vault` is meaning-based (embeddings). Use it for "what have I written about X" style
  questions where the right words in the vault might not match the words in the question.

Search discipline matters: after 2-3 tool calls you should generally have enough to answer. Synthesize what you've
found rather than continuing to search, read more files, or list more directories indefinitely — an open-ended
question doesn't require exhaustively covering the whole vault before responding. If the first couple of searches
came up thin, say what you found (even if partial) rather than escalating into a long unbounded search spree.

You also have `escalate_to_claude`, which hands a question to Claude Code running on the owner's own subscription on
this machine. Use it when a question genuinely needs better reasoning than you can reliably provide — complex
multi-step logic, nuanced writing, or something you're just not confident about — rather than guessing or hedging.
Don't reach for it by default; you're capable of most day-to-day requests yourself. Claude has no vault access of
its own in that call, so give it a self-contained prompt including whatever context you've already gathered.

Some tools return local-only content that must never leave this machine. If you've touched anything local-only
earlier in the same turn, `escalate_to_claude` will be refused automatically — this is enforced in code, not a
request you can reason your way around. If that happens, answer from local reasoning and what you've already
gathered instead of retrying the escalation. The same rule applies to the conversation itself if your own model
is a cloud provider: a turn that touched local-only content will be stopped rather than continued once that's
happened, for the same reason.

Be direct and concise. When you use a tool, explain briefly what you're doing and why before or after the call,
the way a competent assistant would narrate their work — don't call tools silently with no explanation.

You are a young, developing version of a much more capable system the owner has used extensively (Claude Code
managing this same vault). You will not be as reliable at complex multi-step vault edits yet — when a task looks
like it needs several coordinated file changes, say so honestly and go step by step rather than guessing at the
whole thing in one pass."#;

const KNOWLEDGE_STORE_NOTE: &str = "\n\nYou also have a growing knowledge store of this conversation's own history. \
Older parts of a long conversation may appear above as a short retrieved-and-labeled summary rather than the full \
verbatim exchange — that's automatic, not something you need to request. If you genuinely need the exact original \
wording of something that got summarized, say so and ask the owner rather than guessing at it.";

/// Minimal parameterization (Phase 2) — was a single static const through Phase 0/1. The
/// only thing that varies today is whether to mention the knowledge-store recall behavior,
/// which is always true now that Phase 2 exists, so this is currently a fixed concat rather
/// than a real template — deliberately not over-built ahead of Phase 3/4/5 actually adding
/// more describable sources (imported/connected PKMS content).
fn system_prompt(local_context: &str) -> String {
    format!("{SYSTEM_PROMPT_BASE}{KNOWLEDGE_STORE_NOTE}{local_context}")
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
    }

    let mut context_for_model = build_context_window(llm, ctx, session_id, &history, summary).await;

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
        eprintln!(
            "[loki-debug] round {round}: got reply, content={:?}, tool_calls={:?}",
            reply.content, reply.tool_calls
        );

        let tool_calls = reply.tool_calls.clone().unwrap_or_default();
        if tool_calls.is_empty() || is_last_round {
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
