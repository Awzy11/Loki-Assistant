use crate::bridge::{self, Bridge};
use crate::claude::ClaudeClient;
use crate::knowledge::{import::vault as vault_import, KnowledgeStore, QueryFilter};
use crate::mcp_hub::McpHub;
use crate::tool_policy::ToolPolicy;
use crate::obsidian::ObsidianClient;
use crate::permissions::Tier;
use crate::providers::ToolDef;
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
];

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

    /// Unwraps the `call_tool` meta-tool into the tool it actually invokes, so gating, the
    /// content classifier, approval prompts and rules all see the real tool name and arguments.
    pub fn resolve(&self, name: &str, args: &Value) -> (String, Value) {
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
                    let desc: String = t.description.chars().take(400).collect();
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

    /// The 7 tools Loki v0 already had, ported into the registry unchanged in behavior.
    pub fn default_registry() -> Self {
        let mut r = Self::new();
        r.register(Box::new(ListFilesInVault));
        r.register(Box::new(ListFilesInDir));
        r.register(Box::new(ReadFile));
        r.register(Box::new(AppendContent));
        r.register(Box::new(SimpleSearch));
        r.register(Box::new(SemanticSearchVault));
        r.register(Box::new(EscalateToClaude));
        r.register(Box::new(DeleteFile));
        r.register(Box::new(ReadGuidance));
        r.register(Box::new(ReadMemory));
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
                    "path": { "type": "string", "description": "File path relative to vault root, e.g. '10 - Daily/2026-08-06.md'" }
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
        let content = ctx.obsidian.read_file(path).await?;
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
            "Hand a question to Claude Code (the owner's own Pro subscription, running non-interactively on this machine) when it needs better reasoning than you can reliably provide. Pass a complete, self-contained prompt — Claude has no vault access of its own in this call, so include any relevant context you've already gathered.",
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
                description: "Read a text file on the owner's computer (the device running the Loki desktop app). Returns numbered lines.",
                schema: json!({"type":"object","properties":{
                    "path":{"type":"string","description":"Absolute path, or relative to the home directory"},
                    "offset":{"type":"integer","description":"1-based first line to return"},
                    "limit":{"type":"integer","description":"Max lines to return (default 2000)"}},"required":["path"]}),
                tier: Tier::Ambient,
            },
            DeviceTool {
                name: "device_list_dir",
                description: "List a directory on the owner's computer. Directories end with '/'.",
                schema: json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}),
                tier: Tier::Ambient,
            },
            DeviceTool {
                name: "device_write_file",
                description: "Create or overwrite a file on the owner's computer. He is asked to approve each write.",
                schema: json!({"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}),
                tier: Tier::ConfirmRequired,
            },
            DeviceTool {
                name: "device_edit_file",
                description: "Replace text in an existing file on the owner's computer. old_string must match exactly once unless replace_all is true. He is asked to approve each edit.",
                schema: json!({"type":"object","properties":{
                    "path":{"type":"string"},"old_string":{"type":"string"},"new_string":{"type":"string"},
                    "replace_all":{"type":"boolean"}},"required":["path","old_string","new_string"]}),
                tier: Tier::ConfirmRequired,
            },
            DeviceTool {
                name: "device_run_command",
                description: "Run a shell command on the owner's computer and return its output. He is asked to approve each command.",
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
            "Run an MCP tool found with search_tools. Pass its full name and its arguments object. Tools outside the pre-approved set ask the owner to approve first.",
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

/// Loads a section of the owner's standing instructions (CLAUDE.md) that the system prompt only
/// indexes.
struct ReadGuidance;

#[async_trait]
impl Tool for ReadGuidance {
    fn def(&self) -> ToolDef {
        ToolDef::function(
            "read_guidance",
            "Load a section of the owner's standing instructions (CLAUDE.md) listed under 'Other sections' in your system prompt — vault conventions, infrastructure and hosts, MCP/tool notes, training and school formats. Call it before working in that area.",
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
