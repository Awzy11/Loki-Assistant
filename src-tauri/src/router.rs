//! Backend routing helpers: availability failover and cross-backend context handoff.
//!
//! Loki's own transcript (`SessionState::history`) is the source of truth for a conversation.
//! Claude Code keeps a *second*, private copy inside its CLI session (`--resume`), which is
//! kept for the normal case because it preserves Claude's prompt cache. That copy goes stale
//! whenever a turn is answered by anyone else (a local/Gemini model after a usage limit, a
//! privacy-flagged turn, a restart that lost the session UUID). This module provides:
//!
//! - `is_limit_error` — recognises "this backend is out of quota / overloaded" failures that
//!   should fail over to the next backend rather than surface as an error.
//! - `build_catchup` — renders the turns Claude's session hasn't seen as a handoff block to
//!   prepend to the next message sent to it, so no manual context transfer is needed.
//! - `first_success` — tries an ordered provider chain until one succeeds.
//! - `Cooldown` — remembers that Claude hit its limit so we don't pay a doomed CLI spawn on
//!   every turn while it is out.

use crate::providers::{LlmProvider, Message};
use std::future::Future;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// True for failures meaning "this backend is out of capacity right now" — usage/rate limits,
/// quota exhaustion, overload, upstream 5xx, or being unreachable. Deliberately a text match:
/// the Claude CLI reports its subscription limit as prose ("5-hour limit reached ∙ resets
/// 3pm"), and the HTTP providers surface status codes inside their error strings. Timeouts are
/// NOT included: a timed-out Claude turn may have been mid-way through vault writes, and
/// re-running it elsewhere could duplicate them.
pub fn is_limit_error(msg: &str) -> bool {
    let m = msg.to_lowercase();
    const NEEDLES: &[&str] = &[
        "usage limit",
        "limit reached",
        "rate limit",
        "rate_limit",
        "too many requests",
        "429",
        "quota",
        "resource_exhausted",
        "overloaded",
        "529",
        "503",
        "502",
        "service unavailable",
        "credit balance",
        "connection refused",
        "error sending request",
        "couldn't run",
    ];
    NEEDLES.iter().any(|n| m.contains(n))
}

/// Claude CLI can exit 0 and print a limit notice as its "reply". Real answers are not this
/// short and do not mention a limit, so require both to avoid misfiring on a conversation
/// *about* rate limits.
pub fn reply_is_limit_notice(reply: &str) -> bool {
    reply.len() < 400 && is_limit_error(reply) && reply.to_lowercase().contains("limit")
}

const MAX_TURN_CHARS: usize = 2_000;
const MAX_CATCHUP_CHARS: usize = 20_000;

/// Length of `history` counting everything except system messages. This is the unit
/// `SessionState::claude_synced` and `build_catchup` use: `agent::run_turn` inserts a system
/// prompt at index 0 (and budget notes mid-history), so raw indices shift between turns while
/// the non-system sequence only ever grows.
pub fn convo_len(history: &[Message]) -> usize {
    history.iter().filter(|m| m.role != "system").count()
}

/// Renders the non-system messages in `[from, to)` (see `convo_len`; user/assistant turns with
/// text only — tool traffic is dropped too) as a handoff block. Keeps the *most recent* turns when over budget,
/// since those matter most, and says how many were omitted. `None` when there is nothing to
/// hand off.
pub fn build_catchup(history: &[Message], from: usize, to: usize) -> Option<String> {
    let convo: Vec<&Message> = history.iter().filter(|m| m.role != "system").collect();
    let to = to.min(convo.len());
    if from >= to {
        return None;
    }
    let lines: Vec<String> = convo[from..to]
        .iter()
        .filter(|m| (m.role == "user" || m.role == "assistant") && !m.content.trim().is_empty())
        .map(|m| {
            let who = if m.role == "user" { "the owner" } else { "Assistant" };
            let mut text = m.content.trim().to_string();
            if text.chars().count() > MAX_TURN_CHARS {
                text = text.chars().take(MAX_TURN_CHARS).collect::<String>() + " …[truncated]";
            }
            format!("{who}: {text}")
        })
        .collect();
    if lines.is_empty() {
        return None;
    }

    let mut kept: Vec<&String> = Vec::new();
    let mut used = 0usize;
    for line in lines.iter().rev() {
        if used + line.len() > MAX_CATCHUP_CHARS && !kept.is_empty() {
            break;
        }
        used += line.len();
        kept.push(line);
    }
    kept.reverse();
    let omitted = lines.len() - kept.len();

    let mut out = String::from(
        "[Loki context handoff — these turns of this same conversation happened while this Claude \
         session was not in use (another assistant answered, or the session was restarted). Treat \
         them as prior conversation. Do not summarize or comment on this block; just answer the \
         message after it.]\n",
    );
    if omitted > 0 {
        out.push_str(&format!("({omitted} earlier turn(s) omitted for length)\n"));
    }
    for line in kept {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("[End of handoff]\n\n");
    Some(out)
}

/// What `first_success` learned: the value, which provider produced it, and a human-readable
/// note per provider that was skipped before it (for the UI's "answered by X because Y").
pub struct Failover<T> {
    pub value: T,
    pub provider: String,
    pub skipped: Vec<String>,
}

/// Tries `chain` in order, returning the first `Ok`. Any provider error moves on to the next
/// provider (providers are stateless per call, so retrying elsewhere is safe); if every
/// provider fails, the error lists each one.
pub async fn first_success<T, F, Fut>(chain: &[Arc<dyn LlmProvider>], mut f: F) -> anyhow::Result<Failover<T>>
where
    F: FnMut(Arc<dyn LlmProvider>) -> Fut,
    Fut: Future<Output = anyhow::Result<T>>,
{
    let mut skipped = Vec::new();
    for provider in chain {
        match f(provider.clone()).await {
            Ok(value) => return Ok(Failover { value, provider: provider.name().to_string(), skipped }),
            Err(e) => {
                eprintln!("[loki-debug] provider '{}' failed, trying next: {e}", provider.name());
                let first_line = e.to_string().lines().next().unwrap_or("").chars().take(160).collect::<String>();
                skipped.push(format!("{}: {first_line}", provider.name()));
            }
        }
    }
    anyhow::bail!("every configured model failed — {}", skipped.join(" | "))
}

/// Process-wide "Claude is out until" marker. The limit is per-account, not per-session, so
/// one instance lives on `Core`. Cheap to check; expires on its own so Claude is retried
/// automatically.
#[derive(Default)]
pub struct Cooldown {
    until: Mutex<Option<Instant>>,
}

impl Cooldown {
    pub fn trip(&self, for_how_long: Duration) {
        *self.until.lock().unwrap() = Some(Instant::now() + for_how_long);
    }

    /// Time left, or `None` if not cooling down (also clears an expired marker).
    pub fn remaining(&self) -> Option<Duration> {
        let mut guard = self.until.lock().unwrap();
        match *guard {
            Some(t) if t > Instant::now() => Some(t - Instant::now()),
            Some(_) => {
                *guard = None;
                None
            }
            None => None,
        }
    }

    pub fn clear(&self) {
        *self.until.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ToolDef;
    use async_trait::async_trait;

    #[test]
    fn limit_detection() {
        assert!(is_limit_error("Claude AI usage limit reached|1760000000"));
        assert!(is_limit_error("5-hour limit reached ∙ resets 3pm"));
        assert!(is_limit_error("gemini returned 429 Too Many Requests"));
        assert!(is_limit_error("RESOURCE_EXHAUSTED: quota exceeded"));
        assert!(is_limit_error("anthropic: overloaded_error"));
        assert!(!is_limit_error("claude CLI timed out after 120s"));
        assert!(!is_limit_error("invalid api key"));
    }

    #[test]
    fn limit_notice_only_when_short() {
        assert!(reply_is_limit_notice("5-hour limit reached ∙ resets 3pm"));
        let long = format!("Here is how rate limit headers work. {}", "x".repeat(500));
        assert!(!reply_is_limit_notice(&long));
        assert!(!reply_is_limit_notice("Sure, done."));
    }

    #[test]
    fn catchup_skips_tool_traffic_and_new_message() {
        let h = vec![
            Message::system("sys"),
            Message::user("q1"),
            Message::assistant("a1"),
            Message::tool_result("simple_search", "junk"),
            Message::user("q2"),
        ];
        // Non-system sequence: q1 a1 tool q2 (len 4). Claude saw q1 (cursor 1); the new
        // message q2 is excluded via `to`.
        assert_eq!(convo_len(&h), 4);
        let c = build_catchup(&h, 1, 3).unwrap();
        assert!(c.contains("Assistant: a1"));
        assert!(!c.contains("junk"));
        assert!(!c.contains("q1"));
        assert!(!c.contains("q2"));
        assert!(build_catchup(&h, 3, 3).is_none());
    }

    #[test]
    fn catchup_keeps_recent_turns_when_over_budget() {
        let mut h = vec![Message::system("sys")];
        for i in 0..40 {
            h.push(Message::user(format!("turn-{i} {}", "y".repeat(1500))));
        }
        let c = build_catchup(&h, 0, h.len()).unwrap();
        assert!(c.contains("turn-39"));
        assert!(!c.contains("turn-0 "));
        assert!(c.contains("earlier turn(s) omitted"));
        assert!(c.len() < MAX_CATCHUP_CHARS + 2_000);
    }

    struct Mock {
        name: &'static str,
        fail: bool,
    }

    #[async_trait]
    impl LlmProvider for Mock {
        async fn chat(&self, _m: &[Message], _t: &[ToolDef]) -> anyhow::Result<Message> {
            if self.fail {
                anyhow::bail!("{} 429 rate limit\nsecond line", self.name)
            }
            Ok(Message::assistant(format!("from {}", self.name)))
        }
        fn is_cloud(&self) -> bool {
            false
        }
        fn name(&self) -> &str {
            self.name
        }
    }

    fn chain(spec: &[(&'static str, bool)]) -> Vec<Arc<dyn LlmProvider>> {
        spec.iter().map(|(n, f)| Arc::new(Mock { name: n, fail: *f }) as Arc<dyn LlmProvider>).collect()
    }

    #[tokio::test]
    async fn failover_skips_failed_providers_in_order() {
        let c = chain(&[("a", true), ("b", false), ("c", false)]);
        let r = first_success(&c, |p| async move { p.chat(&[], &[]).await.map(|m| m.content) }).await.unwrap();
        assert_eq!(r.value, "from b");
        assert_eq!(r.provider, "b");
        assert_eq!(r.skipped.len(), 1);
        assert!(r.skipped[0].starts_with("a: a 429"));
        assert!(!r.skipped[0].contains("second line"));
    }

    #[tokio::test]
    async fn failover_errors_when_all_fail() {
        let c = chain(&[("a", true), ("b", true)]);
        let e = first_success(&c, |p| async move { p.chat(&[], &[]).await.map(|m| m.content) }).await.err().unwrap();
        let s = e.to_string();
        assert!(s.contains("a:") && s.contains("b:"));
    }

    #[test]
    fn cooldown_expires() {
        let c = Cooldown::default();
        assert!(c.remaining().is_none());
        c.trip(Duration::from_millis(30));
        assert!(c.remaining().is_some());
        std::thread::sleep(Duration::from_millis(50));
        assert!(c.remaining().is_none());
    }
}
