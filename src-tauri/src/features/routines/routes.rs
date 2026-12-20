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
        .route("/api/v1/routines", get(v1_routines))
        .route("/api/v1/routine-form", get(v1_routine_form).post(v1_routine_form_save))
        .route("/api/v1/routine-form/draft", post(v1_routine_form_draft))
        .route("/api/v1/forms/csc/pdf", post(v1_csc_pdf).layer(axum::extract::DefaultBodyLimit::max(15 * 1024 * 1024)))
        .route("/api/v1/forms/{name}", get(v1_form).post(v1_form_post))
        .route("/api/v1/tasks/ensure-routines", post(v1_ensure_routines))
}

#[derive(Deserialize)]
struct RoutineFormRequest {
    kind: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    field: String,
    #[serde(default)]
    values: crate::routine_forms::Values,
}

/// `POST /api/v1/tasks/mark` — tick, reopen or comment on one checkbox task in a daily or sprint note.
#[derive(Deserialize)]
struct RoutineFormQuery {
    kind: String,
    #[serde(default)]
    date: String,
}

#[derive(Deserialize)]
struct EnsureRoutinesRequest {
    path: String,
}

/// `POST /api/v1/forms/csc/pdf` — a schedule PDF as the request body; its dated items are returned for review. Nothing is stored.
async fn v1_csc_pdf(State(core): State<Arc<Core>>, body: axum::body::Bytes) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.csc_pdf(body.to_vec()).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/tasks/ensure-routines` — adds the day's (or sprint's) routine to-dos to its note if they're missing.
async fn v1_ensure_routines(State(core): State<Arc<Core>>, Json(req): Json<EnsureRoutinesRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.ensure_routines(&req.path).await.map(|added| Json(serde_json::json!({ "added": added }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/forms/{name}` — what a routine form starts with (journal, csc, bow, eow, inbox, backlog, bom, boq).
async fn v1_form(State(core): State<Arc<Core>>, Path(name): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.form_get(&name, &q).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/forms/{name}` — a form's action (`apply`, `save`, or an optional model suggestion).
async fn v1_form_post(State(core): State<Arc<Core>>, Path(name): Path<String>, Json(body): Json<serde_json::Value>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.form_post(&name, body).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/routine-form` — what the morning or evening form starts with.
async fn v1_routine_form(State(core): State<Arc<Core>>, Query(q): Query<RoutineFormQuery>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.routine_form(&q.kind, &q.date).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/routine-form/draft` — a local model drafts one field. Nothing is written.
async fn v1_routine_form_draft(State(core): State<Arc<Core>>, Json(r): Json<RoutineFormRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.routine_form_draft(&r.kind, &r.date, &r.field, r.values).await.map(|text| Json(serde_json::json!({ "text": text }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/routine-form` — writes a submitted form into the daily note.
async fn v1_routine_form_save(State(core): State<Arc<Core>>, Json(r): Json<RoutineFormRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    core.routine_form_save(&r.kind, &r.date, r.values).await.map(|done| Json(serde_json::json!({ "done": done }))).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/routines` — the routines in the profile: what each tab's buttons run.
async fn v1_routines() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "routines": crate::profile::get().routines }))
}

