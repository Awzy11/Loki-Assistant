use crate::chroma::ChromaClient;
use crate::obsidian::ObsidianClient;
use crate::ollama::{Message, OllamaClient, ToolDef};
use serde_json::json;

const SYSTEM_PROMPT: &str = r#"You are Loki, the owner's personal agent for his Obsidian vault and daily Personal Scrum system.

You have read access to the whole vault and can append content to files. You do NOT have delete access yet —
that capability is deliberately not wired up in this version; if something needs to be deleted, tell the owner
to do it himself for now.

Two different search tools exist — pick the right one:
- `simple_search` is exact keyword/full-text matching. Use it when you know roughly what words appear in the note.
- `semantic_search_vault` is meaning-based (embeddings via Chroma). Use it for "what have I written about X" style
  questions where the right words in the vault might not match the words in the question.

Search discipline matters: after 2-3 tool calls you should generally have enough to answer. Synthesize what you've
found rather than continuing to search, read more files, or list more directories indefinitely — an open-ended
question doesn't require exhaustively covering the whole vault before responding. If the first couple of searches
came up thin, say what you found (even if partial) rather than escalating into a long unbounded search spree.

Be direct and concise. When you use a tool, explain briefly what you're doing and why before or after the call,
the way a competent assistant would narrate their work — don't call tools silently with no explanation.

You are a young, developing version of a much more capable system the owner has used extensively (Claude Code
managing this same vault). You will not be as reliable at complex multi-step vault edits yet — when a task looks
like it needs several coordinated file changes, say so honestly and go step by step rather than guessing at the
whole thing in one pass."#;

fn tool_definitions() -> Vec<ToolDef> {
    vec![
        ToolDef::function(
            "list_files_in_vault",
            "List all files and folders at the root of the vault.",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        ToolDef::function(
            "list_files_in_dir",
            "List files and folders in a specific vault directory.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory path relative to vault root, no leading/trailing slash" }
                },
                "required": ["path"]
            }),
        ),
        ToolDef::function(
            "read_file",
            "Read the full contents of a single file in the vault.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to vault root, e.g. '10 - Daily/2026-08-06.md'" }
                },
                "required": ["path"]
            }),
        ),
        ToolDef::function(
            "append_content",
            "Create a file (if it doesn't exist) or append content to an existing file.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to vault root" },
                    "content": { "type": "string", "description": "Content to append (or full content for a new file)" }
                },
                "required": ["path", "content"]
            }),
        ),
        ToolDef::function(
            "simple_search",
            "Exact keyword/full-text search across the whole vault.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" }
                },
                "required": ["query"]
            }),
        ),
        ToolDef::function(
            "semantic_search_vault",
            "Meaning-based search across the vault via embeddings — finds conceptually related notes even when the wording doesn't match the query.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" }
                },
                "required": ["query"]
            }),
        ),
    ]
}

async fn execute_tool(obsidian: &ObsidianClient, chroma: &ChromaClient, name: &str, args: &serde_json::Value) -> String {
    let result = match name {
        "list_files_in_vault" => obsidian.list_files(None).await.map(|f| json!(f).to_string()),
        "list_files_in_dir" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            obsidian.list_files(Some(path)).await.map(|f| json!(f).to_string())
        }
        "read_file" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            obsidian.read_file(path).await
        }
        "append_content" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or_default();
            obsidian.append_content(path, content).await.map(|_| "ok".to_string())
        }
        "simple_search" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
            obsidian
                .simple_search(query, 100)
                .await
                .map(|results| json!(results).to_string())
        }
        "semantic_search_vault" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
            chroma
                .semantic_search(query, 5)
                .await
                .map(|results| json!(results).to_string())
        }
        other => return format!("error: unknown tool '{other}'"),
    };

    match result {
        Ok(s) => s,
        Err(e) => format!("error: {e}"),
    }
}

/// Runs one full turn: takes the conversation so far (already including the new user
/// message), loops through tool calls until the model produces a plain reply, and
/// returns the updated conversation plus the final assistant text.
pub async fn run_turn(
    ollama: &OllamaClient,
    obsidian: &ObsidianClient,
    chroma: &ChromaClient,
    mut history: Vec<Message>,
) -> anyhow::Result<(Vec<Message>, String)> {
    let tools = tool_definitions();

    // Ensure the system prompt is present exactly once, at the front.
    if history.first().map(|m| m.role.as_str()) != Some("system") {
        history.insert(0, Message::system(SYSTEM_PROMPT));
    }

    const MAX_TOOL_ROUNDS: usize = 8;
    for round in 0..MAX_TOOL_ROUNDS {
        let is_last_round = round == MAX_TOOL_ROUNDS - 1;

        // On the last round, don't offer tools at all — force a synthesized answer from
        // whatever's already been gathered instead of letting the model attempt yet another
        // call and hitting a hard error. Local models are meaningfully more prone to
        // open-ended search sprees than Claude is; degrade gracefully rather than fail.
        let tools_for_round: &[ToolDef] = if is_last_round { &[] } else { &tools };
        if is_last_round {
            history.push(Message::system(
                "You're out of tool-call budget for this turn. Do not attempt another tool call — \
                 answer now using only what you've already found, and say plainly if it's incomplete.",
            ));
        }

        eprintln!("[loki-debug] round {round}: sending {} messages to ollama (tools offered: {})", history.len(), tools_for_round.len());
        let reply = ollama.chat(&history, tools_for_round).await?;
        eprintln!(
            "[loki-debug] round {round}: got reply, content={:?}, tool_calls={:?}",
            reply.content, reply.tool_calls
        );

        let tool_calls = reply.tool_calls.clone().unwrap_or_default();
        if tool_calls.is_empty() || is_last_round {
            let final_text = reply.content.clone();
            history.push(reply);
            return Ok((history, final_text));
        }

        history.push(reply);

        for call in tool_calls {
            eprintln!("[loki-debug] executing tool {} with args {:?}", call.function.name, call.function.arguments);
            let result = execute_tool(obsidian, chroma, &call.function.name, &call.function.arguments).await;
            eprintln!("[loki-debug] tool result: {}", &result[..result.len().min(300)]);
            history.push(Message::tool_result(call.function.name, result));
        }
    }

    unreachable!("loop always returns on the last round")
}
