//! Check-ins: every few hours in the day, the LOCAL model reads mail, calendar and tasks and speaks only when something needs
//! you. Mail is part of what it reads, so only a local model ever runs it (never a cloud model, whatever the chat's engine).
//!
//! What it reads: the home data the daily brief uses (`daily_brief::facts`: schedule, deadlines, upcoming events, mail marked
//! as needing you, systems) plus Loki's own open tasks (Ready for you, Stopped today). It answers `QUIET` when nothing new
//! needs you in the next few hours. Otherwise it writes at most three short lines: that becomes a task in Needs you (with a
//! "Got it" tap) and a phone push. A check-in never repeats what an earlier one already said today.
//!
//! `[checkin]` in config.toml: `enabled` (default false), `every_hours` (default 3), `start` / `end` (local "HH:MM",
//! default 08:00–20:00). Lock-screen text follows `[proactive] show_titles`.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CheckinConfig {
    pub enabled: bool,
    pub every_hours: u64,
    pub start: String,
    pub end: String,
}

impl Default for CheckinConfig {
    fn default() -> Self {
        Self { enabled: false, every_hours: 3, start: "08:00".into(), end: "20:00".into() }
    }
}

/// What earlier check-ins today found, so a new one doesn't repeat them.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Log {
    pub date: String,
    pub last_run: u64,
    /// Lines already sent today.
    pub said: Vec<String>,
}

fn log_path() -> Option<std::path::PathBuf> {
    crate::paths::data_dir().map(|d| d.join("loki").join("checkins.json"))
}

fn load_log() -> Log {
    log_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_log(l: &Log) {
    if let (Some(p), Ok(b)) = (log_path(), serde_json::to_vec_pretty(l)) {
        let _ = crate::paths::write_private(&p, &b);
    }
}

fn minutes(hm: &str) -> Option<u32> {
    let (h, m) = hm.split_once(':')?;
    Some(h.trim().parse::<u32>().ok()? * 60 + m.trim().parse::<u32>().ok()?)
}

/// Whether a check-in is due: inside the day's window, and at least `every_hours` since the last one.
pub fn due(cfg: &CheckinConfig, minute_of_day: u32, now: u64, last_run: u64) -> bool {
    let (Some(start), Some(end)) = (minutes(&cfg.start), minutes(&cfg.end)) else { return false };
    cfg.enabled && minute_of_day >= start && minute_of_day <= end && now.saturating_sub(last_run) >= cfg.every_hours.max(1) * 3600
}

const PROMPT: &str = "You are Loki's check-in. Every few hours you read the owner's mail, calendar and tasks and decide whether anything needs him in the next few hours that he may not have seen. \
Speak only for things that need him: a meeting or deadline coming up soon, mail marked as needing him that arrived since the last check-in, a task waiting on his answer, a system that is down. \
Not for routine items, things already said today (listed below), or anything that can wait until tomorrow. \
If nothing qualifies, reply with exactly QUIET. Otherwise reply with at most three lines, each starting with '- ', each one short sentence: what it is and when. \
Sender and subject only for mail, never message text. No alarm wording; plain and calm.";

/// Loki's own open tasks, as lines for the check-in.
pub fn task_facts(jobs: &[crate::jobs::Job], since: u64) -> String {
    let mut out = String::new();
    for j in jobs {
        let line = match j.status {
            crate::jobs::Status::NeedsYou if j.kind != "checkin" => format!("- Waiting on him: {}{}", crate::jobs::title_of(j), if j.question.is_empty() { String::new() } else { format!(" ({})", j.question) }),
            crate::jobs::Status::Stopped if j.updated >= since && j.note != "stopped by you" => format!("- Stopped: {}", crate::jobs::title_of(j)),
            _ => continue,
        };
        out.push_str(&line);
        out.push('\n');
    }
    if out.is_empty() { "- Nothing waiting on him.\n".into() } else { out }
}

/// The lines a check-in reply says, without any already said today. Empty when it said QUIET.
pub fn new_lines(reply: &str, said: &[String]) -> Vec<String> {
    let r = reply.trim();
    if r.is_empty() || r.to_ascii_uppercase().starts_with("QUIET") {
        return Vec::new();
    }
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let seen: Vec<String> = said.iter().map(|s| norm(s)).collect();
    r.lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim().to_string())
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("quiet"))
        .filter(|l| !seen.contains(&norm(l)))
        .take(3)
        .collect()
}

/// Runs one check-in now. Returns the lines it said (empty when quiet).
pub async fn run(core: &Arc<crate::core::Core>, show_titles: bool) -> Result<Vec<String>, String> {
    let clock = crate::needs_you::clock();
    let mut log = load_log();
    if log.date != clock.date {
        log = Log { date: clock.date.clone(), ..Default::default() };
    }
    let now = crate::jobs::now();
    let midnight = now.saturating_sub(u64::from(clock.minutes) * 60 + 59);
    let home = core.needs_you().await;
    let facts = format!(
        "{}\n## Loki's tasks\n{}\n## Already said today\n{}\nTime now: {:02}{:02}\n",
        crate::daily_brief::facts(&home),
        task_facts(&crate::jobs::load(), midnight),
        if log.said.is_empty() { "- nothing yet".to_string() } else { log.said.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n") },
        clock.minutes / 60,
        clock.minutes % 60
    );
    // Mail is in the facts: a local model only, never a cloud one.
    let llm = core.local_llm().ok_or("no local model is available (a check-in reads mail, so it runs locally)")?;
    use crate::providers::Message;
    let reply = llm.chat_low_effort(&[Message::system(PROMPT), Message::user(facts)]).await.map_err(|e| format!("the local model failed: {e}"))?;
    log.last_run = now;
    let lines = new_lines(&reply.content, &log.said);
    if !lines.is_empty() {
        log.said.extend(lines.iter().cloned());
        let t = crate::jobs::now();
        let body = lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n");
        crate::jobs::upsert(&crate::jobs::Job {
            id: format!("checkin-{t}"),
            role: "local".into(),
            task: body.clone(),
            status: crate::jobs::Status::NeedsYou,
            created: t,
            updated: t,
            kind: "checkin".into(),
            title: format!("Check-in {:02}{:02}", clock.minutes / 60, clock.minutes % 60),
            summary: body,
            choices: vec!["Got it".into()],
            ..Default::default()
        });
        if crate::push::configured() {
            let text = if show_titles { lines.join(" · ") } else { format!("{} thing{} may need you. Tap to see.", lines.len(), if lines.len() == 1 { "" } else { "s" }) };
            crate::push::send_in_background(serde_json::json!({ "title": "Loki check-in", "body": text.chars().take(180).collect::<String>(), "url": "/tasks", "tag": "checkin" }));
        }
    }
    save_log(&log);
    Ok(lines)
}

/// Checks once a minute whether a check-in is due.
pub fn spawn(core: Arc<crate::core::Core>, cfg: CheckinConfig, show_titles: bool) {
    if !cfg.enabled {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let c = crate::needs_you::clock();
            let log = load_log();
            let last = if log.date == c.date { log.last_run } else { 0 };
            if due(&cfg, c.minutes, crate::jobs::now(), last) {
                if let Err(e) = run(&core, show_titles).await {
                    eprintln!("[loki-debug] check-in failed: {e}");
                    // Don't retry every minute: count the attempt.
                    let mut l = load_log();
                    if l.date != c.date {
                        l = Log { date: c.date.clone(), ..Default::default() };
                    }
                    l.last_run = crate::jobs::now();
                    save_log(&l);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_only_in_the_window_and_after_the_gap() {
        let cfg = CheckinConfig { enabled: true, ..Default::default() };
        assert!(due(&cfg, 9 * 60, 100_000, 0));
        assert!(!due(&cfg, 7 * 60, 100_000, 0), "before 0800");
        assert!(!due(&cfg, 21 * 60, 100_000, 0), "after 2000");
        assert!(!due(&cfg, 9 * 60, 100_000, 100_000 - 2 * 3600), "only two hours since the last");
        assert!(due(&cfg, 9 * 60, 100_000, 100_000 - 3 * 3600));
        assert!(!due(&CheckinConfig::default(), 9 * 60, 100_000, 0), "off unless enabled");
    }

    #[test]
    fn quiet_says_nothing_and_repeats_are_dropped() {
        assert!(new_lines("QUIET", &[]).is_empty());
        assert!(new_lines("  quiet.", &[]).is_empty());
        let said = vec!["Staff meeting at 1300.".to_string()];
        assert_eq!(new_lines("- Staff meeting at 1300\n- Reply to Sam about the house today\n- a\n- b", &said), ["Reply to Sam about the house today", "a", "b"]);
    }

    #[test]
    fn task_facts_list_what_waits_on_him() {
        let j = |id: &str, status: crate::jobs::Status, kind: &str, updated: u64| crate::jobs::Job { id: id.into(), title: format!("T {id}"), status, kind: kind.into(), updated, ..Default::default() };
        let f = task_facts(&[j("a", crate::jobs::Status::NeedsYou, "worker", 1), j("b", crate::jobs::Status::Working, "worker", 1), j("c", crate::jobs::Status::Stopped, "worker", 50), j("old", crate::jobs::Status::Stopped, "worker", 5), j("ci", crate::jobs::Status::NeedsYou, "checkin", 1)], 10);
        assert_eq!(f, "- Waiting on him: T a\n- Stopped: T c\n");
        assert_eq!(task_facts(&[], 0), "- Nothing waiting on him.\n");
    }
}
