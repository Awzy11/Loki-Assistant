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

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// What the notes say today.
#[derive(Debug, Default)]
pub struct Facts {
    pub first_priority: Option<String>,
    pub open_tasks: usize,
    pub today_events: Vec<String>,
    pub tomorrow_events: Vec<String>,
}

/// The notification for `kind`, or nothing when there is nothing worth saying. Note text is included only with `show_titles`.
pub fn message(kind: Kind, f: &Facts, show_titles: bool) -> Option<Value> {
    let titled = |head: String, items: &[String]| if show_titles && !items.is_empty() { format!("{head}: {}", items.join("; ")) } else { head };
    let (title, body, url) = match kind {
        Kind::Morning => {
            let mut parts = Vec::new();
            if f.open_tasks > 0 {
                parts.push(plural(f.open_tasks, "task") + " on today's note");
            }
            if !f.today_events.is_empty() {
                parts.push(titled(plural(f.today_events.len(), "dated event") + " today", &f.today_events));
            }
            if let (true, Some(p)) = (show_titles, &f.first_priority) {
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
            if f.open_tasks == 0 {
                return None;
            }
            ("Closing the day", format!("{} still open. Open Today to tick or move them whenever suits.", plural(f.open_tasks, "task")), "/day")
        }
    };
    Some(json!({ "title": title, "body": body, "url": url, "tag": format!("proactive-{}", kind.name()) }))
}

fn state_path() -> Option<std::path::PathBuf> {
    Some(crate::paths::data_dir()?.join("loki").join("proactive.json"))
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
    fn says_nothing_when_there_is_nothing_and_hides_note_text_unless_asked() {
        assert!(message(Kind::Morning, &Facts::default(), true).is_none());
        assert!(message(Kind::Events, &Facts::default(), true).is_none());
        let f = Facts { tomorrow_events: vec!["Dentist".into()], ..Facts::default() };
        assert_eq!(message(Kind::Events, &f, false).unwrap()["body"], "1 dated event");
        assert_eq!(message(Kind::Events, &f, true).unwrap()["body"], "1 dated event: Dentist");
    }
}
