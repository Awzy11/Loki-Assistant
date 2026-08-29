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

#[derive(Deserialize)]
struct SendMessageRequest {
    message: String,
}

async fn send_message(
    State(core): State<Arc<Core>>,
    Json(req): Json<SendMessageRequest>,
) -> Result<Json<String>, (StatusCode, String)> {
    core.send_message(req.message).await.map(Json).map_err(|e| {
        let status = match &e {
            SendMessageError::Busy => StatusCode::CONFLICT,
            SendMessageError::Other(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, e.to_string())
    })
}

async fn get_history(State(core): State<Arc<Core>>) -> impl IntoResponse {
    Json(core.get_history().await)
}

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

async fn v1_history(State(core): State<Arc<Core>>, Query(params): Query<HashMap<String, String>>) -> impl IntoResponse {
    let session_id = params.get("session_id").cloned().unwrap_or_else(|| "default".to_string());
    Json(core.get_history_in_session(&session_id).await)
}

/// Builds the HTTP API router. `static_dir`, if given, is the built frontend
/// (`npm run build`'s `dist/` output) — same one Tauri bundles into the desktop
/// app — served at `/`, with unmatched routes falling back to `index.html` so
/// this is a genuine standalone deployment, not just an API.
///
/// Two trust levels: legacy `/api/message`/`/api/history` (unauthenticated, same as v0 —
/// the existing desktop/web chat UI calls these with no token plumbing) and everything else
/// added since Phase 1 (`/api/config/*`, `/api/v1/*`), which sits behind bearer-token auth
/// — see `auth.rs`. `/api/config/*` predates this middleware (added in Phase 1) and was
/// flagged then as riskier than the legacy routes; it's retrofitted here rather than left
/// exposed.
pub fn router(core: Arc<Core>, static_dir: Option<PathBuf>) -> Router {
    let legacy = Router::new()
        .route("/api/message", post(send_message))
        .route("/api/history", get(get_history))
        .with_state(core.clone());

    let authenticated = Router::new()
        .route("/api/config/{section}", get(get_llm_config).post(save_llm_config))
        .route("/api/v1/chat", post(v1_chat))
        .route("/api/v1/query", post(v1_query))
        .route("/api/v1/ingest", post(v1_ingest))
        .route("/api/v1/history", get(v1_history))
        .route_layer(middleware::from_fn(crate::auth::require_bearer_token))
        .with_state(core);

    let api = legacy.merge(authenticated).layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any));

    match static_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            let serve_dir = ServeDir::new(&dir).not_found_service(ServeFile::new(index));
            api.fallback_service(serve_dir)
        }
        None => api,
    }
}
