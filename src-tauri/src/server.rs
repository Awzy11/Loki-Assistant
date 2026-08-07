use crate::core::{Core, SendMessageError};
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Json},
    routing::{get, post},
    Router,
};
use serde::Deserialize;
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

/// Builds the HTTP API router. `static_dir`, if given, is the built frontend
/// (`npm run build`'s `dist/` output) — same one Tauri bundles into the desktop
/// app — served at `/`, with unmatched routes falling back to `index.html` so
/// this is a genuine standalone deployment, not just an API.
pub fn router(core: Arc<Core>, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/message", post(send_message))
        .route("/api/history", get(get_history))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any))
        .with_state(core);

    match static_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            let serve_dir = ServeDir::new(&dir).not_found_service(ServeFile::new(index));
            api.fallback_service(serve_dir)
        }
        None => api,
    }
}
