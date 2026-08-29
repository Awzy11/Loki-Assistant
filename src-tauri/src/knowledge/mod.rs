pub mod chunking;
pub mod import;
pub mod sqlite_store;
pub mod tags;

pub use sqlite_store::SqliteKnowledgeStore;

use async_trait::async_trait;
use serde::Serialize;

/// Scoping for a query — restrict to a source type (e.g. only vault notes, not chat history)
/// or a chat session (only this conversation's prior turns).
#[derive(Debug, Clone, Default)]
pub struct QueryFilter {
    pub source_type: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub id: String,
    pub title: Option<String>,
    pub snippet: String,
    pub distance: f64,
}

/// A document to ingest — one note, one chat message, one imported/connected item.
/// `source_type` + `source_id` together are the idempotency key (mirrors Muninn's
/// idempotent-by-source-id ingest pattern): re-ingesting the same pair replaces rather than
/// duplicates. `session_id` is set for `source_type: "chat_message"` rows so a query can be
/// scoped to "this conversation" — `None` for everything else (vault notes, imports).
pub struct IngestDoc {
    pub source_type: String,
    pub source_id: String,
    pub title: Option<String>,
    pub content: String,
    pub tags: Vec<String>,
    pub session_id: Option<String>,
}

/// A swappable knowledge/context store.
#[async_trait]
pub trait KnowledgeStore: Send + Sync {
    async fn query(&self, query: &str, n: u32, filter: QueryFilter) -> anyhow::Result<Vec<SearchResult>>;

    /// Returns the chunk IDs written, for later deletion — same bookkeeping pattern
    /// Muninn uses (store chunk IDs on the owning row so a delete/update knows what
    /// to remove from the vector index without a full re-scan).
    async fn ingest(&self, doc: IngestDoc) -> anyhow::Result<Vec<String>>;

    async fn delete(&self, chunk_ids: &[String]) -> anyhow::Result<()>;
}
