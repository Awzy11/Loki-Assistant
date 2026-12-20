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
use crate::server::{meeting_path_ok, meeting_url};

pub fn routes() -> Router<Arc<Core>> {
    Router::new()
        .route("/api/v1/meeting-vault/{id}", post(v1_meeting_vault))
        .route("/api/v1/meeting/{*rest}", axum::routing::any(v1_meeting_proxy).layer(axum::extract::DefaultBodyLimit::max(300 * 1024 * 1024)))
}

/// `/api/v1/meeting/*` — the Meeting assistant. Forwards to the meeting worker (Mimir) on this server, behind Loki's sign-in.
/// Request bodies go through unchanged with their Content-Type (chunk and file uploads are multipart); replies are streamed
/// (meeting audio, exports). Ask can take two Claude calls plus an engine run, so the wait is long.
async fn v1_meeting_proxy(method: Method, Path(rest): Path<String>, RawQuery(query): RawQuery, headers_in: HeaderMap, body: Bytes) -> Result<axum::response::Response, (StatusCode, String)> {
    if !meeting_path_ok(&method, &rest) {
        return Err((StatusCode::NOT_FOUND, "not a meeting endpoint".into()));
    }
    let url = format!("{}/api/{rest}{}", meeting_url(), query.map(|q| format!("?{q}")).unwrap_or_default());
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let mut req = client.request(method, &url);
    if !body.is_empty() {
        let ct = headers_in.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/json").to_string();
        req = req.header("content-type", ct).body(body.to_vec());
    }
    let up = req.send().await.map_err(|e| (StatusCode::BAD_GATEWAY, format!("the meeting assistant didn't answer: {e}")))?;
    let status = StatusCode::from_u16(up.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut headers = HeaderMap::new();
    for h in ["content-type", "content-disposition", "content-length"] {
        if let Some(v) = up.headers().get(h) {
            if let Ok(v) = axum::http::HeaderValue::from_bytes(v.as_bytes()) {
                headers.insert(axum::http::HeaderName::from_static(h), v);
            }
        }
    }
    Ok((status, headers, axum::body::Body::from_stream(up.bytes_stream())).into_response())
}

/// `POST /api/v1/meeting-vault/{id}` — save a meeting (notes, questions, transcript) from the meeting worker to the vault's
/// transcripts folder. Returns `{ path, status }`. Each meeting has one note, so saving again updates it.
async fn v1_meeting_vault(State(core): State<Arc<Core>>, Path(id): Path<String>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if id.is_empty() || id.len() >= 10 || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err((StatusCode::NOT_FOUND, "no such meeting".into()));
    }
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let base = format!("{}/api/sessions/{id}", meeting_url());
    let get = |path: &str| {
        let (client, url) = (client.clone(), format!("{base}{path}"));
        async move {
            let r = client.get(url).send().await
                .map_err(|e| (StatusCode::BAD_GATEWAY, format!("the meeting assistant didn't answer: {e}")))?;
            if !r.status().is_success() {
                let code = r.status().as_u16();
                return Err((if code == 404 { StatusCode::NOT_FOUND } else { StatusCode::BAD_GATEWAY }, format!("the meeting assistant answered {code}")));
            }
            r.text().await.map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))
        }
    };
    let session: serde_json::Value = serde_json::from_str(&get("").await?).map_err(|e| (StatusCode::BAD_GATEWAY, format!("unreadable meeting: {e}")))?;
    let export = get("/export").await?;
    let folder = crate::profile::get().vault.transcripts.clone().unwrap_or_else(|| "Transcripts".to_string());
    let path = crate::meeting_vault::note_path(&folder, &session, &export);
    let note = crate::meeting_vault::meeting_note(&session, &export);
    core.obsidian.put_content(&path, &note).await.map_err(|e| (StatusCode::BAD_GATEWAY, format!("couldn't write the note: {e}")))?;
    let status = if session["ended"].is_null() { "in progress" } else { "final" };
    Ok(Json(serde_json::json!({ "path": path, "status": status })))
}

