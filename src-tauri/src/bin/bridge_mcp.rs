//! `loki-bridge-mcp` — a tiny stdio MCP server that `loki-server` hands to each Claude Code
//! process it spawns (`--mcp-config`). It has no logic of its own: it forwards to
//! `loki-server`'s `/api/v1/bridge/*` endpoints so that, for this turn's session,
//!
//! - `approve` backs `--permission-prompt-tool` (Claude asks, the Loki UI shows Yes/No), and
//! - `device_*` tools let Claude act on the machine the Loki desktop app runs on, and
//! - `start_task` hands longer work to a Loki worker that reports back in this conversation.
//!
//! Configured entirely through env vars set by the spawner: `LOKI_URL`, `LOKI_TOKEN`,
//! `LOKI_SESSION_ID`.
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::transport::stdio;
use rmcp::{tool, tool_handler, tool_router, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
struct ApproveParams {
    tool_name: String,
    input: Value,
    #[serde(default)]
    #[allow(dead_code)]
    tool_use_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ReadParams {
    /// Absolute path, or relative to the home directory.
    path: String,
    /// 1-based first line to return.
    #[serde(default)]
    offset: Option<u64>,
    /// Max lines to return (default 2000).
    #[serde(default)]
    limit: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
struct PathParams {
    path: String,
}

#[derive(Deserialize, JsonSchema)]
struct WriteParams {
    path: String,
    content: String,
}

#[derive(Deserialize, JsonSchema)]
struct EditParams {
    path: String,
    old_string: String,
    new_string: String,
    #[serde(default)]
    replace_all: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct RunParams {
    command: String,
    #[serde(default)]
    cwd: Option<String>,
    /// Default 60, max 300.
    #[serde(default)]
    timeout_secs: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
struct TaskParams {
    /// A short title for the Tasks page, e.g. "Research Bahrain screening".
    title: String,
    /// The complete, self-contained task: what to do, what to read, what to produce and where to save it. The worker sees only this.
    brief: String,
}

#[derive(Deserialize, JsonSchema)]
struct ScheduleParams {
    /// "reminder", "routine" or "watch".
    kind: String,
    /// Short title, e.g. "Call the plumber".
    title: String,
    /// Server local time, exactly one of: "once 2026-12-24 18:00", "daily 07:30", "weekdays 16:45", "weekends 09:00",
    /// "weekly mon,thu 09:00", "every 3 hours" (at least 15 minutes; a watch at least an hour).
    when: String,
    /// For a routine or watch: the complete instructions the worker follows each time. For a reminder: optional detail.
    #[serde(default)]
    what: String,
}

#[derive(Deserialize, JsonSchema)]
struct FindingParams {
    finding: String,
}

#[derive(Deserialize, JsonSchema)]
struct IdParams {
    id: String,
}

#[derive(Deserialize, JsonSchema)]
struct PostParams {
    id: String,
    text: String,
}

#[derive(Deserialize, JsonSchema)]
struct MemoryParams {
    /// "rule" (something he told you to always or never do, in his words), "goal" (something he's working toward) or
    /// "guess" (a pattern you noticed that he hasn't confirmed).
    kind: String,
    /// One sentence; his own words for a rule or goal he stated.
    text: String,
    /// True only when he said it himself in this conversation; otherwise it's kept as inferred until he confirms it.
    said_by_user: bool,
}

#[derive(Deserialize, JsonSchema)]
struct SuggestParams {
    /// The task as he'd write it, starting with a verb.
    title: String,
    /// One short line: why now.
    #[serde(default)]
    why: String,
}

#[derive(Clone)]
struct Bridge {
    http: reqwest::Client,
    url: String,
    token: String,
    session_id: String,
    tool_router: ToolRouter<Self>,
}

impl Bridge {
    fn new() -> anyhow::Result<Self> {
        let var = |k: &str| std::env::var(k).map_err(|_| anyhow::anyhow!("{k} is not set"));
        Ok(Self {
            http: reqwest::Client::new(),
            url: var("LOKI_URL")?.trim_end_matches('/').to_string(),
            token: var("LOKI_TOKEN")?,
            session_id: var("LOKI_SESSION_ID")?,
            tool_router: {
                // The main chat's tools are only offered when Loki says this turn runs in the main chat (`main_chat::tools_on`).
                let mut r = Self::tool_router();
                if std::env::var("LOKI_MAIN_TOOLS").as_deref() != Ok("1") {
                    for t in ["chats_list", "chat_summary", "chat_read", "chat_post", "chat_close"] {
                        r.remove_route(t);
                    }
                }
                // `task_note` only in a task's own thread with shared context on (`agent::tools::task_note_on`).
                if std::env::var("LOKI_TASK_NOTE").as_deref() != Ok("1") {
                    r.remove_route("task_note");
                }
                r
            },
        })
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        let resp = self
            .http
            .post(format!("{}{path}", self.url))
            .bearer_auth(&self.token)
            // Approvals wait on a human, possibly for a long time (the server's own limit applies,
            // default 1 hour); this must outlast it or the helper would deny first.
            .timeout(std::time::Duration::from_secs(3700))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("couldn't reach loki-server: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("loki-server returned {}", resp.status()));
        }
        resp.json().await.map_err(|e| format!("bad response from loki-server: {e}"))
    }

    async fn device(&self, name: &str, input: Value) -> String {
        match self.post("/api/v1/bridge/device", json!({ "session_id": self.session_id, "name": name, "input": input })).await {
            Ok(v) => {
                let content = v["content"].as_str().unwrap_or_default();
                if v["is_error"].as_bool().unwrap_or(false) {
                    format!("error: {content}")
                } else {
                    content.to_string()
                }
            }
            Err(e) => format!("error: {e}"),
        }
    }
}

#[tool_router]
impl Bridge {
    #[tool(name = "approve", description = "Permission prompt: asks the Loki user to approve or deny a tool call.")]
    async fn approve(&self, Parameters(p): Parameters<ApproveParams>) -> String {
        match self
            .post("/api/v1/bridge/permission", json!({ "session_id": self.session_id, "tool_name": p.tool_name, "input": p.input }))
            .await
        {
            Ok(v) => v.to_string(),
            // Fail closed: if the bridge is unreachable the answer is no.
            Err(e) => json!({ "behavior": "deny", "message": e }).to_string(),
        }
    }

    #[tool(
        name = "start_task",
        description = "Hand longer work to a background worker so this chat stays free (research, drafting from several notes, multi-step tool work: anything likely to take more than a minute). The worker gets its own thread with the same tools, rules and approvals, shows its steps on Loki's Tasks page and posts the result back here. Use it when the user says 'in the background' or the job is clearly long; answer quick things yourself."
    )]
    async fn start_task(&self, Parameters(p): Parameters<TaskParams>) -> String {
        match self.post("/api/v1/bridge/task", json!({ "session_id": self.session_id, "title": p.title, "brief": p.brief })).await {
            Ok(v) => v["result"].as_str().map(String::from).unwrap_or_else(|| format!("error: {}", v["error"].as_str().unwrap_or("couldn't start the task"))),
            Err(e) => format!("error: {e}"),
        }
    }

    async fn chats(&self, action: &str, input: Value) -> String {
        match self.post("/api/v1/bridge/chats", json!({ "session_id": self.session_id, "action": action, "input": input })).await {
            Ok(v) => v["result"].as_str().map(String::from).unwrap_or_else(|| format!("error: {}", v["error"].as_str().unwrap_or("failed"))),
            Err(e) => format!("error: {e}"),
        }
    }

    #[tool(name = "chats_list", description = "List the user's other chats that report to this main chat: id, title, where it started, last activity, open tasks, whether it waits on the user and whether it is kept local.")]
    async fn chats_list(&self) -> String {
        self.chats("list", json!({})).await
    }

    #[tool(name = "chat_summary", description = "A short look at one chat that reports to this main chat (its summary and last few turns). Take the id from chats_list. A chat kept on the local model (Money, Mail) shows only its title and status.")]
    async fn chat_summary(&self, Parameters(p): Parameters<IdParams>) -> String {
        self.chats("summary", json!({ "id": p.id })).await
    }

    #[tool(name = "chat_read", description = "Read the recent turns (up to 20) of one chat that reports to this main chat. Take the id from chats_list. A chat kept on the local model (Money, Mail) shows only its title and status.")]
    async fn chat_read(&self, Parameters(p): Parameters<IdParams>) -> String {
        self.chats("read", json!({ "id": p.id })).await
    }

    #[tool(name = "chat_post", description = "Post a message into one of the chats that report to this main chat, and let that chat answer it with its own settings (a Money or Mail chat answers on the local model). The user approves each post. Take the id from chats_list.")]
    async fn chat_post(&self, Parameters(p): Parameters<PostParams>) -> String {
        self.chats("post", json!({ "id": p.id, "text": p.text })).await
    }

    #[tool(name = "chat_close", description = "Close one of the chats that report to this main chat once its work is done: it is marked closed and its open tasks are stopped. The user approves each close.")]
    async fn chat_close(&self, Parameters(p): Parameters<IdParams>) -> String {
        self.chats("close", json!({ "id": p.id })).await
    }

    #[tool(name = "task_note", description = "Add one finding to this task's record as you go (a fact, a decision, a number, a file you made), in one short sentence. The chat that started the task reads the record instead of this whole thread.")]
    async fn task_note(&self, Parameters(p): Parameters<FindingParams>) -> String {
        match self.post("/api/v1/bridge/task_note", json!({ "session_id": self.session_id, "finding": p.finding })).await {
            Ok(v) => v["result"].as_str().map(String::from).unwrap_or_else(|| format!("error: {}", v["error"].as_str().unwrap_or("failed"))),
            Err(e) => format!("error: {e}"),
        }
    }

    async fn schedule(&self, action: &str, input: Value) -> String {
        match self.post("/api/v1/bridge/schedule", json!({ "session_id": self.session_id, "action": action, "input": input })).await {
            Ok(v) => v["result"].as_str().map(String::from).unwrap_or_else(|| format!("error: {}", v["error"].as_str().unwrap_or("failed"))),
            Err(e) => format!("error: {e}"),
        }
    }

    #[tool(
        name = "schedule_create",
        description = "Set a reminder, routine or watch when the user asks ('remind me…', 'every Monday do…', 'keep an eye on…'). A reminder pushes the phone and posts here; a routine runs a background task on its schedule and reports back; a watch checks something and only speaks up when it finds something. The user approves each one. Work out the exact time from today's date first."
    )]
    async fn schedule_create(&self, Parameters(p): Parameters<ScheduleParams>) -> String {
        self.schedule("create", json!({ "kind": p.kind, "title": p.title, "when": p.when, "what": p.what })).await
    }

    #[tool(name = "schedule_list", description = "List the reminders, routines and watches that are set, with ids and next times.")]
    async fn schedule_list(&self) -> String {
        self.schedule("list", json!({})).await
    }

    #[tool(name = "schedule_cancel", description = "Cancel a reminder, routine or watch by its id (from schedule_list). The user approves it.")]
    async fn schedule_cancel(&self, Parameters(p): Parameters<IdParams>) -> String {
        self.schedule("cancel", json!({ "id": p.id })).await
    }

    #[tool(
        name = "memory_note",
        description = "Keep something about the user for later: a rule or goal (in his words, said_by_user true when he said it) or a guess (said_by_user false; it waits for his yes). Never secrets, passwords, account numbers or health details."
    )]
    async fn memory_note(&self, Parameters(p): Parameters<MemoryParams>) -> String {
        match self.post("/api/v1/bridge/memory", json!({ "session_id": self.session_id, "action": "note", "kind": p.kind, "text": p.text, "said_by_user": p.said_by_user })).await {
            Ok(v) => v["result"].as_str().map(String::from).unwrap_or_else(|| format!("error: {}", v["error"].as_str().unwrap_or("failed"))),
            Err(e) => format!("error: {e}"),
        }
    }

    #[tool(name = "memory_list", description = "List the rules, goals and guesses kept about the user, each marked confirmed or inferred.")]
    async fn memory_list(&self) -> String {
        match self.post("/api/v1/bridge/memory", json!({ "session_id": self.session_id, "action": "list" })).await {
            Ok(v) => v["result"].as_str().unwrap_or_default().to_string(),
            Err(e) => format!("error: {e}"),
        }
    }

    #[tool(
        name = "suggest_task",
        description = "Suggest a task the user may want when one clearly follows from the conversation. It shows in his Needs you list with Add / Not now; Add puts it in today's captures. At most one per conversation unless he asks."
    )]
    async fn suggest_task(&self, Parameters(p): Parameters<SuggestParams>) -> String {
        match self.post("/api/v1/bridge/suggest", json!({ "session_id": self.session_id, "title": p.title, "why": p.why })).await {
            Ok(v) => v["result"].as_str().map(String::from).unwrap_or_else(|| format!("error: {}", v["error"].as_str().unwrap_or("failed"))),
            Err(e) => format!("error: {e}"),
        }
    }

    #[tool(name = "device_read_file", description = "Read a text file on the user's computer (the device running the Loki desktop app). Returns numbered lines.")]
    async fn device_read_file(&self, Parameters(p): Parameters<ReadParams>) -> String {
        self.device("device_read_file", json!({ "path": p.path, "offset": p.offset, "limit": p.limit })).await
    }

    #[tool(name = "device_list_dir", description = "List a directory on the user's computer. Directories end with '/'.")]
    async fn device_list_dir(&self, Parameters(p): Parameters<PathParams>) -> String {
        self.device("device_list_dir", json!({ "path": p.path })).await
    }

    #[tool(name = "device_write_file", description = "Create or overwrite a file on the user's computer. The user is asked to approve each write.")]
    async fn device_write_file(&self, Parameters(p): Parameters<WriteParams>) -> String {
        self.device("device_write_file", json!({ "path": p.path, "content": p.content })).await
    }

    #[tool(
        name = "device_edit_file",
        description = "Replace text in an existing file on the user's computer. old_string must match exactly once unless replace_all is true. The user is asked to approve each edit."
    )]
    async fn device_edit_file(&self, Parameters(p): Parameters<EditParams>) -> String {
        self.device(
            "device_edit_file",
            json!({ "path": p.path, "old_string": p.old_string, "new_string": p.new_string, "replace_all": p.replace_all }),
        )
        .await
    }

    #[tool(name = "device_run_command", description = "Run a shell command on the user's computer and return its output. The user is asked to approve each command.")]
    async fn device_run_command(&self, Parameters(p): Parameters<RunParams>) -> String {
        self.device("device_run_command", json!({ "command": p.command, "cwd": p.cwd, "timeout_secs": p.timeout_secs })).await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Bridge {}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let service = Bridge::new()?.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
