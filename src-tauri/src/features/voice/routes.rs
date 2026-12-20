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
        .route("/api/v1/speech/status", get(v1_speech_status))
        .route("/api/v1/recordings", get(v1_recordings_list).post(v1_recordings_add).layer(axum::extract::DefaultBodyLimit::max(600 * 1024 * 1024)))
        .route("/api/v1/recordings/{id}", post(v1_recordings_act))
        .route("/api/v1/stt", post(v1_stt).layer(axum::extract::DefaultBodyLimit::max(25 * 1024 * 1024)))
        .route("/api/v1/tts", post(v1_tts))
        .route("/api/v1/voice/stt", post(v1_voice_stt))
        .route("/api/v1/voice/tts", post(v1_voice_tts))
        .route("/api/v1/voice/warm", post(v1_voice_warm))
}

#[derive(Deserialize)]
struct TtsRequest {
    text: String,
    #[serde(default)]
    voice: Option<String>,
}

#[derive(Deserialize)]
struct RecordingAction {
    /// transcribe | rename | accept_suggestion | reject_suggestion | dismiss
    action: String,
    #[serde(default)]
    title: String,
}

async fn v1_recordings_act(State(core): State<Arc<Core>>, axum::extract::Path(id): axum::extract::Path<String>, Json(req): Json<RecordingAction>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let nf = || (StatusCode::NOT_FOUND, "no such recording".to_string());
    match req.action.as_str() {
        "transcribe" => crate::recordings::start(core, &id).map_err(|e| (StatusCode::BAD_REQUEST, e))?,
        "rename" => {
            crate::recordings::rename(&id, &req.title).ok_or_else(nf)?;
        }
        "accept_suggestion" => {
            let s = crate::recordings::get(&id).and_then(|r| r.suggested_title).ok_or_else(nf)?;
            crate::recordings::rename(&id, &s).ok_or_else(nf)?;
        }
        "suggest" => {
            crate::recordings::resuggest(&core, &id).await.ok_or_else(nf)?;
        }
        "reject_suggestion" => {
            crate::recordings::reject_suggestion(&id).ok_or_else(nf)?;
        }
        "dismiss" => {
            if !crate::recordings::remove(&id) {
                return Err(nf());
            }
        }
        _ => return Err((StatusCode::BAD_REQUEST, "unknown action".into())),
    }
    Ok(Json(serde_json::json!({ "recording": crate::recordings::get(&id) })))
}
/// `POST /api/v1/recordings` — multipart: `file` (audio), optional `title`, `recorded_at`
/// (`YYYY-MM-DD HH:MM`, local), `duration` (seconds), `source`, and `transcribe` ("1" starts now; otherwise held).
async fn v1_recordings_add(State(core): State<Arc<Core>>, mut multipart: Multipart) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (mut bytes, mut ext, mut title, mut at, mut dur, mut source, mut now) = (None, String::from("bin"), None, None, None, String::from("upload"), false);
    while let Some(field) = multipart.next_field().await.map_err(|e| (StatusCode::BAD_REQUEST, format!("malformed upload: {e}")))? {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            if let Some(f) = field.file_name() {
                ext = f.rsplit('.').next().unwrap_or("bin").to_lowercase();
            }
            bytes = Some(field.bytes().await.map_err(|e| (StatusCode::BAD_REQUEST, format!("couldn't read the audio: {e}")))?.to_vec());
        } else {
            let v = field.text().await.unwrap_or_default();
            match name.as_str() {
                "title" => title = Some(v),
                "recorded_at" => at = Some(v),
                "duration" => dur = v.trim().parse::<f64>().ok(),
                "source" => source = v.chars().take(40).collect(),
                "transcribe" => now = matches!(v.trim(), "1" | "true" | "yes"),
                _ => {}
            }
        }
    }
    let bytes = bytes.filter(|b| !b.is_empty()).ok_or((StatusCode::BAD_REQUEST, "no audio in the upload".to_string()))?;
    let rec = crate::recordings::add(core.clone(), bytes, &ext, title, at, dur, &source, now).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(serde_json::json!({ "recording": rec })))
}

async fn v1_recordings_list() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "recordings": crate::recordings::list(), "worker": crate::speech::configured() }))
}

async fn v1_speech_status(State(core): State<Arc<Core>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "configured": crate::speech::configured(), "voice": core.speech_config().tts_voice }))
}

/// `POST /api/v1/stt` — the raw recording (webm/ogg/mp4/wav) in the body; answers `{ "text": … }`
/// from the speech-to-text model on the model server. Dictation: the text goes into the input box, not straight
/// into the conversation.
async fn v1_stt(State(core): State<Arc<Core>>, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if body.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "empty recording".into()));
    }
    let ct = headers.get(axum::http::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("audio/webm").to_string();
    match crate::speech::transcribe(core.speech_config(), body.to_vec(), &ct).await {
        Ok(text) => Ok(Json(serde_json::json!({ "text": text }))),
        Err(e) if e.contains("isn't set up") => Err((StatusCode::SERVICE_UNAVAILABLE, e)),
        Err(e) => Err((StatusCode::BAD_GATEWAY, e)),
    }
}

/// `POST /api/v1/tts` — `{ text, voice? }` → audio bytes (Kokoro on the model server) to play on the client.
async fn v1_tts(State(core): State<Arc<Core>>, Json(req): Json<TtsRequest>) -> Result<axum::response::Response, (StatusCode, String)> {
    match crate::speech::synthesize(core.speech_config(), &req.text, req.voice.as_deref()).await {
        Ok((bytes, ct)) => Ok(([(axum::http::header::CONTENT_TYPE, ct)], bytes).into_response()),
        Err(e) if e.contains("isn't set up") => Err((StatusCode::SERVICE_UNAVAILABLE, e)),
        Err(e) => Err((StatusCode::BAD_GATEWAY, e)),
    }
}

/// `POST /api/v1/voice/stt` — live voice mode: one short utterance in the body → `{ "text" }`,
/// from the worker's resident fast model (sub-second), not the dictation job queue.
async fn v1_voice_stt(State(core): State<Arc<Core>>, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if body.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "empty recording".into()));
    }
    let ct = headers.get(axum::http::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("audio/wav").to_string();
    match crate::speech::rt_transcribe(core.speech_config(), body.to_vec(), &ct).await {
        Ok(text) => Ok(Json(serde_json::json!({ "text": text }))),
        Err(e) if e.contains("isn't set up") => Err((StatusCode::SERVICE_UNAVAILABLE, e)),
        Err(e) => Err((StatusCode::BAD_GATEWAY, e)),
    }
}

/// `POST /api/v1/voice/tts` — live voice mode: `{ text, voice? }` (one sentence) → WAV.
async fn v1_voice_tts(State(core): State<Arc<Core>>, Json(req): Json<TtsRequest>) -> Result<axum::response::Response, (StatusCode, String)> {
    match crate::speech::rt_speak(core.speech_config(), &req.text, req.voice.as_deref()).await {
        Ok(bytes) => Ok(([(axum::http::header::CONTENT_TYPE, "audio/wav".to_string())], bytes).into_response()),
        Err(e) if e.contains("isn't set up") => Err((StatusCode::SERVICE_UNAVAILABLE, e)),
        Err(e) => Err((StatusCode::BAD_GATEWAY, e)),
    }
}

/// `POST /api/v1/voice/warm` — voice mode opened: load the local model's prompt cache now.
async fn v1_voice_warm(State(core): State<Arc<Core>>) -> StatusCode {
    core.warm_local_model();
    StatusCode::ACCEPTED
}

