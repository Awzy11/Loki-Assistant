use crate::bridge::{self, Bridge};
use crate::claude::ClaudeClient;
use crate::knowledge::{import::vault as vault_import, KnowledgeStore, QueryFilter};
use crate::mcp_hub::McpHub;
use crate::tool_policy::ToolPolicy;
use crate::obsidian::ObsidianClient;
use crate::permissions::Tier;
use crate::providers::{Message, ToolDef};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// Everything a tool might need at call time. Not every tool uses every field —
/// e.g. `escalate_to_claude` only touches `claude`, `semantic_search_vault` only
/// touches `knowledge`. Bundled together so `Tool::execute`'s signature doesn't grow
/// a new positional argument every time a new backend gets wired in.
///
/// `knowledge` is `Arc`, not a borrowed reference, specifically so `ReadFile`/`AppendContent`
/// can clone it into a `tokio::spawn`'d background re-ingest (Phase 3's incremental re-sync)
/// without fighting `ToolCtx`'s own borrow lifetime.
pub struct ToolCtx<'a> {
    pub obsidian: &'a ObsidianClient,
    pub knowledge: Arc<dyn KnowledgeStore>,
    pub claude: &'a ClaudeClient,
    /// For tools that need the client (device tools) and for the Tier-2 confirmation gate.
    pub bridge: &'a Bridge,
    pub session_id: &'a str,
    /// Standing instructions + memory, for `read_guidance` / `read_memory`.
    pub context: &'a crate::local_context::LocalContext,
    pub skills: &'a crate::skills::Skills,
    /// A cloud model may see this turn's tool results (`main_chat` read tools redact for it).
    pub cloud: bool,
}

/// Fire-and-forget re-ingest of one vault note into the knowledge store, used after Loki
/// itself reads or writes a note (Phase 3's incremental re-sync — see the module's tools
/// below). Never blocks the tool call it's triggered from, and never fails it: a slow or
/// unreachable embedding backend shouldn't make a read/append call itself fail, only skip
/// this note's re-indexing for now.
fn spawn_reingest(knowledge: Arc<dyn KnowledgeStore>, path: String, content: String) {
    tokio::spawn(async move {
        if let Err(e) = vault_import::ingest_note_content(knowledge.as_ref(), &path, &content, None).await {
            eprintln!("[loki-debug] background re-ingest of '{path}' failed (non-fatal): {e}");
        }
    });
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn def(&self) -> ToolDef;
    /// The tier this tool is registered at. Note this is NOT the sole source of truth
    /// for `escalate_to_claude`'s behavior — see `ToolRegistry::tier_of`'s doc comment
    /// and `agent::run_turn`'s special-case handling of that one tool name.
    fn tier(&self) -> Tier;
    /// Rejects arguments that can never succeed (e.g. a host that isn't allow-listed) BEFORE the
    /// user is asked to approve the call — nobody should be prompted for something that will be
    /// refused anyway. Default: accept.
    fn validate(&self, _args: &Value) -> Result<(), String> {
        Ok(())
    }
    /// True for the `fs_*` tools (#13) — `Core`/`agent::run_turn` never calls `execute` on
    /// these; the device Loki is talking through (the desktop app) executes them locally and
    /// hands the result back via `/api/v1/chat/tool-result`, since the files these touch live
    /// on whichever machine is running that client, not on `loki-server`'s own machine. See
    /// `agent::run_turn`'s doc comment on `TurnOutcome` for the actual handoff mechanics.
    fn is_client_executed(&self) -> bool {
        false
    }
    /// For a client-executed tool, `agent::run_turn` never calls this — each `fs_*` tool's own
    /// `execute` body just returns an error, as a defensive backstop against a bug that routes
    /// one here anyway.
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String>;
}

/// MCP tools offered to the model directly every turn when `[mcp] pinned_tools` is empty — the
/// vault essentials. Everything else is reached with `search_tools` + `call_tool`, so a turn
/// carries a handful of tool schemas instead of every MCP server's full catalogue (which would
/// not fit a small local model's context).
const DEFAULT_PINNED: &[&str] = &[
    // Loki's own read_file / append_content / simple_search / list_files_* already cover the
    // basics; only the vault tools it lacks are pinned.
    "mcp__obsidian__obsidian_patch_content",
    "mcp__obsidian__obsidian_get_periodic_note",
    // Pinned because models otherwise invent weather tool names.
    WEATHER_TOOL,
    // NDU Digital Commons (JFQ, PRISM, NDU Press, INSS, theses) through the OSINT server's local
    // index. Pinned so the model searches it directly instead of guessing at web pages. Its results
    // are outside content and read-only like every other `mcp__osint__*` tool.
    NDU_SEARCH_TOOL,
];

const NDU_SEARCH_TOOL: &str = "mcp__osint__ndu_search";

const WEATHER_TOOL: &str = "mcp__openweather__weather";

/// The weather server accepts only "c", "f" or "k" and models send words. Fahrenheit when unsaid.
fn weather_args(mut args: Value) -> Value {
    if let Some(m) = args.as_object_mut() {
        let given = m.remove("units").into_iter().chain(m.remove("unit")).find_map(|v| v.as_str().map(|s| s.trim().to_lowercase()));
        let unit = match given.as_deref().map(|s| s.trim_start_matches('°')) {
            Some("c" | "celsius" | "centigrade" | "metric") => "c",
            Some("k" | "kelvin" | "standard") => "k",
            _ => "f",
        };
        m.insert("units".into(), json!(unit));
    }
    args
}

pub struct ToolRegistry {
    tools: HashMap<String, Box<dyn Tool>>,
    mcp: Option<Arc<McpHub>>,
    policy: ToolPolicy,
    pinned: Vec<String>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self { tools: HashMap::new(), mcp: None, policy: ToolPolicy::new(&[]), pinned: Vec::new() }
    }

    /// Registry with Loki's MCP client wired in: discovery/call meta-tools, pinned MCP tools,
    /// and tiers for every `mcp__*` name from `policy`.
    pub fn with_mcp(hub: Arc<McpHub>, policy: ToolPolicy, pinned: Vec<String>) -> Self {
        let mut r = Self::default_registry();
        r.register(Box::new(SearchTools { hub: hub.clone() }));
        r.register(Box::new(CallTool));
        r.pinned = if pinned.is_empty() { DEFAULT_PINNED.iter().map(|s| s.to_string()).collect() } else { pinned };
        r.mcp = Some(hub);
        r.policy = policy;
        r
    }

    /// Adds `remote_run_command` for the allow-listed SSH hosts (no-op when `hosts` is empty).
    pub fn with_remote(mut self, hosts: Vec<String>, preludes: std::collections::HashMap<String, String>) -> Self {
        if !hosts.is_empty() {
            self.register(Box::new(RemoteRun { hosts, preludes }));
        }
        self
    }

    /// Pre-approval argument check; see `Tool::validate`. Unknown tools pass (they fail later).
    pub fn validate(&self, name: &str, args: &Value) -> Result<(), String> {
        self.tools.get(name).map(|t| t.validate(args)).unwrap_or(Ok(()))
    }

    /// Rejects a call that names no real tool or leaves out required arguments, with an error the model can act on.
    pub fn precheck(&self, name: &str, args: &Value) -> Result<(), String> {
        let schema = match (self.tools.get(name), &self.mcp) {
            (Some(t), _) => t.def().function.parameters,
            (None, Some(hub)) if name.starts_with("mcp__") => match hub.tool(name) {
                Some(t) => t.schema,
                None => return Err(self.unknown(name)),
            },
            _ => return Err(self.unknown(name)),
        };
        let missing = super::guard::missing_args(&schema, args);
        if missing.is_empty() {
            return Ok(());
        }
        let all: Vec<&str> = schema["properties"].as_object().map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
        Err(format!("'{name}' was not run: missing required argument(s) {}. It accepts: {}.", missing.join(", "), all.join(", ")))
    }

    fn unknown(&self, name: &str) -> String {
        let mut known: Vec<String> = self.tools.keys().cloned().collect();
        if let Some(hub) = &self.mcp {
            known.extend(hub.tools().into_iter().map(|t| t.full_name));
        }
        let near = super::guard::closest(name, &known);
        if near.is_empty() {
            format!("unknown tool '{name}'. Use search_tools to find the right name.")
        } else {
            format!("unknown tool '{name}'. Did you mean: {}?", near.join(", "))
        }
    }

    /// Unwraps the `call_tool` meta-tool into the tool it actually invokes, so gating, the
    /// content classifier, approval prompts and rules all see the real tool name and arguments.
    pub fn resolve(&self, name: &str, args: &Value) -> (String, Value) {
        let (name, args) = self.unwrap_call(name, args);
        let real = self.tools.contains_key(&name) || self.mcp.as_ref().is_some_and(|h| h.tool(&name).is_some());
        let (name, args) = if real { (name, args) } else { obsidian_alias(&name, args) };
        if name == WEATHER_TOOL {
            return (name, weather_args(args));
        }
        (name, args)
    }

    fn unwrap_call(&self, name: &str, args: &Value) -> (String, Value) {
        if name == "call_tool" {
            if let Some(target) = args.get("name").and_then(|v| v.as_str()) {
                let inner = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
                return (target.to_string(), inner);
            }
        }
        (name.to_string(), args.clone())
    }

    pub fn register(&mut self, tool: Box<dyn Tool>) {
        let name = tool.def().function.name.clone();
        self.tools.insert(name, tool);
    }

    pub fn definitions(&self) -> Vec<ToolDef> {
        let mut defs: Vec<ToolDef> = self.tools.values().map(|t| t.def()).collect();
        if let Some(hub) = &self.mcp {
            for name in &self.pinned {
                if let Some(t) = hub.tool(name) {
                    let desc: String = if t.full_name == WEATHER_TOOL {
                        "Current weather and forecast for a city. units: \"f\" (Fahrenheit, the default here) or \"c\" (Celsius).".to_string()
                    } else {
                        t.description.chars().take(400).collect()
                    };
                    defs.push(ToolDef::function(&t.full_name, &desc, t.schema.clone()));
                }
            }
        }
        defs
    }

    /// Fail-closed, same property `permissions::tier_of` had before this refactor: a tool
    /// name not present in the registry — i.e. registered wrong, or simply forgotten — is
    /// treated as `LocalOnly` rather than `Ambient`. This is the one property that must
    /// survive every future change to how tools get registered.
    pub fn tier_of(&self, name: &str) -> Tier {
        if let Some(t) = self.tools.get(name) {
            return t.tier();
        }
        // MCP tools are tiered by the shared policy (allow-listed = free, else asks). Anything
        // else that isn't registered stays fail-closed.
        if self.mcp.is_some() && name.starts_with("mcp__") {
            return self.policy.tier(name);
        }
        Tier::LocalOnly
    }

    /// Runs a tool and returns its full, unclipped result. `clip` is for what the model reads.
    pub async fn execute(&self, name: &str, args: &Value, ctx: &ToolCtx<'_>) -> String {
        match self.tools.get(name) {
            Some(tool) => match tool.execute(args, ctx).await {
                Ok(s) => s,
                Err(e) => format!("error: {e}"),
            },
            None => match (&self.mcp, name.starts_with("mcp__")) {
                (Some(hub), true) => match hub.call(name, args).await {
                    Ok(s) => s,
                    Err(e) => format!("error: {e}"),
                },
                _ => format!("error: unknown tool '{name}'"),
            },
        }
    }

    /// Drops everything that writes, escalates or needs the client, leaving read-only (Ambient and
    /// LocalOnly) tools. Used for `delegate_local`'s sub-turn.
    pub fn retain_read_only(&mut self) {
        self.tools.retain(|name, t| matches!(t.tier(), Tier::Ambient | Tier::LocalOnly) && !t.is_client_executed() && name != "escalate_to_claude" && name != "delegate_local" && name != "ask_staff" && !crate::main_chat::TOOLS.contains(&name.as_str()));
        self.mcp = None;
    }

    /// The 7 tools Loki v0 already had, ported into the registry unchanged in behavior.
    pub fn default_registry() -> Self {
        let mut r = Self::new();
        r.register(Box::new(ListFilesInVault));
        r.register(Box::new(ListFilesInDir));
        r.register(Box::new(ReadFile));
        r.register(Box::new(AppendContent));
        r.register(Box::new(EditNote));
        r.register(Box::new(SetSection));
        r.register(Box::new(SetField));
        r.register(Box::new(WriteNote));
        r.register(Box::new(CreateFile));
        r.register(Box::new(ShareFile));
        r.register(Box::new(RunPattern));
        r.register(Box::new(SetTask));
        r.register(Box::new(CalendarEvents));
        r.register(Box::new(AddCalendarEvent));
        r.register(Box::new(SimpleSearch));
        r.register(Box::new(SemanticSearchVault));
        r.register(Box::new(RecallConversation));
        r.register(Box::new(TaskNote));
        r.register(Box::new(EscalateToClaude));
        r.register(Box::new(DeleteFile));
        r.register(Box::new(ReadGuidance));
        r.register(Box::new(ReadMemory));
        r.register(Box::new(ReadSkill));
        for tool in DeviceTool::all() {
            r.register(Box::new(tool));
        }
        r
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

struct ListFilesInVault;
#[async_trait]
impl Tool for ListFilesInVault {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "list_files_in_vault",
            "List all files and folders at the root of the vault.",
            json!({ "type": "object", "properties": {}, "required": [] }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, _args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let files = ctx.obsidian.list_files(None).await?;
        Ok(json!(files).to_string())
    }
}

struct ListFilesInDir;
#[async_trait]
impl Tool for ListFilesInDir {
    fn def(&self) -> ToolDef {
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
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
        let files = ctx.obsidian.list_files(Some(path)).await?;
        Ok(json!(files).to_string())
    }
}

struct ReadFile;
#[async_trait]
impl Tool for ReadFile {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "read_file",
            "Read the full contents of a single file in the vault.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to the vault root, e.g. 'Folder/Note.md'" }
                },
                "required": ["path"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
        let content = match ctx.obsidian.read_file(path).await {
            Ok(c) => c,
            // A missing note: show what is actually in that folder, so the next call isn't another guess.
            Err(e) if e.to_string().contains("404") => {
                let folder = path.rsplit_once('/').map(|(f, _)| f);
                let mut names = ctx.obsidian.list_files(folder).await.unwrap_or_default();
                names.reverse();
                names.truncate(40);
                let shown = folder.unwrap_or("the vault root");
                let listing = if names.is_empty() { "nothing (the folder may not exist)".to_string() } else { names.join(", ") };
                anyhow::bail!("there is no note at '{path}'. '{shown}' contains: {listing}. Older notes are often moved to an archive folder; use simple_search if it isn't listed.")
            }
            Err(e) => return Err(e),
        };
        // Opportunistic incremental re-sync (Phase 3): a note becomes searchable the moment
        // Loki reads it, even before a full vault import has run — doesn't add latency to
        // the read itself.
        spawn_reingest(ctx.knowledge.clone(), path.to_string(), content.clone());
        Ok(content)
    }
}

struct AppendContent;
#[async_trait]
impl Tool for AppendContent {
    fn def(&self) -> ToolDef {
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
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
        let content = args.get("content").and_then(|v| v.as_str()).unwrap_or_default();
        ctx.obsidian.append_content(path, content).await?;
        // Incremental re-sync (Phase 3): re-ingest is needed here (not just on read) because
        // this call *changes* the note's content — a stale index entry is actively wrong,
        // not just missing. Uses `read_file` to re-fetch the note's actual full content
        // rather than assuming `content` (the appended fragment) is the whole note.
        if let Ok(full_content) = ctx.obsidian.read_file(path).await {
            spawn_reingest(ctx.knowledge.clone(), path.to_string(), full_content);
        }
        Ok("ok".to_string())
    }
}

/// Ticks or reopens one checkbox. Models fail at this with general note-editing tools.
struct SetTask;
#[async_trait]
impl Tool for SetTask {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "set_task",
            "Tick (complete) or reopen ONE checkbox task that ALREADY EXISTS in a note; only that line changes. It cannot add a task: to add one, write a new '- [ ] ' line with the note editing tools.",
            json!({"type":"object","properties":{
                "task":{"type":"string","description":"The task's text as written after the checkbox, or a unique part of it"},
                "done":{"type":"boolean","description":"true to tick (default), false to reopen"},
                "path":{"type":"string","description":"Note path relative to the vault root; omit for today's daily note"},
                "section":{"type":"string","description":"Heading the task is under, only needed when the same text appears twice"}},"required":["task"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let text = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
        let done = match args.get("done") {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => !s.trim().eq_ignore_ascii_case("false"),
            _ => true,
        };
        let mut path = text("path");
        if path.is_empty() {
            path = crate::activity_log::today_note().ok_or_else(|| anyhow::anyhow!("couldn't work out today's date; give the note path"))?;
        }
        if !path.ends_with(".md") || path.contains("..") {
            anyhow::bail!("path must be a note (.md) inside the vault");
        }
        let note = ctx.obsidian.read_file(&path).await?;
        let (new, line) = crate::note_tasks::set_checkbox(&note, &text("task"), &text("section"), done)
            .map_err(|e| anyhow::anyhow!("{e}. If you meant to ADD a task, set_task can't: use mcp__obsidian__obsidian_patch_content with operation 'append', target_type 'heading', the full heading path as target, and a '- [ ] ' line. Checkboxes in {path}:\n{}", crate::note_tasks::checkbox_lines(&note).join("\n")))?;
        if new == note {
            return Ok(format!("Already {}: {line}", if done { "ticked" } else { "open" }));
        }
        ctx.obsidian.put_content(&path, &new).await?;
        spawn_reingest(ctx.knowledge.clone(), path.clone(), new);
        Ok(format!("Updated in {path}: {line}"))
    }
}

/// The user's calendar is a note in the vault.
struct CalendarEvents;
#[async_trait]
impl Tool for CalendarEvents {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "calendar_events",
            "Read the user's calendar (the Upcoming Events note; there is no Google Calendar). Returns events between two dates. For one day give only 'from'; for the next two weeks give neither.",
            json!({"type":"object","properties":{
                "from":{"type":"string","description":"First date, YYYY-MM-DD; omit for today"},
                "to":{"type":"string","description":"Last date, YYYY-MM-DD; omit for just the 'from' day"}}}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let date = |k: &str| args.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let one_day = date("from").is_some();
        let from = match date("from") {
            Some(d) => d,
            None => crate::conversation_log::date_format("%Y-%m-%d").ok_or_else(|| anyhow::anyhow!("couldn't work out today's date"))?,
        };
        if !crate::extract::is_date(&from) {
            anyhow::bail!("'from' must be YYYY-MM-DD");
        }
        let to = match date("to") {
            Some(d) => d,
            None if one_day => from.clone(),
            None => crate::conversation_log::date_format_for(&format!("{from} +14 days"), "%Y-%m-%d").ok_or_else(|| anyhow::anyhow!("not a real date: {from}"))?,
        };
        if !crate::extract::is_date(&to) {
            anyhow::bail!("'to' must be YYYY-MM-DD");
        }
        let path = crate::extract::events_path();
        let found = crate::extract::events_between(&ctx.obsidian.read_file(&path).await?, &from, &to);
        Ok(if found.is_empty() { format!("No events from {from} to {to} in {path}.") } else { format!("From {path}, {from} to {to}:\n{found}") })
    }
}

struct AddCalendarEvent;
#[async_trait]
impl Tool for AddCalendarEvent {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "add_calendar_event",
            "Add one event to the user's calendar (the Upcoming Events note), in date order. Existing lines are never changed.",
            json!({"type":"object","properties":{
                "date":{"type":"string","description":"YYYY-MM-DD"},
                "title":{"type":"string","description":"Short event name"},
                "time":{"type":"string","description":"e.g. 0900 or 0900–1000"},
                "details":{"type":"string","description":"One line of extra detail"}},"required":["date","title"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    fn validate(&self, args: &Value) -> Result<(), String> {
        match args.get("date").and_then(|v| v.as_str()) {
            Some(d) if crate::extract::is_date(d) => Ok(()),
            _ => Err("add_calendar_event needs 'date' as YYYY-MM-DD".into()),
        }
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let text = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let date = text("date");
        let day = crate::conversation_log::date_format_for(&date, "%A").ok_or_else(|| anyhow::anyhow!("not a real date: {date}"))?;
        let path = crate::extract::events_path();
        let old = ctx.obsidian.read_file(&path).await?;
        let Some(new) = crate::extract::add_event(&old, &date, &day, &text("title"), &text("time"), &text("details")).map_err(|e| anyhow::anyhow!(e))? else {
            return Ok(format!("Already on {date}: {}", text("title")));
        };
        ctx.obsidian.put_content(&path, &new).await?;
        spawn_reingest(ctx.knowledge.clone(), path.clone(), new);
        Ok(format!("Added to {path} on {date} ({day}): {}", text("title")))
    }
}

/// `text` with the single occurrence of `old` replaced by `new`.
fn replace_once(text: &str, old: &str, new: &str) -> Result<String, String> {
    if old.is_empty() {
        return Err("old_text is empty; to add to the end of a note use append_content".into());
    }
    match text.matches(old).count() {
        1 => Ok(text.replacen(old, new, 1)),
        0 => Err("old_text was not found. Read the note and copy the text exactly, including spaces and punctuation".into()),
        n => Err(format!("old_text appears {n} times; include more of the surrounding lines so it matches once")),
    }
}

struct EditNote;
#[async_trait]
impl Tool for EditNote {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "edit_note",
            "Change part of an existing note: replaces old_text (copied exactly from the note, matching once) with new_text. To tick or reopen a checkbox use set_task instead. To insert, pass a nearby line as old_text and that line plus the new ones as new_text.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to vault root" },
                    "old_text": { "type": "string", "description": "Exact text now in the note" },
                    "new_text": { "type": "string", "description": "Text to put in its place" }
                },
                "required": ["path", "old_text", "new_text"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let path = get("path");
        let current = ctx.obsidian.read_file(path).await?;
        let old = get("old_text");
        // Small models "edit" by retyping most of the note and drop sections on the way
        // (scorecard 2026-12-06). Big rewrites go through set_section / set_field instead.
        if old.len() > 1200 && old.len() * 2 > current.len() {
            anyhow::bail!("old_text covers most of the note; change one part at a time with set_section (a heading's body) or set_field (one field) instead");
        }
        let updated = replace_once(&current, old, get("new_text")).map_err(anyhow::Error::msg)?;
        if crate::note_ops::activity_lines(&updated) < crate::note_ops::activity_lines(&current) {
            anyhow::bail!("this edit would delete Loki Activity lines; leave that section alone");
        }
        ctx.obsidian.put_content(path, &updated).await?;
        spawn_reingest(ctx.knowledge.clone(), path.to_string(), updated);
        Ok(format!("edited {path}"))
    }
}

struct SetSection;
#[async_trait]
impl Tool for SetSection {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "set_section",
            "Write the body under one heading of a note, leaving the rest of the note exactly as it is. Use this to fill or update a section (Weather, Stoic Forecast, Focus Windows, End of Day…). heading: its title, or Parent::Child for a sub-heading (Tasks::Home). mode: replace (default; sub-headings are kept), append or prepend. Do not include the heading line in body.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to vault root" },
                    "heading": { "type": "string", "description": "Heading title, e.g. \"Weather\" or \"Tasks::Home\"" },
                    "body": { "type": "string", "description": "The new text under the heading (no heading line)" },
                    "mode": { "type": "string", "enum": ["replace", "append", "prepend"] }
                },
                "required": ["path", "heading", "body"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let path = get("path");
        let heading = get("heading");
        if heading.trim().eq_ignore_ascii_case("loki activity") {
            anyhow::bail!("Loki Activity is written automatically; leave it alone");
        }
        let current = ctx.obsidian.read_file(path).await?;
        let mode = crate::note_ops::SectionMode::parse(get("mode"));
        let updated = crate::note_ops::set_section(&current, heading, get("body"), mode).map_err(anyhow::Error::msg)?;
        if updated == current {
            return Ok(format!("{path}: \"{heading}\" already had that text; nothing changed"));
        }
        ctx.obsidian.put_content(path, &updated).await?;
        spawn_reingest(ctx.knowledge.clone(), path.to_string(), updated);
        Ok(format!("wrote section \"{heading}\" in {path}"))
    }
}

struct SetField;
#[async_trait]
impl Tool for SetField {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "set_field",
            "Set one field of a note, leaving everything else as it is: a frontmatter key (weight_lbs, depletion_state, estimate…) or an inline **Label:** field (Feeling, Gratitude, Morning Weight). One line of text; empty value clears it. Only use values the user gave or a tool returned; never fill a personal field with a guess.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to vault root" },
                    "field": { "type": "string", "description": "Frontmatter key or the label of a **Label:** field" },
                    "value": { "type": "string", "description": "One-line value" }
                },
                "required": ["path", "field", "value"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let path = get("path");
        let current = ctx.obsidian.read_file(path).await?;
        let updated = crate::note_ops::set_field(&current, get("field"), get("value")).map_err(anyhow::Error::msg)?;
        if updated == current {
            return Ok(format!("{path}: {} unchanged", get("field")));
        }
        ctx.obsidian.put_content(path, &updated).await?;
        spawn_reingest(ctx.knowledge.clone(), path.to_string(), updated);
        Ok(format!("set {} in {path}", get("field")))
    }
}

/// Command files written for Claude Code name its Obsidian MCP tools (`obsidian_put_content`,
/// `mcp__obsidian__obsidian_patch_content`, …). Loki has no such server, so a local model either
/// gives up or retypes the note. These names are translated to Loki's own vault tools.
pub fn obsidian_alias(name: &str, args: Value) -> (String, Value) {
    if matches!(name, "mcp__fabric__fabric_run_pattern" | "fabric_run_pattern") {
        let g = |k: &[&str]| k.iter().find_map(|k| args.get(*k).and_then(|v| v.as_str())).unwrap_or_default().to_string();
        return ("run_fabric_pattern".into(), json!({ "pattern": g(&["pattern_name", "pattern"]), "input": g(&["input_text", "input", "text"]) }));
    }
    let short = name.strip_prefix("mcp__obsidian__").unwrap_or(name);
    let Some(op) = short.strip_prefix("obsidian_") else { return (name.to_string(), args) };
    let s = |k: &[&str]| k.iter().find_map(|k| args.get(*k).and_then(|v| v.as_str())).unwrap_or_default().to_string();
    let path = s(&["filepath", "path", "file", "filename"]);
    match op {
        "get_file_contents" => ("read_file".into(), json!({ "path": path })),
        "append_content" => ("append_content".into(), json!({ "path": path, "content": s(&["content", "text"]) })),
        "put_content" => ("write_note".into(), json!({ "path": path, "content": s(&["content", "text"]) })),
        "list_files_in_dir" => ("list_files_in_dir".into(), json!({ "path": s(&["dirpath", "path", "dir"]) })),
        "list_files_in_vault" => ("list_files_in_vault".into(), json!({})),
        "simple_search" | "complex_search" => ("simple_search".into(), json!({ "query": s(&["query", "q"]) })),
        "delete_file" => ("delete_file".into(), json!({ "path": path })),
        "get_periodic_note" => {
            let today = crate::conversation_log::date_format("%Y-%m-%d").unwrap_or_default();
            ("read_file".into(), json!({ "path": format!("{}/{today}.md", crate::profile::get().vault.daily) }))
        }
        "patch_content" => {
            let target = s(&["target"]);
            let content = s(&["content"]);
            match s(&["target_type"]).as_str() {
                "frontmatter" => ("set_field".into(), json!({ "path": path, "field": target, "value": content.trim() })),
                _ => {
                    let mode = match s(&["operation"]).as_str() { "append" => "append", "prepend" => "prepend", _ => "replace" };
                    ("set_section".into(), json!({ "path": path, "heading": target, "body": content, "mode": mode }))
                }
            }
        }
        _ => (name.to_string(), args),
    }
}

struct WriteNote;
#[async_trait]
impl Tool for WriteNote {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "write_note",
            "Create a NEW note with the given full content. Refuses if the note already exists: change an existing note with set_section, set_field or edit_note.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to vault root, ending in .md" },
                    "content": { "type": "string", "description": "The whole note" }
                },
                "required": ["path", "content"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let path = get("path");
        if ctx.obsidian.read_file(path).await.is_ok() {
            anyhow::bail!("{path} already exists; change it one part at a time with set_section (a heading's body) or set_field (one field)");
        }
        ctx.obsidian.put_content(path, get("content")).await?;
        spawn_reingest(ctx.knowledge.clone(), path.to_string(), get("content").to_string());
        Ok(format!("created {path}"))
    }
}

/// Writes a new file (a table, page, chart or document the model produced) and returns markdown that shows it in
/// the chat: images inline, everything else as a file card. Files live 30 days (`crate::files`).
struct CreateFile;
#[async_trait]
impl Tool for CreateFile {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "create_file",
            "Make a file the user can open or download from the chat: a CSV table, a Markdown or text document, an SVG chart or diagram, an HTML page, JSON. Returns markdown; put that markdown in your reply exactly as given, and the chat shows the file (SVG inline, others as a download card). Files are kept 30 days. Use write_note instead for anything that belongs in the vault.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "File name with extension, e.g. \"breach-timeline.csv\" or \"org-chart.svg\"" },
                    "content": { "type": "string", "description": "The whole file as text" }
                },
                "required": ["name", "content"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let f = crate::files::save(get("name"), get("content").as_bytes())?;
        Ok(format!("Created {} ({} bytes). Put this in your reply to show it:\n{}", f.name, f.size, f.markdown()))
    }
}

/// Shows an existing file in the chat: a vault attachment (image, PDF…) or a file under the server's home folder.
/// Keys, tokens and configuration are refused (`crate::files::forbidden`).
struct ShareFile;
#[async_trait]
impl Tool for ShareFile {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "share_file",
            "Show an existing file to the user in the chat: an image, PDF, recording or document from the vault (vault_path) or from the Loki server's home folder (path). Returns markdown; put it in your reply exactly as given. Images display inline; other files appear as a card to open or download. Keys, tokens and config files are refused.",
            json!({
                "type": "object",
                "properties": {
                    "vault_path": { "type": "string", "description": "Path relative to the vault root, e.g. \"Attachments/map.png\"" },
                    "path": { "type": "string", "description": "Path on the Loki server under the home folder, e.g. \"~/Pictures/screenshot.png\"" }
                }
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty());
        let f = if let Some(v) = get("vault_path") {
            let bytes = ctx.obsidian.read_bytes(v).await?;
            crate::files::save(v, &bytes)?
        } else if let Some(p) = get("path") {
            crate::files::share_local(p)?
        } else {
            anyhow::bail!("give vault_path or path");
        };
        Ok(format!("Shared {} ({} KB). Put this in your reply to show it:\n{}", f.name, f.size.div_ceil(1024), f.markdown()))
    }
}

struct RunPattern;
#[async_trait]
impl Tool for RunPattern {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "run_fabric_pattern",
            "Run a Fabric pattern (extract_wisdom, find_logical_fallacies, identify_cognitive_biases, summarize, …) on some text with the local model and return its output. Pass the full text to analyse as input.",
            json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Fabric pattern name, e.g. extract_wisdom" },
                    "input": { "type": "string", "description": "The text to run it on" }
                },
                "required": ["pattern", "input"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let input = get("input");
        if input.trim().is_empty() {
            anyhow::bail!("input is empty: pass the text to analyse");
        }
        let model = crate::server::gateway_model(None).ok_or_else(|| anyhow::anyhow!("no local model configured"))?;
        let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(600)).build()?;
        crate::server::local_with_pattern(&client, input, get("pattern").trim(), &model, None).await.map_err(anyhow::Error::msg)
    }
}

#[cfg(test)]
mod alias_tests {
    use super::*;
    #[test]
    fn maps_obsidian_names() {
        let (n, a) = obsidian_alias("mcp__obsidian__obsidian_patch_content", json!({"filepath":"a.md","operation":"replace","target_type":"heading","target":"Weather","content":"x\n\n"}));
        assert_eq!(n, "set_section");
        assert_eq!(a["heading"], "Weather");
        let (n, a) = obsidian_alias("obsidian_patch_content", json!({"filepath":"a.md","target_type":"frontmatter","target":"pace","content":"Steady"}));
        assert_eq!((n.as_str(), a["field"].as_str()), ("set_field", Some("pace")));
        assert_eq!(obsidian_alias("obsidian_put_content", json!({"filepath":"b.md","content":"c"})).0, "write_note");
        assert_eq!(obsidian_alias("read_file", json!({"path":"x"})).0, "read_file");
        let (n, a) = obsidian_alias("mcp__fabric__fabric_run_pattern", json!({"pattern_name":"extract_wisdom","input_text":"t"}));
        assert_eq!((n.as_str(), a["pattern"].as_str(), a["input"].as_str()), ("run_fabric_pattern", Some("extract_wisdom"), Some("t")));
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    #[test]
    fn replaces_exactly_one_match() {
        assert_eq!(replace_once("- [ ] a\n- [ ] b\n", "- [ ] b", "- [x] b").unwrap(), "- [ ] a\n- [x] b\n");
        assert!(replace_once("a a", "a", "b").unwrap_err().contains("2 times"));
        assert!(replace_once("a", "z", "b").unwrap_err().contains("not found"));
        assert!(replace_once("a", "", "b").is_err());
    }

    #[test]
    fn precheck_catches_unknown_tools_and_missing_arguments() {
        let r = ToolRegistry::default_registry();
        assert!(r.precheck("read_file", &json!({"path":"a.md"})).is_ok());
        assert!(r.precheck("read_file", &json!({})).unwrap_err().contains("path"));
        assert!(r.precheck("read_fil", &json!({})).unwrap_err().contains("read_file"));
    }
}

struct SimpleSearch;
#[async_trait]
impl Tool for SimpleSearch {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "simple_search",
            "Exact keyword/full-text search across the whole vault.",
            json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
        let results = ctx.obsidian.simple_search(query, 100).await?;
        Ok(json!(results).to_string())
    }
}

/// Searches this conversation's filed exchanges (the ones that fell out of the model's context).
struct RecallConversation;
#[async_trait]
impl Tool for RecallConversation {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "recall_conversation",
            "Search the EARLIER parts of this conversation (older than what you can currently see) by meaning. Each hit shows its turn number, time, tags and the exchange text. Use it when the user refers to something said earlier that you can't see.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "What to look for, in plain words." },
                    "scope": { "type": "string", "enum": ["chat", "space", "main"], "description": "Where to look: this chat (the default), this space (its chat and its tasks), or every chat under Main (from the main chat only)." }
                },
                "required": ["query"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
        let scope = crate::shared_context::Scope::parse(args.get("scope").and_then(|v| v.as_str())).map_err(|e| anyhow::anyhow!(e))?;
        let filter = if scope == crate::shared_context::Scope::Chat {
            QueryFilter { source_type: Some("chat_exchange".to_string()), session_id: Some(ctx.session_id.to_string()), ..Default::default() }
        } else {
            // Shared context: other chats this one may read. A cloud model never reaches a chat kept local.
            let core = crate::core::global().ok_or_else(|| anyhow::anyhow!("recall across chats isn't available here"))?;
            let ids = core.recall_scope(ctx.session_id, scope, ctx.cloud).map_err(|e| anyhow::anyhow!(e))?;
            QueryFilter { source_type: Some("chat_exchange".to_string()), session_in: Some(ids), ..Default::default() }
        };
        let results = ctx.knowledge.query(query, 6, filter).await?;
        if results.is_empty() {
            return Ok(if scope == crate::shared_context::Scope::Chat { "Nothing earlier in this conversation matches that (older turns may not be filed yet).".to_string() } else { "Nothing in those chats matches that (older turns may not be filed yet).".to_string() });
        }
        let titles: std::collections::HashMap<String, String> = if scope == crate::shared_context::Scope::Chat { Default::default() } else { crate::session_store::all().into_iter().map(|(id, p)| (id, p.title.unwrap_or_default())).collect() };
        Ok(results
            .into_iter()
            .map(|r| {
                let tags = if r.tags.is_empty() { String::new() } else { format!(" #{}", r.tags.join(" #")) };
                let from = r.session_id.as_ref().filter(|s| *s != ctx.session_id).and_then(|s| titles.get(s)).map(|t| format!(" · from \"{t}\"")).unwrap_or_default();
                format!("[{}{tags}{from}]\n{}", r.title.unwrap_or_else(|| r.id.clone()), r.snippet)
            })
            .collect::<Vec<_>>()
            .join("\n\n"))
    }
}

struct SemanticSearchVault;
#[async_trait]
impl Tool for SemanticSearchVault {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "semantic_search_vault",
            "Meaning-based search across the vault via embeddings — finds conceptually related notes even when the wording doesn't match the query.",
            json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
        let results = ctx.knowledge.query(query, 5, QueryFilter::default()).await?;
        Ok(json!(results).to_string())
    }
}

/// Note: this tool's registered `tier()` is largely academic — `agent::run_turn` special-cases
/// `escalate_to_claude` by name (checking `local_only_touched` before allowing the call) rather
/// than routing it through the generic "is this tool's tier LocalOnly, so mark it touched"
/// branch. That's intentional and preserved from the pre-refactor behavior: calling
/// `escalate_to_claude` itself does not mark local-only-touched for the rest of the turn.
struct EscalateToClaude;
#[async_trait]
impl Tool for EscalateToClaude {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "escalate_to_claude",
            "Hand a question to Claude Code (the user's own Pro subscription, running non-interactively on this machine) when it needs better reasoning than you can reliably provide. Pass a complete, self-contained prompt — Claude has no vault access of its own in this call, so include any relevant context you've already gathered.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "A complete, self-contained question or task for Claude, including any relevant context or vault content you've already gathered." }
                },
                "required": ["prompt"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::LocalOnly
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or_default();
        ctx.claude.ask(prompt).await
    }
}

/// Tier 2: deletes a vault note. Registered now that there is a confirmation gate —
/// `agent::run_turn` asks the user before any `ConfirmRequired` tool executes.
struct DeleteFile;
#[async_trait]
impl Tool for DeleteFile {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "delete_file",
            "Delete a file from the vault. Irreversible; the user is asked to confirm each time.",
            json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "File path relative to vault root" } },
                "required": ["path"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
        ctx.obsidian.delete_file(path).await?;
        Ok(format!("deleted {path}"))
    }
}

/// A tool that runs on the machine the client app is on (files and shell on the desktop), not
/// on `loki-server`'s host. Execution is a round trip through the bridge: the server emits a
/// `device_request` event and the desktop app answers. Writes/commands are `ConfirmRequired`;
/// `agent::run_turn` prompts the user before calling `execute`, so `execute` itself asks the
/// bridge with `confirm = false`.
struct DeviceTool {
    name: &'static str,
    description: &'static str,
    schema: Value,
    tier: Tier,
}

impl DeviceTool {
    fn all() -> Vec<DeviceTool> {
        vec![
            DeviceTool {
                name: "device_read_file",
                description: "Read a text file on the user's computer (the device running the Loki desktop app). Returns numbered lines.",
                schema: json!({"type":"object","properties":{
                    "path":{"type":"string","description":"Absolute path, or relative to the home directory"},
                    "offset":{"type":"integer","description":"1-based first line to return"},
                    "limit":{"type":"integer","description":"Max lines to return (default 2000)"}},"required":["path"]}),
                tier: Tier::Ambient,
            },
            DeviceTool {
                name: "device_list_dir",
                description: "List a directory on the user's computer. Directories end with '/'.",
                schema: json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}),
                tier: Tier::Ambient,
            },
            DeviceTool {
                name: "device_write_file",
                description: "Create or overwrite a file on the user's computer. The user is asked to approve each write.",
                schema: json!({"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}),
                tier: Tier::ConfirmRequired,
            },
            DeviceTool {
                name: "device_edit_file",
                description: "Replace text in an existing file on the user's computer. old_string must match exactly once unless replace_all is true. The user is asked to approve each edit.",
                schema: json!({"type":"object","properties":{
                    "path":{"type":"string"},"old_string":{"type":"string"},"new_string":{"type":"string"},
                    "replace_all":{"type":"boolean"}},"required":["path","old_string","new_string"]}),
                tier: Tier::ConfirmRequired,
            },
            DeviceTool {
                name: "device_run_command",
                description: "Run a shell command on the user's computer and return its output. The user is asked to approve each command.",
                schema: json!({"type":"object","properties":{
                    "command":{"type":"string"},"cwd":{"type":"string"},
                    "timeout_secs":{"type":"integer","description":"default 60, max 300"}},"required":["command"]}),
                tier: Tier::ConfirmRequired,
            },
        ]
    }
}

#[async_trait]
impl Tool for DeviceTool {
    fn def(&self) -> ToolDef {
        ToolDef::function(self.name, self.description, self.schema.clone())
    }
    fn tier(&self) -> Tier {
        self.tier
    }
    fn is_client_executed(&self) -> bool {
        true
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        debug_assert!(bridge::DEVICE_TOOLS.contains(&self.name));
        ctx.bridge.device_call(ctx.session_id, self.name, args, false).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// Finds MCP tools by keyword, so the model can discover what exists without every schema being
/// in its prompt. Returns names and one-line descriptions; the model then calls a tool directly
/// (if pinned) or through `call_tool`.
struct SearchTools {
    hub: Arc<McpHub>,
}

#[async_trait]
impl Tool for SearchTools {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "search_tools",
            "Search the many extra tools available through MCP servers (Obsidian, GitHub, Mealie, n8n, Miniflux, Zotero, OSINT, Odin, weather, web fetch, ...). Returns matching tool names with descriptions and argument names. Use call_tool to run one.",
            json!({"type":"object","properties":{"query":{"type":"string","description":"What you want to do, e.g. 'submarine cables' or 'list recipes'"}},"required":["query"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
        let hits = self.hub.search(query, 8);
        if hits.is_empty() {
            let servers: Vec<String> = self.hub.status().into_iter().filter(|s| s.connected).map(|s| s.name).collect();
            return Ok(format!("No tools matched '{query}'. Connected servers: {}", servers.join(", ")));
        }
        let lines: Vec<String> = hits
            .iter()
            .map(|t| {
                let args: Vec<String> = t.schema["properties"].as_object().map(|p| p.keys().cloned().collect()).unwrap_or_default();
                let desc: String = t.description.lines().next().unwrap_or("").chars().take(160).collect();
                format!("{}({}) — {desc}", t.full_name, args.join(", "))
            })
            .collect();
        Ok(lines.join("\n"))
    }
}

/// Runs any MCP tool by full name. `ToolRegistry::resolve` rewrites calls to this into the
/// target tool before gating, so this `execute` only runs for a malformed call.
struct CallTool;

#[async_trait]
impl Tool for CallTool {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "call_tool",
            "Run an MCP tool found with search_tools. Pass its full name and its arguments object. To feed one tool's output into another WITHOUT retyping it, use \"{{result:tool_name}}\" (alone or inside other text; or \"{{result:tool_name.field}}\" for a JSON field, e.g. \"{{result:get_transcript.transcript}}\") as an argument value — the full earlier result is substituted for you. Tools outside the pre-approved set ask the user to approve first.",
            json!({"type":"object","properties":{
                "name":{"type":"string","description":"Full tool name, e.g. mcp__osint__submarine_cables_in_area"},
                "arguments":{"type":"object","description":"Arguments for that tool"}},"required":["name"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, _args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        anyhow::bail!("call_tool needs a 'name' (use search_tools to find one)")
    }
}

/// Read-only Gmail search/listing for the LOCAL model (see `mail.rs`). Tier 3: the turn that uses it
/// can never be answered by a cloud model, and a cloud model can't call it at all.
pub struct MailInbox;

#[async_trait]
impl Tool for MailInbox {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "mail_inbox",
            "List or search the user's email (read-only). Defaults to unread inbox messages. Returns one line per message: [id] account | from | subject | age | unread | preview. Use mail_read with the id to read one. Never quote email content into notes unless they ask.",
            json!({"type":"object","properties":{
                "query":{"type":"string","description":"Gmail search, e.g. 'in:inbox is:unread', 'from:sinclair', 'newer_than:2d'"},
                "account":{"type":"string","description":"One account's address, or omit for all"},
                "limit":{"type":"integer","description":"default 30, max 100"}}}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::LocalOnly
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        crate::mail::tool_inbox(args).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// Exact count for a Gmail search (counts only), for the LOCAL model.
pub struct MailCount;

#[async_trait]
impl Tool for MailCount {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "mail_count",
            "Exact number of messages matching a Gmail search, per account. Run this before mail_mark_read, mail_label or mail_trash and pass the number as expected_count.",
            json!({"type":"object","properties":{
                "query":{"type":"string","description":"Gmail search with an operator, e.g. 'in:inbox category:updates older_than:30d'"},
                "account":{"type":"string","description":"One account's address, or omit for all"}},"required":["query"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::LocalOnly
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        crate::mail::tool_count(args).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// Mark read / label / trash a batch of messages. Each call is confirmed by the user and stops if the count has drifted.
pub struct MailAct(pub &'static str);

#[async_trait]
impl Tool for MailAct {
    fn def(&self) -> ToolDef {
        let (name, what) = match self.0 {
            "read" => ("mail_mark_read", "Mark up to 1000 messages matching a Gmail search as read."),
            "archive" => ("mail_archive", "Archive up to 1000 messages matching a Gmail search: they leave the inbox and stay in All Mail."),
            "label" => ("mail_label", "Add a Loki/… label (e.g. Loki/Junk, Loki/Stale, Loki/Action, Loki/Review, Loki/Keep) to up to 1000 messages matching a Gmail search."),
            _ => ("mail_trash", "Move up to 1000 messages matching a Gmail search to Trash (recoverable for 30 days; starred, sent and draft mail are skipped; never permanent)."),
        };
        let mut props = json!({
            "account":{"type":"string","description":"Exactly one account's address"},
            "query":{"type":"string","description":"Gmail search with an operator, e.g. 'in:inbox category:updates older_than:30d'"},
            "expected_count":{"type":"integer","description":"The number mail_count returned for this same query. The call stops if the real count is more than 20% higher."},
            "limit":{"type":"integer","description":"Messages per call, default 500, max 1000"}});
        if self.0 == "label" {
            props["label"] = json!({"type":"string","description":"Label name, must start with Loki/"});
        }
        let required = if self.0 == "label" { json!(["account", "query", "expected_count", "label"]) } else { json!(["account", "query", "expected_count"]) };
        ToolDef::function(name, what, json!({"type":"object","properties":props,"required":required}))
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        crate::mail::tool_act(self.0, args).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// Save a reply as a Gmail draft (never sent).
pub struct MailDraft;

#[async_trait]
impl Tool for MailDraft {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "mail_draft_reply",
            "Save a reply to one message as a Gmail DRAFT for the user to review and send it themselves. This cannot send anything.",
            json!({"type":"object","properties":{
                "account":{"type":"string","description":"The account address from mail_inbox"},
                "id":{"type":"string","description":"Message id from mail_inbox"},
                "body":{"type":"string","description":"Plain-text reply, in the user's voice"}},"required":["account","id","body"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        crate::mail::tool_draft(args).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// Read one email's text (read-only, truncated), for the LOCAL model.
pub struct MailRead;

#[async_trait]
impl Tool for MailRead {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "mail_read",
            "Read one email (headers and text, truncated to ~12000 characters) by the id that mail_inbox returned. Read-only.",
            json!({"type":"object","properties":{
                "id":{"type":"string","description":"Message id from mail_inbox"},
                "account":{"type":"string","description":"The account address from mail_inbox"}},"required":["id"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::LocalOnly
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        crate::mail::tool_read(args).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// Loads a section of the user's standing instructions (CLAUDE.md) that the system prompt only
/// indexes.
struct ReadGuidance;

#[async_trait]
impl Tool for ReadGuidance {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "read_guidance",
            "Load a section of the user's standing instructions (CLAUDE.md) listed under 'Other sections' in your system prompt — vault conventions, infrastructure and hosts, MCP/tool notes, training and school formats. Call it before working in that area.",
            json!({"type":"object","properties":{"section":{"type":"string","description":"Section name, e.g. 'Conventions' or 'Machine & Infrastructure Access'"}},"required":["section"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        Ok(ctx.context.guidance(args.get("section").and_then(|v| v.as_str()).unwrap_or_default()))
    }
}

/// Loads one persistent-memory file named in the memory index.
struct ReadMemory;

#[async_trait]
impl Tool for ReadMemory {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "read_memory",
            "Load a persistent-memory file named in the memory index in your system prompt (e.g. 'project_loki.md') when it looks relevant to the task.",
            json!({"type":"object","properties":{"file":{"type":"string","description":"File name from the memory index"}},"required":["file"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        ctx.context.read_memory(args.get("file").and_then(|v| v.as_str()).unwrap_or_default()).map_err(|e| anyhow::anyhow!(e))
    }
}

/// Runs a shell command on another machine the user owns, over SSH (e.g. their laptop). Only hosts
/// in `[remote] hosts` are accepted; every call asks the user first (Tier 2) and shows the host and
/// the exact command. Uses the server's `~/.ssh/config` alias for the host (own key, batch mode).
struct RemoteRun {
    hosts: Vec<String>,
    preludes: std::collections::HashMap<String, String>,
}

const REMOTE_MAX_OUTPUT_CHARS: usize = 80_000;

/// Runs `command` on `host` over SSH. The script (`prelude` + `command`) is sent on stdin to
/// `bash -s`, so there is no shell-quoting between us and the remote machine and the login shell
/// doesn't matter. `ssh_bin` is overridable for tests.
pub async fn run_remote(
    ssh_bin: &str,
    hosts: &[String],
    host: &str,
    command: &str,
    prelude: &str,
    timeout_secs: u64,
) -> Result<String, String> {
    use tokio::io::AsyncWriteExt;
    if !hosts.iter().any(|h| h == host) {
        return Err(format!("'{host}' is not an allowed remote host (allowed: {})", hosts.join(", ")));
    }
    if command.trim().is_empty() {
        return Err("command is empty".to_string());
    }
    let script = if prelude.trim().is_empty() { format!("{command}\n") } else { format!("{}\n{command}\n", prelude.trim()) };
    let mut cmd = tokio::process::Command::new(ssh_bin);
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", host, "bash", "-s"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("couldn't run ssh: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(script.as_bytes()).await;
        let _ = stdin.shutdown().await;
    });
    let out = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs.clamp(1, 300)), child.wait_with_output())
        .await
        .map_err(|_| format!("timed out after {timeout_secs}s and was stopped"))?
        .map_err(|e| format!("couldn't run ssh: {e}"))?;
    let _ = writer.await;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        text.push_str(&format!("\n[stderr]\n{err}"));
    }
    if text.chars().count() > REMOTE_MAX_OUTPUT_CHARS {
        text = text.chars().take(REMOTE_MAX_OUTPUT_CHARS).collect::<String>() + "\n… [output truncated]";
    }
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("exit status {}\n{text}", out.status.code().map_or("signal".to_string(), |c| c.to_string())))
    }
}

#[async_trait]
impl Tool for RemoteRun {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "remote_run_command",
            &format!(
                "Run a shell command on another machine the user owns, over SSH. Allowed hosts: {}. The user approves every command (they see the host and the exact command), so say briefly what it does and keep commands small and specific. Use it to inspect or change that machine (e.g. a Linux laptop: read the omarchy skill first with read_skill). On their laptop the running desktop session is set up for you, so hyprctl and omarchy-* commands work. Prefer one targeted command over several exploratory ones. A single plain read-only command (ls, cat, grep, head, df, git status or log, systemctl status) runs without waiting for approval; adding loops, redirects, export, nested ssh or scripts makes it wait.",
                self.hosts.join(", ")
            ),
            json!({"type":"object","properties":{
                "host":{"type":"string","description":"One of the allowed hosts"},
                "command":{"type":"string","description":"Shell command to run there"},
                "timeout_secs":{"type":"integer","description":"default 60, max 300"}},"required":["host","command"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    fn validate(&self, args: &Value) -> Result<(), String> {
        let host = args.get("host").and_then(|v| v.as_str()).unwrap_or_default();
        if !self.hosts.iter().any(|h| h == host) {
            return Err(format!("'{host}' is not an allowed remote host (allowed: {})", self.hosts.join(", ")));
        }
        if args.get("command").and_then(|v| v.as_str()).unwrap_or_default().trim().is_empty() {
            return Err("command is empty".to_string());
        }
        Ok(())
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let host = args.get("host").and_then(|v| v.as_str()).unwrap_or_default();
        let command = args.get("command").and_then(|v| v.as_str()).unwrap_or_default();
        let timeout = args.get("timeout_secs").and_then(|v| v.as_u64()).unwrap_or(60);
        let ssh = std::env::var("LOKI_SSH_BIN").unwrap_or_else(|_| "ssh".to_string());
        let prelude = self.preludes.get(host).map(String::as_str).unwrap_or("");
        run_remote(&ssh, &self.hosts, host, command, prelude, timeout).await.map_err(|e| anyhow::anyhow!(e))
    }
}

#[cfg(test)]
mod remote_tests {
    use super::*;

    fn fake_ssh(script: &str) -> String {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("loki-fake-ssh-{}-{n}", std::process::id()));
        // A child shell writes the file, so this process never holds a write handle to it. Writing it
        // here let a parallel test's fork inherit that handle, and running the script then failed with
        // "Text file busy".
        let ok = std::process::Command::new("/bin/sh")
            .args(["-c", "printf '#!/bin/sh\\n%s\\n' \"$1\" > \"$2\" && chmod 755 \"$2\"", "sh", script, &p.display().to_string()])
            .status()
            .unwrap()
            .success();
        assert!(ok, "couldn't write the fake ssh script");
        p.display().to_string()
    }

    #[tokio::test]
    async fn only_allowlisted_hosts_run_and_the_script_reaches_bash_intact() {
        // Reports the host/args it got and the script it was fed on stdin.
        let ssh = fake_ssh(r#"echo "args:$*"; echo "stdin:"; cat"#);
        let hosts = vec!["laptop".to_string()];
        let ok = run_remote(&ssh, &hosts, "laptop", "uname -a; echo 'q'", "export X=1", 5).await.unwrap();
        assert!(ok.contains("laptop bash -s"), "{ok}");
        assert!(ok.contains("export X=1\nuname -a; echo 'q'"), "prelude then command, unquoted: {ok}");
        let no_prelude = run_remote(&ssh, &hosts, "laptop", "id", "", 5).await.unwrap();
        assert!(no_prelude.contains("stdin:\nid\n"), "{no_prelude}");
        let denied = run_remote(&ssh, &hosts, "evilhost", "id", "", 5).await.unwrap_err();
        assert!(denied.contains("not an allowed remote host"));
        // A host that looks like an option can never get through the allow-list.
        assert!(run_remote(&ssh, &hosts, "-oProxyCommand=x", "id", "", 5).await.is_err());
        assert!(run_remote(&ssh, &hosts, "laptop", "  ", "", 5).await.is_err());
    }

    #[tokio::test]
    async fn failures_and_timeouts_are_reported() {
        let hosts = vec!["h".to_string()];
        let fail = fake_ssh("cat >/dev/null; echo boom >&2; exit 3");
        let e = run_remote(&fail, &hosts, "h", "x", "", 5).await.unwrap_err();
        assert!(e.contains("exit status 3") && e.contains("boom"), "{e}");
        let slow = fake_ssh("sleep 30");
        let started = std::time::Instant::now();
        let e = run_remote(&slow, &hosts, "h", "x", "", 1).await.unwrap_err();
        assert!(e.contains("timed out"), "{e}");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}

/// Loads a skill (expert how-to notes) listed in the system prompt's Skills index.
struct ReadSkill;

#[async_trait]
impl Tool for ReadSkill {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "read_skill",
            "Load a skill named in the Skills index in your system prompt (e.g. 'omarchy' for configuring the user's Hyprland/Omarchy desktop). Call it BEFORE doing that kind of task. With only `name` you get the skill's main text and a list of its reference files; pass `file` to load one of them.",
            json!({"type":"object","properties":{
                "name":{"type":"string","description":"Skill name from the index"},
                "file":{"type":"string","description":"Optional reference file listed by the skill, e.g. 'hyprland.md'"}},"required":["name"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let name = args.get("name").and_then(|v| v.as_str()).unwrap_or_default();
        let file = args.get("file").and_then(|v| v.as_str());
        ctx.skills.read(name, file).map_err(|e| anyhow::anyhow!(e))
    }
}

// ---------------------------------------------------------------------------------------------
// delegate_local — hierarchy: a cloud model hands a job to the local model.

static LOCAL_PROVIDER: std::sync::OnceLock<Arc<dyn crate::providers::LlmProvider>> = std::sync::OnceLock::new();

/// The local model, once one is configured (what delegated jobs, condensing and prep packets run on).
pub fn local_provider() -> Option<Arc<dyn crate::providers::LlmProvider>> {
    LOCAL_PROVIDER.get().cloned()
}

/// Called once at startup with the first non-cloud model.
pub fn set_local_provider(p: Arc<dyn crate::providers::LlmProvider>) {
    let _ = LOCAL_PROVIDER.set(p);
}

/// Strips what must not travel up in a summary of private material: anything with an `@`, and long digit runs.
pub fn scrub_summary(s: &str, cap: usize) -> String {
    let words: Vec<String> = s
        .split(' ')
        .map(|w| {
            if w.contains('@') {
                "[address]".to_string()
            } else {
                let mut out = String::new();
                let mut run = String::new();
                for c in w.chars().chain(std::iter::once(' ')) {
                    if c.is_ascii_digit() {
                        run.push(c);
                        continue;
                    }
                    if run.len() >= 6 {
                        out.push_str("[number]");
                    } else {
                        out.push_str(&run);
                    }
                    run.clear();
                    if c != ' ' {
                        out.push(c);
                    }
                }
                out
            }
        })
        .collect();
    let joined = words.join(" ");
    if joined.chars().count() > cap {
        format!("{}… [shortened]", joined.chars().take(cap).collect::<String>())
    } else {
        joined
    }
}

/// True for an address that is not on the public internet: loopback, private ranges, link-local, carrier-grade NAT (Tailscale lives
/// there), unspecified and multicast.
fn is_internal_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => {
            let o = v.octets();
            v.is_loopback() || v.is_private() || v.is_link_local() || v.is_unspecified() || v.is_multicast() || v.is_broadcast() || (o[0] == 100 && (64..128).contains(&o[1])) || o[0] == 0
        }
        std::net::IpAddr::V6(v) => {
            let seg = v.segments();
            v.is_loopback() || v.is_unspecified() || v.is_multicast() || (seg[0] & 0xfe00) == 0xfc00 || (seg[0] & 0xffc0) == 0xfe80 || v.to_ipv4_mapped().is_some_and(|m| is_internal_ip(std::net::IpAddr::V4(m)))
        }
    }
}

/// Only plain public web pages: http(s), no credentials in the address, no internal host names, and no address that resolves inside this
/// network. (A page that redirects somewhere internal is stopped by the redirect policy of the client that fetches it.)
pub(crate) async fn check_public_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| "that is not a valid web address".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return Err("only plain http or https addresses are allowed".into());
    }
    let host = url.host_str().ok_or("the address has no host")?.to_lowercase();
    // Names that only mean something inside a network. Anything else is settled by where the name resolves, below.
    let internal_name = host == "localhost" || [".localhost", ".local", ".internal", ".lan", ".localdomain"].iter().any(|suffix| host.ends_with(suffix));
    if internal_name || !host.contains('.') && host.parse::<std::net::IpAddr>().is_err() && !host.starts_with('[') {
        return Err("that address is on this network, not the public web".into());
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port)).await.map_err(|_| "the host could not be found".to_string())?.collect();
    if addrs.is_empty() || addrs.iter().any(|a| is_internal_ip(a.ip())) {
        return Err("that address is on this network, not the public web".into());
    }
    Ok(url)
}

/// The scout's own web fetch: a public page as plain text. Not offered to the main model (which has the MCP fetch tool); it exists so a
/// delegated job can read a page and report only what was asked for.
pub struct WebFetch;

#[async_trait]
impl Tool for WebFetch {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "web_fetch",
            "Fetch a public web page (http or https) and return its text with markup removed, up to 30000 characters. Read-only; addresses on this network are refused.",
            json!({"type":"object","properties":{"url":{"type":"string","description":"The page address"}},"required":["url"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let raw = args.get("url").and_then(|v| v.as_str()).unwrap_or_default();
        let mut url = check_public_url(raw).await.map_err(|e| anyhow::anyhow!(e))?;
        // Redirects are followed by hand, up to three, and every hop goes through the same public-address check as the first.
        let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).user_agent("Mozilla/5.0 (compatible; Loki)").redirect(reqwest::redirect::Policy::none()).build()?;
        let mut hops = 0;
        let res = loop {
            let res = client.get(url.clone()).send().await.map_err(|e| anyhow::anyhow!("couldn't fetch the page: {e}"))?;
            if res.status().is_redirection() {
                hops += 1;
                let next = res.headers().get("location").and_then(|v| v.to_str().ok()).and_then(|l| url.join(l).ok());
                let Some(next) = next.filter(|_| hops <= 3) else { anyhow::bail!("the page redirected somewhere that can't be followed") };
                url = check_public_url(next.as_str()).await.map_err(|e| anyhow::anyhow!("a redirect was refused: {e}"))?;
                continue;
            }
            break res;
        };
        if !res.status().is_success() {
            anyhow::bail!("the page answered {}", res.status());
        }
        let is_html = res.headers().get("content-type").and_then(|v| v.to_str().ok()).map(|v| v.contains("html")).unwrap_or(true);
        let bytes = res.bytes().await.map_err(|e| anyhow::anyhow!("couldn't read the page: {e}"))?;
        let body = String::from_utf8_lossy(&bytes[..bytes.len().min(2_000_000)]).into_owned();
        let text = if is_html { crate::mail::strip_html(&body) } else { body };
        let text: String = text.chars().take(30_000).collect();
        if is_empty_page(&text) {
            return Ok(format!("{EMPTY_PAGE} {url} returned no readable text ({} characters; the page may need JavaScript). You have nothing from this page: don't cite it or say you read it.", text.trim().chars().count()));
        }
        Ok(text)
    }
}

/// Starts a web_fetch result for a page that came back empty (see `agent::sources_note`).
pub const EMPTY_PAGE: &str = "[Empty page]";

/// A fetched page with almost no readable text (a script-only page, a blank body).
pub fn is_empty_page(text: &str) -> bool {
    text.split_whitespace().count() < 20
}

/// Marks the briefing packet inside a routine's first message.
pub const PACKET_MARK: &str = "[Briefing packet";

const PREP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(240);
const PREP_ROUNDS: usize = 12;

/// Before a daily or weekly routine runs on a cloud model, the local model does the reading the routine starts with and writes it up as one
/// packet, so the cloud model begins from a few hundred words instead of reading a dozen notes itself. Read-only, no email, and discarded
/// if anything private was touched. `None` (and the routine simply runs as before) on any failure or timeout.
pub async fn prep_packet(ctx: &ToolCtx<'_>, routine_text: &str) -> Option<String> {
    let local = local_provider()?;
    let mut reg = ToolRegistry::default_registry();
    reg.retain_read_only();
    reg.register(Box::new(WebFetch));
    let task = format!(
        "You are preparing a briefing packet for another assistant, a paid model that is about to run the routine below for the user. Do only \
         the read-only gathering the routine begins with: find and read the notes, plans, events and backlog items it will need. Do not write \
         anything, do not ask the user anything, and do not do the routine's analysis or reach conclusions. Reply with the packet: one line per \
         source, `path — the facts the routine will use` (dates, task text with its status, numbers), compact and in the order the routine \
         needs them. Under 900 words. The other assistant opens any file itself when it must edit or quote it.\n\nTHE ROUTINE:\n{routine_text}"
    );
    let sid = format!("prep-{}", ctx.session_id);
    let policy = crate::context_window::ContextPolicy { budget_tokens: crate::context_stats::get().budget_tokens(), summarized_upto: 0 };
    let run = crate::agent::run_turn(local.as_ref(), &reg, ctx, &sid, vec![Message::user(task)], &ctx.context.prompt_block, None, None, PREP_ROUNDS, policy);
    let (history, reply) = tokio::time::timeout(PREP_TIMEOUT, Box::pin(run)).await.ok()?.ok()?;
    let private = history.iter().any(|m| m.role == "tool" && m.tool_name.as_deref().is_some_and(|n| reg.tier_of(n) == Tier::LocalOnly));
    let reply = reply.trim();
    if private || reply.is_empty() {
        return None;
    }
    let chars_read: usize = history.iter().filter(|m| m.role == "tool").map(|m| m.content.chars().count()).sum();
    crate::usage_ledger::record_offload("prep", chars_read, reply.chars().count());
    Some(format!(
        "{PACKET_MARK} prepared by Loki's local model from the notes this routine reads. It saves you the reading; it can miss or misread things, so open a file yourself before you edit it or rely on its exact wording.]\n{reply}"
    ))
}

pub struct DelegateLocal;

#[async_trait]
impl Tool for DelegateLocal {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "delegate_local",
            "Hand a self-contained, read-only job to the user's local model (free to run, unlike you), which can read the vault, fetch public web pages and, when authorized, read the user's email, then returns a short written result. Use it for bulk reading, searching, sorting, counting, fetching and first-pass summaries so you spend fewer tokens, and for anything involving the user's email. Ask for the form you want: key facts plus the file paths or addresses they came from, so you can open exact text yourself when you must quote or edit it. If the job touches email, the result is a short summary with addresses and long numbers removed, so ask for what you need (counts, themes, what needs action), not raw text. The local model cannot write anything.",
            json!({"type":"object","properties":{
                "task":{"type":"string","description":"Complete instructions for the local model, including what form the result should take."}},"required":["task"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let task = args.get("task").and_then(|v| v.as_str()).unwrap_or_default().trim();
        if task.is_empty() {
            anyhow::bail!("task is empty");
        }
        let Some(local) = LOCAL_PROVIDER.get() else { anyhow::bail!("no local model is configured") };
        let mut reg = ToolRegistry::default_registry();
        if crate::mail::load_config().is_some() {
            reg.register(Box::new(MailInbox));
            reg.register(Box::new(MailRead));
            reg.register(Box::new(MailCount));
        }
        reg.retain_read_only();
        reg.register(Box::new(WebFetch));
        let wrapped = format!(
            "{task}\n\n[You are doing a delegated, read-only job for another assistant. Use the tools you need, then reply with a short written result (under 200 words). Summarize in your own words: do not quote messages, and leave out email addresses, phone numbers, account numbers and amounts of money.]"
        );
        let sid = format!("delegate-{}", ctx.session_id);
        let policy = crate::context_window::ContextPolicy { budget_tokens: crate::context_stats::get().budget_tokens(), summarized_upto: 0 };
        let (history, reply) = crate::agent::run_turn(local.as_ref(), &reg, ctx, &sid, vec![Message::user(wrapped)], &ctx.context.prompt_block, None, None, crate::agent_limits::ordinary(), policy).await?;
        let private = history.iter().any(|m| m.role == "tool" && m.tool_name.as_deref().is_some_and(|n| reg.tier_of(n) == Tier::LocalOnly));
        let rounds = history.iter().filter(|m| m.role == "tool").count();
        let chars_read: usize = history.iter().filter(|m| m.role == "tool").map(|m| m.content.chars().count()).sum();
        crate::usage_ledger::record_offload("scout", chars_read, reply.chars().count());
        if let Some(dir) = crate::paths::data_dir().map(|d| d.join("loki")) {
            use std::io::Write;
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("delegations.jsonl")) {
                let _ = writeln!(f, "{}", json!({"t": t, "private": private, "tool_calls": rounds, "reply_chars": reply.chars().count()}));
            }
        }
        Ok(if private { scrub_summary(&reply, 1200) } else { scrub_summary(&reply, 6000) })
    }
}

// ask_staff — Claude is the Chief of Staff; named local staff members do the token-heavy work and report back. Staff can read, never
// write: a clerk proposes edits and the Chief of Staff makes them with its own (approved) write tools. The Chief of Staff can send a job
// back with a correction up to STAFF_MAX_RETURNS times; the staff member keeps its earlier work for that.

const STAFF_MAX_RETURNS: u8 = 2;
const STAFF_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

struct StaffJob {
    role: &'static str,
    history: Vec<Message>,
    returns: u8,
}

static STAFF_JOBS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, StaffJob>>> = std::sync::LazyLock::new(Default::default);

pub(crate) const STAFF_ROLES: &[(&str, &str)] = &[
    ("researcher", "You are the Researcher on the user's staff. Find and read what the job needs in the vault, or public web pages when asked. Report the facts that answer the job, each followed by the note path or web address it came from. If something is not there, write 'not found: ...'. Never fill a gap with a guess."),
    ("analyst", "You are the Analyst on the user's staff. Analyse the material the job names: run a Fabric pattern with run_fabric_pattern when one fits (extract_wisdom, summarize, find_logical_fallacies, identify_cognitive_biases, ...), otherwise analyse it yourself. Give the findings with where each comes from. Do not add facts that are not in the material."),
    ("drafter", "You are the Drafter on the user's staff. Write the draft the job asks for in the user's voice: plain, direct, first person, no hype or filler. Use only facts given in the job or found in notes you read. Where a fact is missing, write [needs: what is missing] instead of inventing it. Return the draft, then one line listing the notes you used."),
    ("planner", "You are the Planner on the user's staff. Work out dates, weeks and schedules. Take every date, weekday and ISO week from the date anchor below; never work one out yourself beyond it. Keep to the fixed commitments and rules the job gives. Return the plan as a short list: date, start-end, item."),
    ("clerk", "You are the Clerk on the user's staff. You cannot write anything: you propose note edits for the Chief of Staff to approve and make. Read the note first. For each edit give: op (set_field for a frontmatter or **Label:** field, set_section for the body under a heading), path, field or heading, the exact value, and the user's words it comes from. Never propose a personal value (sleep, weight, mood, energy, pace, depletion, masking, feelings) the user did not state; list those under 'Left blank'."),
];

/// The opening message for a new staff job: the role's brief, today's date anchor and the task.
pub(crate) fn new_staff_history(role: &str, task: &str) -> Option<(&'static str, Vec<Message>)> {
    let (role, brief) = staff_role(role)?;
    let anchor = crate::agent::routine_anchor().map(|a| format!("\n\n{a}")).unwrap_or_default();
    let job = format!(
        "[{brief}{anchor}]\n\nJOB FROM THE CHIEF OF STAFF:\n{task}\n\n[Use the tools you need, then reply with the result only. Keep it under 400 words unless the job asks for a full draft. Leave out email addresses, phone numbers and account numbers.]"
    );
    Some((role, vec![Message::user(job)]))
}

fn staff_role(name: &str) -> Option<(&'static str, &'static str)> {
    STAFF_ROLES.iter().find(|(r, _)| r.eq_ignore_ascii_case(name.trim())).copied()
}

/// The one-line job description of a staff role, for a background task's brief.
fn staff_role_line(role: &str) -> &'static str {
    match role {
        "researcher" => "Find and read notes or public web pages and report facts with their sources.",
        "analyst" => "Analyse the material you are given.",
        "drafter" => "Write a first draft in the user's voice.",
        "planner" => "Work out dates, weeks and schedules.",
        "clerk" => "Read the note and propose edits; never write.",
        _ => "",
    }
}

pub struct AskStaff;

#[async_trait]
impl Tool for AskStaff {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "ask_staff",
            "Give a job to one of the user's local staff (free to run, unlike you). Staff: researcher (find and read notes or web pages, report facts with paths), analyst (Fabric patterns, analysis of material), drafter (first drafts in the user's voice), planner (dates, weeks, schedules), clerk (reads a note and proposes edits; never writes). Staff can read the vault and public web pages but cannot write: you check their work and make every write yourself. Give a complete job, including the form you want back. To send work back, call again with `job` (the id from the result) and `correction` saying exactly what is wrong; the staff member keeps its earlier work. At most 2 returns per job, then do it yourself. For a long job, set background: true: it becomes a task on the local model with its own thread and steps, and the result arrives later as a message here. For long research or several sources, start_task is usually the better choice.",
            json!({"type":"object","properties":{
                "role":{"type":"string","enum":["researcher","analyst","drafter","planner","clerk"],"description":"Which staff member. Not needed with job."},
                "task":{"type":"string","description":"The complete job, including the form of the result."},
                "job":{"type":"string","description":"To return earlier work: the job id from its result."},
                "correction":{"type":"string","description":"With job: what is wrong or missing and what to do instead."},
                "background":{"type":"boolean","description":"Run as a background job: you get a 'started' note at once and the result is posted in this conversation when done. Use it for longer jobs (several notes, a long draft, a broad search) whose result the user doesn't need in this reply; say in one line that it's started."}}}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).map(str::trim).unwrap_or_default().to_string();
        let Some(local) = LOCAL_PROVIDER.get() else { anyhow::bail!("no local model is configured, so there is no staff: do the job yourself") };
        let (job_id, correction) = (get("job"), get("correction"));
        let key = |id: &str| format!("{}#{id}", ctx.session_id);
        let (job_id, role, history, returns) = if !job_id.is_empty() {
            let Some(job) = STAFF_JOBS.lock().unwrap().remove(&key(&job_id)) else { anyhow::bail!("no staff job '{job_id}' in this conversation: give a new job with role and task") };
            if correction.is_empty() {
                STAFF_JOBS.lock().unwrap().insert(key(&job_id), job);
                anyhow::bail!("say what to correct in `correction`");
            }
            if job.returns >= STAFF_MAX_RETURNS {
                anyhow::bail!("job {job_id} was already returned {STAFF_MAX_RETURNS} times: do the rest yourself");
            }
            let mut h = job.history;
            h.push(Message::user(format!("The Chief of Staff returned your work: {correction}\nFix it and reply with the complete corrected result.")));
            (job_id, job.role, h, job.returns + 1)
        } else {
            let task = get("task");
            if task.is_empty() {
                anyhow::bail!("task is empty");
            }
            let Some((role, history)) = new_staff_history(&get("role"), &task) else { anyhow::bail!("role must be one of: researcher, analyst, drafter, planner, clerk") };
            let id = format!("{role}-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 1_000_000).unwrap_or(0));
            (id, role, history, 0)
        };
        if args.get("background").and_then(|v| v.as_bool()).unwrap_or(false) && returns == 0 {
            // "In the background" is a proper task on the local model: its own thread, steps on the Tasks page, a title, and
            // the result posted back here (not an untitled staff job).
            let Some(core) = crate::core::global() else { anyhow::bail!("background jobs aren't available here: call again without background") };
            let task = get("task");
            let brief = format!("You are working as the user's local {role}. {}\n\n{task}", staff_role_line(role));
            let job = core.start_local_worker(ctx.session_id, &crate::jobs::title_from(&task), &brief).map_err(|e| anyhow::anyhow!(e))?;
            return Ok(format!("[Task {} started on the local model: \"{}\". It runs in its own thread, shows its steps on the Tasks page and posts the result here when it's done or needs the user. Tell the user in one line that it's started; don't wait for it.]", job.id, job.title));
        }
        let (body, _private) = run_staff(local.as_ref(), ctx, &job_id, role, history, returns, STAFF_TIMEOUT).await?;
        let left = STAFF_MAX_RETURNS - returns;
        Ok(format!(
            "[Staff work · {role} · job {job_id}{}]\n{body}\n\n[Check this before relying on it: open a cited note when a fact matters. To send it back: ask_staff with job \"{job_id}\" and a correction ({left} return{} left).]",
            if returns > 0 { format!(" · return {returns}") } else { String::new() },
            if left == 1 { "" } else { "s" }
        ))
    }
}

/// Runs one staff job on the local model and keeps its history for corrections. Returns the scrubbed result and whether it read
/// local-only (private) data. Shared by the in-turn call and background jobs (`Core::run_staff_job`).
pub(crate) async fn run_staff(local: &dyn crate::providers::LlmProvider, ctx: &ToolCtx<'_>, job_id: &str, role: &'static str, mut history: Vec<Message>, returns: u8, limit: std::time::Duration) -> anyhow::Result<(String, bool)> {
        let key = |id: &str| format!("{}#{id}", ctx.session_id);
        let mut reg = ToolRegistry::default_registry();
        if crate::mail::load_config().is_some() {
            reg.register(Box::new(MailInbox));
            reg.register(Box::new(MailRead));
            reg.register(Box::new(MailCount));
        }
        reg.retain_read_only();
        reg.register(Box::new(WebFetch));
        let sid = format!("staff-{}-{job_id}", ctx.session_id);
        let policy = crate::context_window::ContextPolicy { budget_tokens: crate::context_stats::get().budget_tokens(), summarized_upto: 0 };
        let run = crate::agent::run_turn(local, &reg, ctx, &sid, history.clone(), &ctx.context.prompt_block, None, None, crate::agent_limits::ordinary(), policy);
        let (mut new_history, mut reply) = match tokio::time::timeout(limit, Box::pin(run)).await {
            Ok(r) => r?,
            Err(_) => anyhow::bail!("the {role} ran out of time ({} min): do the job yourself or give a smaller one", limit.as_secs() / 60),
        };
        // Local models sometimes stop with an empty reply after a run of tool calls. Ask once for the result from what was read.
        if reply.trim().is_empty() {
            let mut h = new_history.clone();
            h.push(Message::user("You stopped without replying. Using what you have already read, reply now with the result for the job, in the form it asked for.".to_string()));
            let again = crate::agent::run_turn(local, &reg, ctx, &sid, h, &ctx.context.prompt_block, None, None, 4, policy);
            if let Ok(Ok((h2, r2))) = tokio::time::timeout(std::time::Duration::from_secs(120), Box::pin(again)).await {
                new_history = h2;
                reply = r2;
            }
        }
        let private = new_history.iter().any(|m| m.role == "tool" && m.tool_name.as_deref().is_some_and(|n| reg.tier_of(n) == Tier::LocalOnly));
        let chars_read: usize = new_history.iter().filter(|m| m.role == "tool").map(|m| m.content.chars().count()).sum();
        crate::usage_ledger::record_offload(&format!("staff-{role}"), chars_read, reply.chars().count());
        history = new_history;
        STAFF_JOBS.lock().unwrap().insert(key(job_id), StaffJob { role, history, returns });
        let body = if private { scrub_summary(&reply, 1200) } else { scrub_summary(&reply, 8000) };
        let body = if body.trim().is_empty() { "(the staff member returned nothing)".to_string() } else { body };
        Ok((body, private))
}

#[cfg(test)]
mod delegate_tests {
    use super::{check_public_url, is_internal_ip, scrub_summary};

    #[test]
    fn internal_addresses_are_recognised() {
        for a in ["127.0.0.1", "10.1.2.3", "192.168.7.5", "172.16.0.9", "169.254.1.1", "100.100.100.100", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:192.168.0.1"] {
            assert!(is_internal_ip(a.parse().unwrap()), "{a}");
        }
        for a in ["8.8.8.8", "93.184.216.34", "2606:4700:4700::1111", "100.63.0.1", "100.128.0.1"] {
            assert!(!is_internal_ip(a.parse().unwrap()), "{a}");
        }
    }

    #[tokio::test]
    async fn only_public_web_addresses_pass() {
        for bad in ["ftp://example.com/x", "http://localhost:8420", "http://intranet/x", "http://printer.lan/", "http://192.168.7.5/", "http://user:pw@example.com/", "http://[::1]/", "file:///etc/passwd", "nonsense"] {
            assert!(check_public_url(bad).await.is_err(), "{bad}");
        }
        assert!(check_public_url("http://8.8.8.8/").await.is_ok());
    }

    #[test]
    fn scrubs_addresses_and_long_numbers() {
        let s = scrub_summary("Mail from bob@example.com about account 12345678 and room 214, total 3 items", 500);
        assert!(!s.contains("example.com") && !s.contains("12345678"));
        assert!(s.contains("[address]") && s.contains("[number]") && s.contains("room 214") && s.contains("3 items"));
    }

    #[test]
    fn caps_length() {
        assert!(scrub_summary(&"word ".repeat(500), 100).ends_with("[shortened]"));
    }
}

// ---------------------------------------------------------------------------------------------
// MCP management from chat

/// List Loki's MCP servers and their state.
pub struct McpServers;

#[async_trait]
impl Tool for McpServers {
    fn def(&self) -> ToolDef {
        ToolDef::function("mcp_servers", "List the MCP servers Loki is connected to (on or off, connected or not, how many tools). Use before changing one.", json!({"type":"object","properties":{}}))
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, _args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        Ok(crate::mcp_manage::status_text())
    }
}

/// Enable, disable, reconnect, add or remove an MCP server. Every call is confirmed by the user.
pub struct McpManage;

#[async_trait]
impl Tool for McpManage {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "mcp_manage",
            "Change one of Loki's MCP servers: enable, disable, reconnect, add or remove. The user is asked to approve each call. Adding a server with a `command` runs that program on the Loki server, so only add what the user asked for, using the exact command and arguments they gave. Never put secrets in arguments; environment variables can only be set in Settings. Servers from config.toml or Claude's list can be disabled but not removed.",
            json!({"type":"object","properties":{
                "action":{"type":"string","enum":["enable","disable","reconnect","add","remove"]},
                "name":{"type":"string","description":"Server name: lowercase letters, digits, hyphens"},
                "command":{"type":"string","description":"add only: one program name or path (no spaces); options go in args"},
                "args":{"type":"array","items":{"type":"string"},"description":"add only: arguments for the command"},
                "url":{"type":"string","description":"add only: an http(s) MCP endpoint, instead of a command"}},"required":["action","name"]}),
        )
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    fn validate(&self, args: &Value) -> Result<(), String> {
        if args.get("env").is_some() {
            return Err("environment variables can only be set in Settings, not through chat".into());
        }
        Ok(())
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let a = crate::mcp_manage::Action {
            action: args["action"].as_str().unwrap_or_default().to_string(),
            name: args["name"].as_str().unwrap_or_default().to_string(),
            command: args["command"].as_str().map(String::from),
            args: args["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            url: args["url"].as_str().map(String::from),
            env: Default::default(),
        };
        crate::mcp_manage::act(a).await.map_err(|e| anyhow::anyhow!(e))
    }
}

#[cfg(test)]
mod weather_tests {
    use super::*;

    #[test]
    fn weather_units_are_corrected_whichever_way_it_is_called() {
        let r = ToolRegistry::new();
        for (given, want) in [("imperial", "f"), ("Fahrenheit", "f"), ("°C", "c"), ("metric", "c"), ("standard", "k"), ("f", "f"), ("nonsense", "f")] {
            let (n, a) = r.resolve("call_tool", &json!({"name": WEATHER_TOOL, "arguments": {"city": "Springfield", "units": given}}));
            assert_eq!((n.as_str(), a["units"].as_str()), (WEATHER_TOOL, Some(want)), "{given}");
        }
        let (_, a) = r.resolve(WEATHER_TOOL, &json!({"city": "Tokyo", "unit": "celsius"}));
        assert_eq!(a, json!({"city": "Tokyo", "units": "c"}));
        assert_eq!(r.resolve(WEATHER_TOOL, &json!({"city": "Tokyo"})).1["units"], "f");
        assert_eq!(r.resolve("read_file", &json!({"path": "a.md"})).1, json!({"path": "a.md"}));
    }
}

#[cfg(test)]
mod ndu_tests {

    #[test]
    fn a_blank_page_counts_as_empty() {
        assert!(is_empty_page(""));
        assert!(is_empty_page("Loading…\n\nPlease enable JavaScript"));
        assert!(!is_empty_page(&"Joplin is an open source note app with sync. ".repeat(5)));
    }

    #[test]
    fn start_task_is_offered_for_long_work_without_being_asked() {
        let d = StartTask.def();
        assert!(d.function.description.contains("without waiting to be asked"));
        assert!(d.function.description.contains("doesn't have to say 'task' or 'background'"));
        assert!(AskStaff.def().function.description.contains("it becomes a task on the local model"));
    }

    use super::*;
    use crate::mcp_hub::{McpHub, McpTool};

    fn hub_with(names: &[&str]) -> Arc<McpHub> {
        let hub = McpHub::new(vec![]);
        hub.set_tools_for_test(
            names
                .iter()
                .map(|n| McpTool {
                    server: "osint".into(),
                    name: n.to_string(),
                    full_name: format!("mcp__osint__{n}"),
                    description: "Search NDU Digital Commons".into(),
                    schema: json!({"type":"object","properties":{"query":{"type":"string"}}}),
                })
                .collect(),
        );
        hub
    }

    fn names(r: &ToolRegistry) -> Vec<String> {
        r.definitions().into_iter().map(|d| d.function.name).collect()
    }

    #[test]
    fn ndu_search_is_offered_when_the_osint_server_has_it() {
        let r = ToolRegistry::with_mcp(hub_with(&["ndu_search", "ndu_record"]), ToolPolicy::new(&[]), vec![]);
        let n = names(&r);
        assert!(n.iter().any(|x| x == NDU_SEARCH_TOOL));
        // Only the search is pinned; the record lookup stays behind search_tools / call_tool.
        assert!(!n.iter().any(|x| x == "mcp__osint__ndu_record"));
    }

    #[test]
    fn missing_ndu_search_is_skipped_quietly() {
        let r = ToolRegistry::with_mcp(hub_with(&[]), ToolPolicy::new(&[]), vec![]);
        assert!(!names(&r).iter().any(|x| x == NDU_SEARCH_TOOL));
        // An explicit pinned list in config.toml replaces the defaults, as before.
        let r = ToolRegistry::with_mcp(hub_with(&["ndu_search"]), ToolPolicy::new(&[]), vec![WEATHER_TOOL.to_string()]);
        assert!(!names(&r).iter().any(|x| x == NDU_SEARCH_TOOL));
    }

    #[test]
    fn ndu_tools_are_free_reads_and_count_as_outside_content() {
        let r = ToolRegistry::with_mcp(hub_with(&["ndu_search", "ndu_record"]), ToolPolicy::new(&[]), vec![]);
        let safety = crate::config::SafetyConfig::default();
        for name in [NDU_SEARCH_TOOL, "mcp__osint__ndu_record"] {
            assert_eq!(r.tier_of(name), Tier::Ambient, "{name}");
            assert!(crate::safety::from_outside(&safety, name, &json!({"query": "gray zone"})), "{name}");
        }
    }
}

/// Hands longer work to a worker (`Core::start_worker`): a task with its own thread that reports back here when it's done.
pub struct StartTask;
#[async_trait]
impl Tool for StartTask {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "start_task",
            "Hand longer work to a background worker so this chat stays free. Use it, without waiting to be asked, for anything likely to take more than a minute or several tool rounds: research across several web pages or notes, comparisons, summaries or reports from several sources, drafting from several notes, multi-step tool work. The user doesn't have to say 'task' or 'background'. Prefer it to ask_staff (without background) for such jobs. The worker gets its own thread (same tools, rules and approvals as this chat), shows its steps on the Tasks page, and posts the result back here; the user can open its thread to steer it. Answer quick things (one lookup, one note, a short reply) yourself. After calling it, tell the user in one line that the task has started.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "A short title for the Tasks page, e.g. 'Research Bahrain screening'." },
                    "brief": { "type": "string", "description": "The complete, self-contained task: what to do, what to read, what to produce and where to save it. The worker sees only this brief, not this conversation." }
                },
                "required": ["title", "brief"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        if crate::jobs::task_of_thread(ctx.session_id).is_some() {
            anyhow::bail!("you are already a task's worker: do this part yourself");
        }
        let Some(core) = crate::core::global() else { anyhow::bail!("background tasks aren't available here: do it in this chat") };
        let job = core.start_worker(ctx.session_id, &get("title"), &get("brief")).map_err(|e| anyhow::anyhow!(e))?;
        Ok(format!("[Task {} started: \"{}\". It runs in its own thread and posts back here when it's done or needs the user. Tell the user in one line; don't wait for it.]", job.id, job.title))
    }
}

const SCHEDULE_WHEN_HELP: &str = "When, in the server's local time, written exactly one of these ways: 'once 2026-12-24 18:00', 'daily 07:30', 'weekdays 16:45', 'weekends 09:00', 'weekly mon,thu 09:00', 'every 3 hours' (at least 15 minutes; a watch at least an hour).";

/// Tier 2: sets a reminder, routine or watch (`schedules`). The user approves each one.
pub struct ScheduleCreate;
#[async_trait]
impl Tool for ScheduleCreate {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "schedule_create",
            "Set a reminder, routine or watch when the user asks for one ('remind me…', 'every Monday do…', 'keep an eye on…'). A reminder pushes the phone and posts here. A routine runs a background task on its schedule and reports back. A watch checks something on its schedule and only speaks up when it finds something. The user approves each schedule. Work out the exact time from today's date before calling.",
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["reminder", "routine", "watch"] },
                    "title": { "type": "string", "description": "Short title, e.g. 'Call the plumber' or 'Weekly backlog sweep'." },
                    "when": { "type": "string", "description": SCHEDULE_WHEN_HELP },
                    "what": { "type": "string", "description": "For a routine or watch: the complete, self-contained instructions the worker follows each time. For a reminder: optional detail." }
                },
                "required": ["kind", "title", "when"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    fn validate(&self, args: &Value) -> Result<(), String> {
        crate::schedules::parse(args.get("when").and_then(|v| v.as_str()).unwrap_or_default()).map(|_| ())
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let s = crate::schedules::create(&get("kind"), &get("title"), &get("what"), &get("when"), ctx.session_id).map_err(|e| anyhow::anyhow!(e))?;
        Ok(format!("Set {} {} \"{}\" ({}); first time: {}.", s.kind, s.id, s.title, s.when, crate::conversation_log::date_format_at(s.next as i64, "%a %d %b %H:%M")))
    }
}

/// Tier 0: lists the active reminders, routines and watches.
pub struct ScheduleList;
#[async_trait]
impl Tool for ScheduleList {
    fn def(&self) -> ToolDef {
        ToolDef::function("schedule_list", "List the reminders, routines and watches that are set, with their ids and next times.", json!({ "type": "object", "properties": {} }))
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, _args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        Ok(crate::schedules::render(&crate::schedules::active()))
    }
}

/// Tier 2: cancels a reminder, routine or watch. The user approves it.
pub struct ScheduleCancel;
#[async_trait]
impl Tool for ScheduleCancel {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "schedule_cancel",
            "Cancel a reminder, routine or watch by its id (from schedule_list).",
            json!({ "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::ConfirmRequired
    }
    async fn execute(&self, args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let id = args.get("id").and_then(|v| v.as_str()).unwrap_or_default();
        if crate::schedules::cancel(id) { Ok(format!("Cancelled {id}.")) } else { anyhow::bail!("no active schedule '{id}': check schedule_list") }
    }
}

/// Tier 1: keeps a rule, goal or guess about the user (`memory_marks`). Guesses, and anything not said by the user, are
/// marked inferred until he says yes on the Memory page.
pub struct MemoryNote;
#[async_trait]
impl Tool for MemoryNote {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "memory_note",
            "Keep something about the user for later. kind 'rule': something he told you to always or never do, in his own words. kind 'goal': something he is working toward. kind 'guess': a pattern you noticed that he hasn't confirmed. Set said_by_user true only when he said it himself in this conversation (then copy his words); otherwise it is kept as inferred until he confirms it. Don't keep secrets, passwords, account numbers or health details.",
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["rule", "goal", "guess"] },
                    "text": { "type": "string", "description": "One sentence. His own words for a rule or goal he stated." },
                    "said_by_user": { "type": "boolean" }
                },
                "required": ["kind", "text", "said_by_user"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let said = args.get("said_by_user").and_then(|v| v.as_bool()).unwrap_or(false);
        let e = crate::memory_marks::add(&get("kind"), &get("text"), said, ctx.session_id).map_err(|e| anyhow::anyhow!(e))?;
        Ok(format!("Kept {} as {} ({}).{}", e.kind, e.mark, e.id, if e.mark == "inferred" { " It waits on the Memory page for the user's yes." } else { "" }))
    }
}

/// Tier 0: lists what memory holds, with marks.
pub struct MemoryList;
#[async_trait]
impl Tool for MemoryList {
    fn def(&self) -> ToolDef {
        ToolDef::function("memory_list", "List the rules, goals and guesses kept about the user, each marked confirmed or inferred.", json!({ "type": "object", "properties": {} }))
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, _args: &Value, _ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        Ok(crate::memory_marks::render(&crate::memory_marks::list()))
    }
}

/// Tier 1: suggests a task the user can add with a tap (`jobs::suggest`). Nothing is added until he taps Add.
pub struct SuggestTask;
#[async_trait]
impl Tool for SuggestTask {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "suggest_task",
            "Suggest a task the user may want, when one clearly follows from the conversation (a follow-up he mentioned, a deadline that needs prep). It shows in his Needs you list with Add / Not now; Add puts it in today's captures. Use sparingly: at most one per conversation unless he asks, never for things he already has.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The task as he'd write it, starting with a verb." },
                    "why": { "type": "string", "description": "One short line: why now." }
                },
                "required": ["title"]
            }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let j = crate::jobs::suggest(ctx.session_id, &get("title"), &get("why")).map_err(|e| anyhow::anyhow!(e))?;
        Ok(format!("Suggested \"{}\": it waits in Needs you with Add / Not now.", j.title))
    }
}


// --- The main chat's read tools (`main_chat`, plan phase 2). Offered only in the main chat, only when `[main] enabled`. ---

fn main_chat_of(ctx: &ToolCtx<'_>) -> anyhow::Result<std::sync::Arc<crate::core::Core>> {
    if !crate::main_chat::tools_on(ctx.session_id) {
        anyhow::bail!("this tool only works in the main chat");
    }
    crate::core::global().ok_or_else(|| anyhow::anyhow!("the main chat's tools aren't available here"))
}

/// Shared context: the worker adds one finding to its task's record (`shared_context`). Only in a task's thread.
pub struct TaskNote;
#[async_trait]
impl Tool for TaskNote {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            crate::shared_context::TASK_NOTE,
            "Add one finding to this task's record as you go (a fact, a decision, a number, a file you made), in one short sentence. The chat that started the task reads the record instead of this whole thread.",
            json!({ "type": "object", "properties": { "finding": { "type": "string" } }, "required": ["finding"] }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let core = crate::core::global().ok_or_else(|| anyhow::anyhow!("task records aren't available here"))?;
        core.task_note(ctx.session_id, args.get("finding").and_then(|v| v.as_str()).unwrap_or_default()).map_err(|e| anyhow::anyhow!(e))
    }
}

/// `task_note` is offered: shared context is on and this chat is a task's thread.
pub fn task_note_on(session_id: &str) -> bool {
    crate::shared_context::on() && crate::jobs::task_of_thread(session_id).is_some()
}

/// Tier 0: lists the chats that report to the main chat.
pub struct ChatsList;
#[async_trait]
impl Tool for ChatsList {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "chats_list",
            "List the user's other chats that report to this main chat: id, title, where it started, last activity, open tasks, whether it waits on the user and whether it is kept local. Use it to see what's going on before reading or posting.",
            json!({ "type": "object", "properties": {} }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, _args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let core = main_chat_of(ctx)?;
        Ok(crate::main_chat::render_list(&core.main_children(ctx.session_id).await))
    }
}

/// Tier 0: `chat_summary` (a short look) or `chat_read` (up to 20 turns) of one chat under the main chat. A chat kept
/// local shows only its title and status when a cloud model may see the result.
pub struct ChatRead {
    pub full: bool,
}
#[async_trait]
impl Tool for ChatRead {
    fn def(&self) -> ToolDef {
        let (name, what) = if self.full {
            ("chat_read", "Read the recent turns (up to 20) of one chat that reports to this main chat.")
        } else {
            ("chat_summary", "A short look at one chat that reports to this main chat: its summary and last few turns.")
        };
        ToolDef::function(
            name,
            &format!("{what} Take the id from chats_list. A chat kept on the local model (Money, Mail) shows only its title and status here."),
            json!({ "type": "object", "properties": { "id": { "type": "string", "description": "The chat's id from chats_list." } }, "required": ["id"] }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::Ambient
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let core = main_chat_of(ctx)?;
        let id = args.get("id").and_then(|v| v.as_str()).unwrap_or_default().trim();
        core.main_read(ctx.session_id, id, ctx.cloud, self.full).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// `chat_post`: posts into a chat under the main chat and runs a turn there with that chat's own settings. The approval is
/// asked inside (`Core::main_post`), so trusted mode never skips it.
pub struct ChatPost;
#[async_trait]
impl Tool for ChatPost {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "chat_post",
            "Post a message into one of the chats that report to this main chat, and let that chat answer it with its own settings (a Money or Mail chat answers on the local model). The user approves each post. Take the id from chats_list.",
            json!({ "type": "object", "properties": {
                "id": { "type": "string", "description": "The chat's id from chats_list." },
                "text": { "type": "string", "description": "The message, written as the user would ask it." }
            }, "required": ["id", "text"] }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let core = main_chat_of(ctx)?;
        let get = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        core.main_post(ctx.session_id, get("id").trim(), &get("text"), ctx.cloud).await.map_err(|e| anyhow::anyhow!(e))
    }
}

/// `chat_close`: closes a chat under the main chat and stops its open tasks. Asks every time.
pub struct ChatClose;
#[async_trait]
impl Tool for ChatClose {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "chat_close",
            "Close one of the chats that report to this main chat once its work is done: it is marked closed and its open tasks are stopped. The user approves each close.",
            json!({ "type": "object", "properties": { "id": { "type": "string", "description": "The chat's id from chats_list." } }, "required": ["id"] }),
        )
    }
    fn tier(&self) -> Tier {
        Tier::FreeWrite
    }
    async fn execute(&self, args: &Value, ctx: &ToolCtx<'_>) -> anyhow::Result<String> {
        let core = main_chat_of(ctx)?;
        let id = args.get("id").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
        core.main_close(ctx.session_id, &id).await.map_err(|e| anyhow::anyhow!(e))
    }
}
