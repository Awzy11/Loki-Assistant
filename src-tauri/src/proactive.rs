//! Short nudges Loki sends without being asked (off unless `[proactive] enabled = true`): a morning summary, a heads-up about
//! tomorrow's dated events, and an evening reminder to close the day. They are built in code from the notes: no model runs, nothing
//! is written to the vault, and they go out as phone notifications.

use crate::config::ProactiveConfig;
use serde_json::{json, Value};
use std::collections::HashMap;

/// A nudge is only sent this long after its time, so a restart later in the day doesn't replay it.
const WINDOW_MIN: u32 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Morning,
    Events,
    Evening,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Morning => "morning",
            Kind::Events => "events",
            Kind::Evening => "evening",
        }
    }
}

fn minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// The nudges due at `now` (minutes after midnight) that haven't gone out `today`. An empty or unreadable time turns one off.
pub fn due(c: &ProactiveConfig, now: u32, today: &str, sent: &HashMap<String, String>) -> Vec<Kind> {
    if !c.enabled {
        return Vec::new();
    }
    [(Kind::Morning, &c.morning), (Kind::Events, &c.events), (Kind::Evening, &c.evening)]
        .into_iter()
        .filter(|(k, at)| minutes(at).is_some_and(|t| now >= t && now < t + WINDOW_MIN) && sent.get(k.name()).map(String::as_str) != Some(today))
        .map(|(k, _)| k)
        .collect()
}

/// A few titles, shortened, so a notification stays readable.
fn list(items: &[String]) -> String {
    const SHOWN: usize = 4;
    let mut out: Vec<String> = items.iter().take(SHOWN).map(|t| if t.chars().count() > 70 { format!("{}…", t.chars().take(69).collect::<String>().trim_end()) } else { t.clone() }).collect();
    if items.len() > SHOWN {
        out.push(format!("+{} more", items.len() - SHOWN));
    }
    out.join("; ")
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// What the notes say today.
#[derive(Debug, Default)]
pub struct Facts {
    /// The day is already closed (the evening form ran): no reminder to close it.
    pub closed: bool,
    pub first_priority: Option<String>,
    pub open_tasks: usize,
    pub open_titles: Vec<String>,
    pub today_events: Vec<String>,
    pub tomorrow_events: Vec<String>,
}

/// The notification for `kind`, or nothing when there is nothing worth saying. Note text is included only with `show_titles`.
pub fn message(kind: Kind, f: &Facts, show_titles: bool) -> Option<Value> {
    let titled = |head: String, items: &[String]| if show_titles && !items.is_empty() { format!("{head}: {}", list(items)) } else { head };
    let (title, body, url) = match kind {
        Kind::Morning => {
            let mut parts = Vec::new();
            if f.open_tasks > 0 {
                parts.push(titled(plural(f.open_tasks, "task") + " on today's note", &f.open_titles));
            }
            if !f.today_events.is_empty() {
                parts.push(titled(plural(f.today_events.len(), "dated event") + " today", &f.today_events));
            }
            if let (true, Some(p), true) = (show_titles, &f.first_priority, f.open_titles.is_empty()) {
                parts.push(format!("First up: {p}"));
            }
            if parts.is_empty() {
                return None;
            }
            ("Your day", parts.join(". "), "/day")
        }
        Kind::Events => {
            if f.tomorrow_events.is_empty() {
                return None;
            }
            ("Tomorrow", titled(plural(f.tomorrow_events.len(), "dated event"), &f.tomorrow_events), "/needs")
        }
        Kind::Evening => {
            if f.closed || f.open_tasks == 0 {
                return None;
            }
            ("Closing the day", titled(format!("{} still open", plural(f.open_tasks, "task")), &f.open_titles), "/day")
        }
    };
    Some(json!({ "title": title, "body": body, "url": url, "tag": format!("proactive-{}", kind.name()) }))
}

fn state_path() -> Option<std::path::PathBuf> {
    Some(crate::paths::data_dir()?.join("loki").join("proactive.json"))
}

/// How long a sent nudge is still handed to a desktop app that was closed when it went out.
const RECENT_SECS: u64 = 12 * 3600;

fn recent_path() -> Option<std::path::PathBuf> {
    Some(crate::paths::data_dir()?.join("loki").join("proactive_recent.json"))
}

fn load_log() -> Vec<Value> {
    recent_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Keeps a sent message so the desktop app can show it too. The file holds note titles, so only the owner can read it.
pub fn remember(message: &Value, date: &str) {
    let Some(path) = recent_path() else { return };
    let mut log = load_log();
    let mut entry = message.clone();
    entry["id"] = json!(format!("{date}-{}", message["tag"].as_str().unwrap_or("nudge")));
    entry["at"] = json!(unix_now());
    log.push(entry);
    let skip = log.len().saturating_sub(10);
    if let Err(e) = std::fs::write(&path, serde_json::to_vec(&log[skip..]).unwrap_or_default()) {
        eprintln!("[loki-debug] proactive: couldn't save the recent list: {e}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
}

fn still_fresh(log: Vec<Value>, now: u64) -> Vec<Value> {
    log.into_iter().filter(|m| m["at"].as_u64().is_some_and(|at| now.saturating_sub(at) < RECENT_SECS)).collect()
}

/// Nudges from the last 12 hours.
pub fn recent() -> Vec<Value> {
    still_fresh(load_log(), unix_now())
}

pub fn load_sent() -> HashMap<String, String> {
    state_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_sent(sent: &HashMap<String, String>) {
    if let Some(p) = state_path() {
        if let Err(e) = std::fs::write(p, serde_json::to_vec(sent).unwrap_or_default()) {
            eprintln!("[loki-debug] proactive: couldn't save state: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> ProactiveConfig {
        ProactiveConfig { enabled: true, ..ProactiveConfig::default() }
    }

    #[test]
    fn closing_reminder_is_at_1730_and_done_by_1900() {
        let c = on();
        assert_eq!(c.evening, "17:30");
        let none = HashMap::new();
        assert!(!due(&c, 17 * 60 + 29, "d", &none).contains(&Kind::Evening));
        assert!(due(&c, 17 * 60 + 30, "d", &none).contains(&Kind::Evening));
        assert!(due(&c, 18 * 60 + 59, "d", &none).contains(&Kind::Evening));
        assert!(!due(&c, 19 * 60, "d", &none).contains(&Kind::Evening));
    }

    #[test]
    fn off_by_default() {
        assert!(due(&ProactiveConfig::default(), 7 * 60 + 30, "2026-11-27", &HashMap::new()).is_empty());
    }

    #[test]
    fn due_once_within_its_window() {
        let mut sent = HashMap::new();
        assert!(due(&on(), 7 * 60 + 29, "d", &sent).is_empty());
        assert_eq!(due(&on(), 7 * 60 + 30, "d", &sent), [Kind::Morning]);
        assert!(due(&on(), 9 * 60 + 1, "d", &sent).is_empty());
        sent.insert("morning".into(), "d".into());
        assert!(due(&on(), 8 * 60, "d", &sent).is_empty());
        assert_eq!(due(&on(), 8 * 60, "e", &sent), [Kind::Morning]);
        let mut c = on();
        c.morning = String::new();
        assert!(due(&c, 8 * 60, "e", &sent).is_empty());
    }

    #[test]
    fn titles_are_shortened_and_old_nudges_expire() {
        let f = Facts { open_tasks: 6, open_titles: (1..=6).map(|i| format!("task {i}")).collect(), ..Facts::default() };
        assert_eq!(message(Kind::Evening, &f, true).unwrap()["body"], "6 tasks still open: task 1; task 2; task 3; task 4; +2 more");
        assert_eq!(message(Kind::Evening, &f, false).unwrap()["body"], "6 tasks still open");
        let closed = Facts { closed: true, ..f };
        assert!(message(Kind::Evening, &closed, true).is_none(), "a closed day gets no closing reminder");
        assert!(list(&["x".repeat(100)]).chars().count() == 70);
        assert_eq!(still_fresh(vec![json!({"at": 100}), json!({"at": 100_000})], 100_100).len(), 1);
    }

    #[test]
    fn says_nothing_when_there_is_nothing_and_hides_note_text_unless_asked() {
        assert!(message(Kind::Morning, &Facts::default(), true).is_none());
        assert!(message(Kind::Events, &Facts::default(), true).is_none());
        let f = Facts { tomorrow_events: vec!["Dentist".into()], ..Facts::default() };
        assert_eq!(message(Kind::Events, &f, false).unwrap()["body"], "1 dated event");
        assert_eq!(message(Kind::Events, &f, true).unwrap()["body"], "1 dated event: Dentist");
    }
}
