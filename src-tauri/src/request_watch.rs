//! Request watcher (2026-12-10): counts requests and slow replies per endpoint and, every five minutes, warns in
//! the log and with a phone push when an endpoint is being hammered (a client polling in a loop: 82,000 calls to
//! /api/v1/recordings in one hour went unnoticed) or keeps answering slowly. Model calls (AI patterns, chat,
//! transcription) are slow by nature and only count toward the hammering check.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// More than this many calls to one endpoint in a window is a loop, not a person.
const HAMMER: u32 = 300;
/// A reply slower than this counts as slow…
const SLOW_MS: u128 = 3000;
/// …and this many slow replies to one endpoint in a window is worth a look.
const SLOW_COUNT: u32 = 3;
const WINDOW: Duration = Duration::from_secs(300);
const QUIET: Duration = Duration::from_secs(3600);

#[derive(Default)]
struct Stat {
    calls: u32,
    slow: u32,
    worst_ms: u128,
}

static STATS: Mutex<Option<HashMap<String, Stat>>> = Mutex::new(None);

/// Paths whose slowness is expected: model work (including meeting transcription) and long-lived streams.
fn slow_is_normal(path: &str) -> bool {
    ["/api/v1/ai/", "/api/v1/chat", "/api/v1/stt", "/api/v1/troubleshoot", "/api/v1/brief/generate", "/api/v1/forms/csc/pdf", "/api/v1/meeting/", "/api/v1/meeting-vault/"].iter().any(|p| path.starts_with(p))
        || path.contains("stream")
        || path.contains("/events")
}

/// Ids in paths (`/api/v1/recordings/abc123`) would make every call its own endpoint; group them.
fn endpoint(path: &str) -> String {
    path.split('/')
        .map(|seg| if seg.len() >= 8 && seg.chars().any(|c| c.is_ascii_digit()) { ":id" } else { seg })
        .collect::<Vec<_>>()
        .join("/")
}

pub fn record(path: &str, elapsed_ms: u128) {
    if !path.starts_with("/api/") {
        return;
    }
    let mut g = STATS.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(HashMap::new).entry(endpoint(path)).or_default();
    s.calls += 1;
    if elapsed_ms >= SLOW_MS && !slow_is_normal(path) {
        s.slow += 1;
        s.worst_ms = s.worst_ms.max(elapsed_ms);
    }
}

pub async fn middleware(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    let path = req.uri().path().to_string();
    let start = Instant::now();
    let res = next.run(req).await;
    record(&path, start.elapsed().as_millis());
    res
}

/// One window's findings, as alert lines.
fn findings(stats: &HashMap<String, Stat>) -> Vec<String> {
    let mut out = Vec::new();
    for (path, s) in stats {
        if s.calls > HAMMER {
            out.push(format!("{path} was called {} times in 5 min — a client is probably polling in a loop", s.calls));
        }
        if s.slow >= SLOW_COUNT {
            out.push(format!("{path} was slow {} times in 5 min (worst {:.1} s)", s.slow, s.worst_ms as f64 / 1000.0));
        }
    }
    out.sort();
    out
}

pub fn spawn() {
    tokio::spawn(async move {
        let mut last_alert: HashMap<String, Instant> = HashMap::new();
        loop {
            tokio::time::sleep(WINDOW).await;
            let stats = STATS.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
            for line in findings(&stats) {
                tracing::warn!("request watch: {line}");
                let key = line.split(' ').next().unwrap_or("").to_string();
                if last_alert.get(&key).is_some_and(|t| t.elapsed() < QUIET) {
                    continue;
                }
                last_alert.insert(key.clone(), Instant::now());
                crate::push::send_in_background(serde_json::json!({ "title": "Loki is struggling", "body": line, "url": "/", "tag": format!("reqwatch-{key}") }));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_ids_and_flags_loops_and_slowness() {
        assert_eq!(endpoint("/api/v1/recordings/1765432100-ab12"), "/api/v1/recordings/:id");
        assert_eq!(endpoint("/api/v1/needs-you"), "/api/v1/needs-you");
        let mut m = HashMap::new();
        m.insert("/api/v1/recordings".to_string(), Stat { calls: 5000, slow: 0, worst_ms: 0 });
        m.insert("/api/v1/needs-you".to_string(), Stat { calls: 20, slow: 3, worst_ms: 4214 });
        m.insert("/api/v1/brief".to_string(), Stat { calls: 10, slow: 1, worst_ms: 3500 });
        let f = findings(&m);
        assert_eq!(f.len(), 2, "{f:?}");
        assert!(f[0].contains("needs-you") && f[0].contains("4.2 s"));
        assert!(f[1].contains("recordings") && f[1].contains("5000"));
        assert!(slow_is_normal("/api/v1/ai/fabric") && !slow_is_normal("/api/v1/needs-you"));
        // meeting uploads wait for transcription on the GPU box (~4 s each), and saving fetches the whole export
        assert!(slow_is_normal("/api/v1/meeting/sessions/5/chunk") && slow_is_normal("/api/v1/meeting-vault/5"));
        assert!(!slow_is_normal("/api/v1/meetings-list"), "only the meeting endpoints, not anything that starts alike");
    }
}
