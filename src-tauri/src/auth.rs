//! Bearer-token auth for the routes that need it (Phase 2.5) — `/api/v1/*` and
//! `/api/config/*`. A single shared token, not per-caller: fine for "the owner's own
//! integrations reaching Loki over the LAN/Tailscale," not meant to scale into a
//! multi-tenant auth story. Legacy `/api/message`/`/api/history` stay unauthenticated —
//! the existing desktop/web chat UI has no token plumbing and this phase doesn't add any
//! to it, deliberately keeping that surface's risk where it already was rather than
//! expanding scope into a frontend auth flow.
use axum::{
    extract::Request,
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::Response,
};
use std::fs;
use std::path::PathBuf;

fn token_path() -> anyhow::Result<PathBuf> {
    Ok(crate::config::config_dir()?.join("api_token"))
}

/// Separate from `token_path()` deliberately — the webhook (voice-note capture from the
/// Pebble Index 01, via a phone app) is a token handed to a *device*, not just pasted into
/// Settings once by the owner himself. A lost/compromised phone should only cost revoking this
/// one file, not the token every other integration (Omarchy, Settings, curl testing) relies
/// on. See `require_webhook_token`.
fn webhook_token_path() -> anyhow::Result<PathBuf> {
    Ok(crate::config::config_dir()?.join("webhook_token"))
}

fn load_or_create_token_at(path: PathBuf) -> anyhow::Result<String> {
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }
    let mut bytes = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
    let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    fs::write(&path, &token)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(token)
}

/// Reads the token, generating and persisting a fresh one on first run.
pub fn load_or_create_token() -> anyhow::Result<String> {
    load_or_create_token_at(token_path()?)
}

/// Same mechanics as `load_or_create_token`, separate file — see `webhook_token_path`.
pub fn load_or_create_webhook_token() -> anyhow::Result<String> {
    load_or_create_token_at(webhook_token_path()?)
}

fn check_bearer(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|got| got == expected)
        .unwrap_or(false)
}

/// axum middleware — reject with 401 unless `Authorization: Bearer <token>` matches the
/// token from `load_or_create_token()`. Reads the token file on every request rather than
/// caching it in memory, so rotating the file (delete + restart, or a future admin action)
/// takes effect without needing a process restart to notice — a deliberate simplicity
/// tradeoff for a single-shared-token model, not something to keep if this grows into
/// per-caller tokens later.
pub async fn require_bearer_token(headers: HeaderMap, request: Request, next: Next) -> Result<Response, StatusCode> {
    let expected = load_or_create_token().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if check_bearer(&headers, &expected) {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

/// Same as `require_bearer_token`, checked against the separate webhook token instead — see
/// `webhook_token_path`'s doc comment for why this is a distinct file/middleware rather than
/// reusing the main one.
pub async fn require_webhook_token(headers: HeaderMap, request: Request, next: Next) -> Result<Response, StatusCode> {
    let expected = load_or_create_webhook_token().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if check_bearer(&headers, &expected) {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}
