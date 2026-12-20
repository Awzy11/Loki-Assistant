//! HTTP routes for this feature, moved from server.rs. server.rs merges them into the authenticated
//! `/api/v1` router (behind the bearer-token layer), so paths, handlers and limits are unchanged.
#![allow(unused_imports)]
use crate::core::Core;
use axum::{
    body::Bytes,
    extract::{Multipart, Path, Query, RawQuery, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Json},
    routing::{get, post},
    Router,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

pub fn routes() -> Router<Arc<Core>> {
    Router::new()
        .route("/api/v1/tasks/mark", post(v1_tasks_mark))
        .route("/api/v1/tasks/mark-item", post(v1_tasks_mark_item))
        .route("/api/v1/backlog/item", get(v1_backlog_item).post(v1_backlog_edit))
        .route("/api/v1/captures", get(v1_captures).post(v1_add_capture))
        .route("/api/v1/notes/find", get(v1_notes_find))
        .route("/api/v1/notes/pdf", get(v1_notes_pdf))
        .route("/api/v1/notes/plan", post(v1_notes_plan))
        .route("/api/v1/notes/apply", post(v1_notes_apply))
        .route("/api/v1/extract", post(v1_extract))
        .route("/api/v1/extract/apply", post(v1_extract_apply))
}

#[derive(Deserialize)]
struct TaskMarkRequest {
    path: String,
    text: String,
    #[serde(default)]
    section: String,
    /// true = tick, false = reopen, absent = comment only
    #[serde(default)]
    done: Option<bool>,
    #[serde(default)]
    comment: String,
}

#[derive(Deserialize)]
struct TaskItemRequest {
    path: String,
    list: String,
    n: usize,
    done: bool,
}

#[derive(Deserialize)]
struct NotesPlanRequest {
    #[serde(default)]
    title: String,
    text: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    targets: Vec<String>,
}

#[derive(Deserialize)]
struct NotesFindQuery {
    q: String,
}

#[derive(Deserialize)]
struct NotesApplyRequest {
    proposals: Vec<crate::notes_ai::NoteProposal>,
}

#[derive(Deserialize)]
struct NotePdfQuery {
    path: String,
}

#[derive(Deserialize)]
struct ExtractRequest {
    source: String,
    #[serde(default)]
    account: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    label: String,
}

#[derive(Deserialize)]
struct ExtractApplyRequest {
    key: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    link: String,
    proposals: Vec<crate::extract::Proposal>,
}

#[derive(Deserialize)]
struct CaptureRequest {
    text: String,
}

#[derive(Deserialize)]
struct BacklogPathQuery {
    path: String,
}

#[derive(Deserialize)]
struct BacklogEditRequest {
    path: String,
    action: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    base: String,
    #[serde(default)]
    comment: String,
    #[serde(default)]
    status: String,
}

/// `POST /api/v1/captures` — add one capture to today's note.
async fn v1_add_capture(State(core): State<Arc<Core>>, Json(r): Json<CaptureRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.add_capture(&r.text).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/backlog/item` — save, comment on, set the status of, or close one backlog item.
async fn v1_backlog_edit(State(core): State<Arc<Core>>, Json(r): Json<BacklogEditRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.backlog_edit(&r.path, &r.action, &r.content, &r.base, &r.comment, &r.status).await.map(|m| Json(serde_json::json!({ "message": m }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/backlog/item?path=` — the whole backlog note.
async fn v1_backlog_item(State(core): State<Arc<Core>>, axum::extract::Query(q): axum::extract::Query<BacklogPathQuery>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.backlog_item(&q.path).await.map(|c| Json(serde_json::json!({ "content": c }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/captures` — today's captures.
async fn v1_captures(State(core): State<Arc<Core>>) -> Json<serde_json::Value> {
    Json(core.captures().await)
}

/// `POST /api/v1/extract` — the local model proposes action items and events from a message or text. Writes nothing.
async fn v1_extract(State(core): State<Arc<Core>>, Json(req): Json<ExtractRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.extract_run(&req.source, &req.account, &req.id, &req.text, &req.label).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/extract/apply` — writes only what the user approved.
async fn v1_extract_apply(State(core): State<Arc<Core>>, Json(req): Json<ExtractApplyRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.extract_apply(&req.key, &req.label, &req.link, req.proposals).await.map(|r| Json(serde_json::json!({ "results": r }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/notes/apply` — writes only what the user approved.
async fn v1_notes_apply(State(core): State<Arc<Core>>, Json(r): Json<NotesApplyRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.notes_apply(r.proposals).await.map(|x| Json(serde_json::json!({ "results": x }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/notes/find?q=` — vault notes matching a search, for choosing where a note is added.
async fn v1_notes_find(State(core): State<Arc<Core>>, axum::extract::Query(q): axum::extract::Query<NotesFindQuery>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.notes_find(&q.q).await.map(|p| Json(serde_json::json!({ "paths": p }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/notes/pdf?path=` — a vault note as a PDF handout (pandoc + WeasyPrint on this machine).
async fn v1_notes_pdf(State(core): State<Arc<Core>>, axum::extract::Query(q): axum::extract::Query<NotePdfQuery>) -> Result<axum::response::Response, (StatusCode, String)> {
    use axum::response::IntoResponse;
    if !q.path.ends_with(".md") || q.path.contains("..") {
        return Err((StatusCode::BAD_REQUEST, "not a note path".into()));
    }
    let text = core.obsidian.read_file(&q.path).await.map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let pdf = crate::pdf_export::render(&text).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let name = q.path.rsplit('/').next().unwrap_or("note.md").trim_end_matches(".md").replace(['"', '\\'], "");
    Ok(([
        (axum::http::header::CONTENT_TYPE, "application/pdf".to_string()),
        (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}.pdf\"")),
    ], pdf).into_response())
}

/// `POST /api/v1/notes/plan` — the local model proposes how to file a note. Writes nothing.
async fn v1_notes_plan(State(core): State<Arc<Core>>, Json(r): Json<NotesPlanRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.notes_plan(&r.title, &r.text, &r.mode, &r.targets).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn v1_tasks_mark(State(core): State<Arc<Core>>, Json(req): Json<TaskMarkRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.mark_task(&req.path, &req.text, &req.section, req.done, &req.comment).await.map(|m| Json(serde_json::json!({ "message": m }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/tasks/mark-item` — tick or reopen one of today's 3, or one of the sprint's active items.
async fn v1_tasks_mark_item(State(core): State<Arc<Core>>, Json(req): Json<TaskItemRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.mark_item(&req.path, &req.list, req.n, req.done).await.map(|m| Json(serde_json::json!({ "message": m }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

