//! Content-level backstop for the tool-tier permission model (`permissions.rs`). Tool tier
//! alone can't catch sensitive content riding through an otherwise-unrestricted tool call —
//! `append_content` is `Tier::FreeWrite`, but its `content` argument could still carry a
//! dictated SSN or account number the owner asked Loki to save. This module scans tool-call
//! argument text for a fixed set of patterns and returns the matched category so
//! `agent::run_turn` can treat the call as if a `LocalOnly` tool had fired for the rest of
//! the turn (same `local_only_touched` mechanism, no separate enforcement path to drift).
//!
//! Deliberately pattern-matching, not an LLM-based classifier — the 2026-09-01 design
//! decision ("tool tier + a lightweight content classifier") chose this specifically to avoid
//! adding a model call's latency/cost to every tool invocation. Patterns favor false positives
//! over false negatives: this is a safety net, and blocking cloud continuation unnecessarily
//! costs a "switch to local" message, while missing a real leak doesn't. Tune the patterns as
//! real false positives show up in use, rather than trying to get them perfect up front.

use crate::providers::{LlmProvider, Message};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Financial,
    Biometric,
    Credential,
    GovernmentId,
}

impl Category {
    pub fn label(&self) -> &'static str {
        match self {
            Category::Financial => "financial account/card number",
            Category::Biometric => "biometric/health reading",
            Category::Credential => "API key or credential",
            Category::GovernmentId => "government ID number (SSN-shaped)",
        }
    }
}

macro_rules! lazy_regex {
    ($name:ident, $pat:expr) => {
        fn $name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new($pat).expect("valid regex"))
        }
    };
}

lazy_regex!(ssn_re, r"\b\d{3}-\d{2}-\d{4}\b");
// 13-16 digit runs, optionally space/dash-grouped — deliberately broad (catches most card
// number shapes without a Luhn check). Loose enough to also catch other long digit runs
// (tracking numbers, some ID formats) — accepted per the false-positive-over-false-negative
// tradeoff above.
lazy_regex!(card_re, r"\b(?:\d[ -]?){13,16}\b");
lazy_regex!(routing_re, r"(?i)\b(routing|account)\s*(number|#|no\.?)\s*[:#]?\s*\d{4,}");
lazy_regex!(
    credential_re,
    r"(?i)(api[_-]?key|secret[_-]?key|password\s*[:=]|-----BEGIN|sk-ant-[a-zA-Z0-9-]{10,}|sk-[a-zA-Z0-9]{10,})"
);
lazy_regex!(
    biometric_re,
    r"(?i)\b(blood pressure|heart rate|bpm|glucose level|diagnos(is|ed)|prescri(bed|ption)|dosage|mg (twice|once|daily))\b"
);

/// Scans `text` for any recognized sensitive pattern, returning the first category matched.
/// Checked in a fixed priority order — credentials and government IDs first, since those
/// patterns are the highest-confidence and least prone to false positives; financial and
/// biometric (broader, more false-positive-prone) checked after.
pub fn classify(text: &str) -> Option<Category> {
    if credential_re().is_match(text) {
        return Some(Category::Credential);
    }
    if ssn_re().is_match(text) {
        return Some(Category::GovernmentId);
    }
    if routing_re().is_match(text) || card_re().is_match(text) {
        return Some(Category::Financial);
    }
    if biometric_re().is_match(text) {
        return Some(Category::Biometric);
    }
    None
}

const PRE_TURN_SYSTEM_PROMPT: &str = r#"You are a strict privacy gate for a personal assistant. You will be shown one message a
user is about to send to a cloud-based AI. Reply with exactly one word — LOCAL or CLOUD — and
nothing else.

Reply LOCAL if the message contains, discusses, or asks the assistant to record or handle any
of: financial account or card numbers, government ID numbers (SSN or similar), API keys,
passwords, or other credentials, or detailed biometric/health data (diagnoses, medications,
dosages, vital signs). Reply CLOUD for everything else, including ordinary questions about
tasks, schedules, notes, or general topics that don't involve that kind of sensitive data.

Reply with only the single word LOCAL or CLOUD."#;

/// Pre-turn gate for the "Claude Code by default" routing (2026-09-01 design decision):
/// before a turn is sent to a cloud model, check whether it should stay local instead.
/// Layered, cheapest-first:
/// 1. The existing regex `classify()` — near-zero cost, catches obvious matches instantly.
/// 2. If that's clean, one `chat_low_effort` call to the *local* model (deliberately the
///    caller-supplied `local_llm`, not whatever the primary/cloud model is — this check only
///    means something if it's actually running on-machine) asking a strict LOCAL/CLOUD
///    question. Catches what a fixed pattern can't: sensitive content described in prose with
///    no matching shape (e.g. a spelled-out SSN, a health situation described without any of
///    the fixed keywords).
///
/// Fails closed on any ambiguity — a local-model error, a timeout, or a reply that isn't
/// clearly "CLOUD" all return `true` (stay local). Missing a genuine "this is fine" case costs
/// one turn answered locally instead of by Claude; missing a genuine "this is sensitive" case
/// leaks it off the machine. Those aren't symmetric costs, so the default has to favor local.
pub async fn should_stay_local(local_llm: &dyn LlmProvider, text: &str) -> bool {
    if classify(text).is_some() {
        return true;
    }
    if text.trim().is_empty() {
        return false;
    }

    let messages = [Message::system(PRE_TURN_SYSTEM_PROMPT), Message::user(text)];
    match local_llm.chat_low_effort(&messages).await {
        Ok(reply) => !reply.content.trim().eq_ignore_ascii_case("CLOUD"),
        Err(e) => {
            eprintln!("[loki-debug] pre-turn local classifier call failed, staying local: {e}");
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_ssn() {
        assert_eq!(classify("his SSN is 123-45-6789"), Some(Category::GovernmentId));
    }

    #[test]
    fn flags_credit_card() {
        assert_eq!(classify("card 4111 1111 1111 1111 expires soon"), Some(Category::Financial));
    }

    #[test]
    fn flags_routing_number() {
        assert_eq!(classify("routing number: 021000021"), Some(Category::Financial));
    }

    #[test]
    fn flags_api_key() {
        assert_eq!(classify("here is my api_key: abc123xyzsecretvalue"), Some(Category::Credential));
    }

    #[test]
    fn flags_biometric() {
        assert_eq!(classify("blood pressure was 140/90 today"), Some(Category::Biometric));
    }

    #[test]
    fn ignores_ordinary_content() {
        assert_eq!(classify("today's three tasks are laundry, gym, and reading"), None);
    }

    #[test]
    fn credential_takes_priority_over_financial() {
        // A string that could plausibly match both — credential should win per the fixed
        // priority order (higher confidence, checked first).
        assert_eq!(classify("api_key=4111111111111111"), Some(Category::Credential));
    }

    use crate::providers::ToolDef;
    use async_trait::async_trait;

    /// A stub local model whose `chat_low_effort` always answers with a fixed word — enough
    /// to exercise `should_stay_local`'s branching without a real Ollama instance.
    struct StubLocalModel(&'static str);

    #[async_trait]
    impl LlmProvider for StubLocalModel {
        async fn chat(&self, _messages: &[Message], _tools: &[ToolDef]) -> anyhow::Result<Message> {
            Ok(Message::assistant(self.0))
        }
        async fn chat_low_effort(&self, _messages: &[Message]) -> anyhow::Result<Message> {
            Ok(Message::assistant(self.0))
        }
        fn is_cloud(&self) -> bool {
            false
        }
        fn name(&self) -> &str {
            "stub"
        }
    }

    struct FailingLocalModel;

    #[async_trait]
    impl LlmProvider for FailingLocalModel {
        async fn chat(&self, _messages: &[Message], _tools: &[ToolDef]) -> anyhow::Result<Message> {
            anyhow::bail!("unreachable in this test")
        }
        async fn chat_low_effort(&self, _messages: &[Message]) -> anyhow::Result<Message> {
            anyhow::bail!("simulated local model failure")
        }
        fn is_cloud(&self) -> bool {
            false
        }
        fn name(&self) -> &str {
            "failing-stub"
        }
    }

    #[tokio::test]
    async fn regex_match_skips_the_local_model_call_entirely() {
        // A model that would answer CLOUD, but the regex should short-circuit before it's
        // ever consulted — proven by the fact the answer is still `true` (stay local).
        let model = StubLocalModel("CLOUD");
        assert!(should_stay_local(&model, "his SSN is 123-45-6789").await);
    }

    #[tokio::test]
    async fn local_model_cloud_verdict_is_trusted_when_regex_is_clean() {
        let model = StubLocalModel("CLOUD");
        assert!(!should_stay_local(&model, "what's on my calendar tomorrow?").await);
    }

    #[tokio::test]
    async fn local_model_local_verdict_is_honored() {
        let model = StubLocalModel("LOCAL");
        assert!(should_stay_local(&model, "he was diagnosed with something serious last week").await);
    }

    #[tokio::test]
    async fn a_failed_local_model_call_fails_closed_to_local() {
        assert!(should_stay_local(&FailingLocalModel, "what's the weather like").await);
    }
}
