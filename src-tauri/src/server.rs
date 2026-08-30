use crate::config_api::{self, BackendInput, PublicBackend};
use crate::core::{Core, SendMessageError};
use crate::knowledge::SearchResult;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Json},
    routing::{get, post},
    Router,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

/// `section` is `"llm"` or `"embedding"`. Reads/writes `config.toml` + the encrypted
/// secrets file directly, independent of `core` — a save here takes effect on Loki's next
/// restart, not live.
async fn get_llm_config(Path(section): Path<String>) -> Result<Json<Option<PublicBackend>>, (StatusCode, String)> {
    config_api::get_backend(&section).map(Json).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn save_llm_config(
    Path(section): Path<String>,
    Json(input): Json<BackendInput>,
) -> Result<StatusCode, (StatusCode, String)> {
    config_api::save_backend(&section, input)
        .map(|_| StatusCode::NO_CONTENT)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// Dedicated pair for `[claude]` — see `config_api::get_claude_config`'s doc comment for why
/// this doesn't go through the generic `{section}` handlers above (vendor/api_key-shaped,
/// doesn't fit `binary_path`/`timeout_secs`/`routine_working_dir`).
async fn get_claude_config() -> Result<Json<crate::config::ClaudeConfig>, (StatusCode, String)> {
    config_api::get_claude_config().map(Json).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn save_claude_config(Json(input): Json<crate::config::ClaudeConfig>) -> Result<StatusCode, (StatusCode, String)> {
    config_api::save_claude_config(input)
        .map(|_| StatusCode::NO_CONTENT)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

// --- /api/v1/* — the external integration surface (Phase 2.5) ---

#[derive(Deserialize)]
struct V1ChatRequest {
    #[serde(default)]
    session_id: Option<String>,
    message: String,
}

#[derive(serde::Serialize)]
struct V1ChatResponse {
    session_id: String,
    reply: String,
    /// Lets the frontend show a "you're mid-routine, type /exit to leave" indicator without
    /// knowing anything about how Routine Mode works internally. See `Core::is_in_routine_mode`.
    in_routine_mode: bool,
}

/// Session-scoped chat — unlike legacy `/api/message` (always `DEFAULT_SESSION`), an
/// external caller gets its own independent conversation. Omit `session_id` to start a new
/// one; the response always echoes back which session was used.
async fn v1_chat(
    State(core): State<Arc<Core>>,
    Json(req): Json<V1ChatRequest>,
) -> Result<Json<V1ChatResponse>, (StatusCode, String)> {
    let session_id = req.session_id.unwrap_or_else(|| core.new_session());
    // allow_routines: true — this handler sits behind bearer-token auth (see `router()`),
    // which is the deliberate gate for Routine Mode's real Claude Code session access.
    core.send_message_in_session(&session_id, req.message, true)
        .await
        .map(|reply| {
            let in_routine_mode = core.is_in_routine_mode(&session_id);
            Json(V1ChatResponse { session_id, reply, in_routine_mode })
        })
        .map_err(|e| {
            let status = match &e {
                SendMessageError::Busy => StatusCode::CONFLICT,
                SendMessageError::Other(_) => StatusCode::INTERNAL_SERVER_ERROR,
            };
            (status, e.to_string())
        })
}

#[derive(Deserialize)]
struct V1QueryRequest {
    query: String,
    #[serde(default = "default_query_n")]
    n: u32,
    #[serde(default)]
    session_id: Option<String>,
}

fn default_query_n() -> u32 {
    5
}

/// Direct knowledge-store query, bypassing the chat loop — the "plug context into other
/// things" capability: another app asks "what does Loki know about X" and gets ranked
/// context back to build its own prompt with, without a full conversational round trip.
async fn v1_query(
    State(core): State<Arc<Core>>,
    Json(req): Json<V1QueryRequest>,
) -> Result<Json<Vec<SearchResult>>, (StatusCode, String)> {
    core.query_knowledge(&req.query, req.n, req.session_id)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct V1IngestRequest {
    #[serde(default)]
    title: Option<String>,
    content: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(serde::Serialize)]
struct V1IngestResponse {
    chunk_ids: Vec<String>,
}

/// Lets an external caller push content directly into Loki's knowledge store — the inverse
/// of `v1_query`, and the inverse direction of Phase 4/5's pull-based PKMS import/connect
/// (e.g. an n8n workflow handing Loki a fact to remember without a chat turn).
async fn v1_ingest(
    State(core): State<Arc<Core>>,
    Json(req): Json<V1IngestRequest>,
) -> Result<Json<V1IngestResponse>, (StatusCode, String)> {
    core.ingest_external(req.title, req.content, req.tags, req.session_id)
        .await
        .map(|chunk_ids| Json(V1IngestResponse { chunk_ids }))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(serde::Serialize)]
struct V1HistoryResponse {
    turns: Vec<crate::core::ChatTurn>,
    in_routine_mode: bool,
}

async fn v1_history(State(core): State<Arc<Core>>, Query(params): Query<HashMap<String, String>>) -> impl IntoResponse {
    let session_id = params.get("session_id").cloned().unwrap_or_else(|| "default".to_string());
    let turns = core.get_history_in_session(&session_id).await;
    let in_routine_mode = core.is_in_routine_mode(&session_id);
    Json(V1HistoryResponse { turns, in_routine_mode })
}

/// Builds the HTTP API router. `static_dir`, if given, is the built frontend
/// (`npm run build`'s `dist/` output) — same one Tauri bundles into the desktop
/// app — served at `/`, with unmatched routes falling back to `index.html` so
/// this is a genuine standalone deployment, not just an API.
///
/// Every route sits behind bearer-token auth (`auth.rs`) — `/api/config/*`, `/api/v1/*`.
/// There used to also be an unauthenticated legacy `/api/message`/`/api/history` pair (v0,
/// predating sessions and Routine Mode), justified at the time by "the chat UI has no token
/// plumbing to call anything else with." That stopped being true once the frontend migrated
/// to the session-scoped v1 path — the UI does have token plumbing now, it just doesn't call
/// the legacy routes — but the routes themselves stayed open with no remaining justification:
/// full local-model chat, real vault reads/writes, unauthenticated, reachable by anything on
/// the LAN/Tailscale. Removed entirely (2026-08-30) rather than patched, since nothing legit
/// depends on them anymore — see `core.rs`'s `new_session` doc comment for the fuller story.
pub fn router(core: Arc<Core>, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/config/{section}", get(get_llm_config).post(save_llm_config))
        .route("/api/config/claude", get(get_claude_config).post(save_claude_config))
        .route("/api/v1/chat", post(v1_chat))
        .route("/api/v1/query", post(v1_query))
        .route("/api/v1/ingest", post(v1_ingest))
        .route("/api/v1/history", get(v1_history))
        .route_layer(middleware::from_fn(crate::auth::require_bearer_token))
        .with_state(core.clone());

    // A separate token from the rest of `/api/v1/*` — this one gets handed to the Pebble
    // Index 01's phone companion app, a *device*, not typed into Settings once by the owner
    // himself. Same handler as `/api/v1/chat` (a voice note is just a chat message from a
    // different kind of caller) — conversation logging to `98 - Loki Conversations/` is
    // therefore automatic, for free, via the same path every other chat turn already takes.
    // No live push/desktop notification on the reply yet (deliberately deferred — see
    // "Webhook" in the README); check `98 - Loki Conversations/` or the chat UI to see it.
    let webhook = Router::new()
        .route("/api/v1/webhook/voice-note", post(v1_chat))
        .route_layer(middleware::from_fn(crate::auth::require_webhook_token))
        .with_state(core);

    let combined = api.merge(webhook).layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any));

    match static_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            let serve_dir = ServeDir::new(&dir).not_found_service(ServeFile::new(index));
            combined.fallback_service(serve_dir)
        }
        None => combined,
    }
}
