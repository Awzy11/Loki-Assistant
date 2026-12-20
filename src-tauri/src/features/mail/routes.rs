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
        .route("/api/v1/mail/status", get(v1_mail_status))
        .route("/api/v1/mail/review/start", post(v1_mail_review_start))
        .route("/api/v1/mail/review/status", get(v1_mail_review_status))
        .route("/api/v1/mail/review", get(v1_mail_review))
        .route("/api/v1/mail/plan", get(v1_mail_plan))
        .route("/api/v1/mail/inbox", get(v1_mail_inbox))
        .route("/api/v1/mail/newsletters", get(v1_newsletters))
        .route("/api/v1/mail/newsletters/digested", post(v1_newsletters_digested))
        .route("/api/v1/mail/newsletters/senders", get(v1_newsletter_senders).post(v1_newsletter_sender_set))
        .route("/api/v1/mail/inbox/status", get(v1_mail_inbox_status))
        .route("/api/v1/mail/inbox/scan", post(v1_mail_inbox_scan))
        .route("/api/v1/mail/inbox/act", post(v1_mail_inbox_act))
        .route("/api/v1/mail/inbox/message", get(v1_mail_inbox_message))
        .route("/api/v1/mail/inbox/draft", post(v1_mail_inbox_draft))
}

#[derive(Deserialize)]
struct SenderSetRequest {
    address: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    bucket: String,
}

#[derive(Deserialize)]
struct InboxScanRequest {
    #[serde(default)]
    matrix: bool,
}

#[derive(Deserialize)]
struct InboxDraftRequest {
    account: String,
    id: String,
}

#[derive(Deserialize)]
struct InboxActRequest {
    account: String,
    ids: Vec<String>,
    action: String,
}

#[derive(Deserialize)]
struct DigestedRequest {
    ids: Vec<String>,
}

/// `GET /api/v1/mail/inbox` — every inbox message with its sorting, for the dashboard (the signed-in user's own mail).
async fn v1_mail_inbox() -> Json<serde_json::Value> {
    Json(crate::mail_inbox::page_json())
}

async fn v1_mail_inbox_act(Json(req): Json<InboxActRequest>) -> Result<String, (StatusCode, String)> {
    crate::mail_inbox::act(&req.account, &req.ids, &req.action).await.map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn v1_mail_inbox_draft(State(core): State<Arc<Core>>, Json(req): Json<InboxDraftRequest>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let Some(p) = core.local_llm() else { return Err((StatusCode::SERVICE_UNAVAILABLE, "no local model is available".into())) };
    crate::mail_inbox::draft(p, &req.account, &req.id).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/mail/inbox/message?account=&id=` — one message's text for the in-app viewer.
async fn v1_mail_inbox_message(Query(params): Query<HashMap<String, String>>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (Some(a), Some(i)) = (params.get("account"), params.get("id")) else { return Err((StatusCode::BAD_REQUEST, "account and id are required".into())) };
    crate::mail::read_message(a, i).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn v1_mail_inbox_scan(State(core): State<Arc<Core>>, Json(req): Json<InboxScanRequest>) -> Result<StatusCode, (StatusCode, String)> {
    let Some(p) = core.local_llm() else { return Err((StatusCode::SERVICE_UNAVAILABLE, "no local model is available".into())) };
    tokio::spawn(crate::mail_inbox::scan(p, req.matrix));
    Ok(StatusCode::ACCEPTED)
}

/// `GET /api/v1/mail/inbox/status` — counts only.
async fn v1_mail_inbox_status() -> Json<serde_json::Value> {
    Json(crate::mail_inbox::status_json())
}

async fn v1_mail_plan(State(core): State<Arc<Core>>) -> String {
    core.mail_plan()
}

/// `GET /api/v1/mail/review` — the review as a page (contains senders and subjects: the user's screens only).
async fn v1_mail_review(State(core): State<Arc<Core>>) -> Json<crate::needs_you::Briefing> {
    Json(core.mail_review_page())
}

/// `POST /api/v1/mail/review/start` — begin the local-only inbox review (the local model reads a sample of unread mail).
async fn v1_mail_review_start(State(core): State<Arc<Core>>) -> Result<StatusCode, (StatusCode, String)> {
    core.start_mail_review().map(|_| StatusCode::ACCEPTED).map_err(|e| (StatusCode::CONFLICT, e))
}

/// `GET /api/v1/mail/review/status` — progress and estimated counts per class. Counts only.
async fn v1_mail_review_status(State(core): State<Arc<Core>>) -> Json<serde_json::Value> {
    Json(core.mail_review_status())
}

/// `GET /api/v1/mail/status` — which mail accounts are authorized and their unread counts. Counts only: no sender,
/// subject or text ever comes out of this endpoint.
async fn v1_mail_status() -> Json<serde_json::Value> {
    let Some(data) = crate::mail::dashboard_data().await else { return Json(serde_json::json!({ "configured": false, "accounts": [] })) };
    let accounts: Vec<serde_json::Value> = data.iter().map(|(email, unread, msgs)| serde_json::json!({ "email": email, "unread": unread, "shown": msgs.len() })).collect();
    let labels: serde_json::Map<String, serde_json::Value> = crate::mail::label_stats().await.into_iter().collect();
    Json(serde_json::json!({ "configured": true, "accounts": accounts, "labels": labels }))
}

/// `POST /api/v1/mail/newsletters/senders` — tag a sender `news`, `market` or `ignore` (empty bucket clears it).
async fn v1_newsletter_sender_set(Json(req): Json<SenderSetRequest>) -> Result<StatusCode, (StatusCode, String)> {
    crate::newsletters::set_bucket(&req.address, &req.name, &req.bucket).map(|_| StatusCode::NO_CONTENT).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `GET /api/v1/mail/newsletters/senders` — who writes to the inbox (names and counts only) and which bucket each is tagged for.
async fn v1_newsletter_senders() -> Json<serde_json::Value> {
    Json(crate::newsletters::senders_json())
}

/// `GET /api/v1/mail/newsletters?bucket=news|market&limit=` — recent messages from the senders tagged for that bucket, for the
/// morning workflows. The text is for a local model only; the n8n workflows summarize it on the local model and nowhere else.
async fn v1_newsletters(Query(params): Query<HashMap<String, String>>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let bucket = params.get("bucket").map(String::as_str).unwrap_or("news");
    let limit = params.get("limit").and_then(|l| l.parse().ok()).unwrap_or(12);
    crate::newsletters::pending(bucket, limit).await.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

/// `POST /api/v1/mail/newsletters/digested` — the workflow reports which messages made it into a digest.
async fn v1_newsletters_digested(Json(req): Json<DigestedRequest>) -> StatusCode {
    crate::newsletters::mark_digested(&req.ids).await;
    StatusCode::NO_CONTENT
}

