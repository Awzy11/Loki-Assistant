use crate::claude::ClaudeClient;
use crate::knowledge::{import::vault as vault_import, KnowledgeStore, QueryFilter};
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

pub struct ToolRegistry {
    tools: HashMap<String, Box<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self { tools: HashMap::new() }
    }

    pub fn register(&mut self, tool: Box<dyn Tool>) {
        let name = tool.def().function.name.clone();
        self.tools.insert(name, tool);
    }

    pub fn definitions(&self) -> Vec<ToolDef> {
        self.tools.values().map(|t| t.def()).collect()
    }

    /// Fail-closed, same property `permissions::tier_of` had before this refactor: a tool
    /// name not present in the registry — i.e. registered wrong, or simply forgotten — is
    /// treated as `LocalOnly` rather than `Ambient`. This is the one property that must
    /// survive every future change to how tools get registered.
    pub fn tier_of(&self, name: &str) -> Tier {
        self.tools.get(name).map(|t| t.tier()).unwrap_or(Tier::LocalOnly)
    }

    pub async fn execute(&self, name: &str, args: &Value, ctx: &ToolCtx<'_>) -> String {
        match self.tools.get(name) {
            Some(tool) => match tool.execute(args, ctx).await {
                Ok(s) => s,
                Err(e) => format!("error: {e}"),
            },
            None => format!("error: unknown tool '{name}'"),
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
