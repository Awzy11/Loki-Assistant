//! Extract: the local model reads one message (or any text in Loki) and PROPOSES action items and events. Nothing is
//! written until the owner ticks and approves each one. Approved events go into `60 - MOCs/Upcoming Events.md` in its
//! existing format; approved actions with a date go there too (date-anchored items live in that one file), and
//! undated actions become `00 - Inbox/` notes for `/inbox-triage`. Only the approved fields are written, never the
//! message text. Already-extracted sources are remembered so the same message isn't proposed twice.

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub const EVENTS_PATH: &str = "60 - MOCs/Upcoming Events.md";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Proposal {
    /// "action" | "event"
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub place: String,
    #[serde(default)]
    pub next_action: String,
    #[serde(default)]
    pub area: String,
    #[serde(default)]
    pub note: String,
}

pub fn prompt(text: &str, today: &str, weekday: &str) -> (String, String) {
    let system = format!(
        "You find the things a person must DO and the things that are SCHEDULED in a piece of text. He is the owner, a student, Springfield. Today is {weekday} {today}. Resolve relative dates (Friday, next week, tomorrow) to YYYY-MM-DD from today.\n\
Output a JSON array and nothing else; [] if there is nothing. One object per item:\n\
{{\"kind\":\"action\",\"title\":\"short imperative\",\"date\":\"YYYY-MM-DD or empty (the due date)\",\"next_action\":\"first concrete step, under 12 words\",\"area\":\"Home|School|Self|Tech\",\"note\":\"\"}}\n\
{{\"kind\":\"event\",\"title\":\"what it is\",\"date\":\"YYYY-MM-DD\",\"start\":\"HH:MM 24h or empty\",\"end\":\"HH:MM or empty\",\"place\":\"\",\"note\":\"\"}}\n\
Rules: an action is something he must do or reply to; an event has a date (and usually a time or place) he should be at or aware of. Do not invent dates, times, places or tasks that are not in the text; leave a field empty instead. Skip marketing, receipts and anything with no action or date. At most 8 items. Titles under 80 characters, no quotes from the text."
    );
    (system, text.chars().take(9000).collect())
}

fn valid_date(d: &str) -> bool {
    Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(d) && d[5..7].parse::<u32>().is_ok_and(|m| (1..=12).contains(&m)) && d[8..10].parse::<u32>().is_ok_and(|x| (1..=31).contains(&x))
}
fn valid_time(t: &str) -> bool {
    Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").unwrap().is_match(t)
}

/// Parses and cleans the model's answer: bad dates, times and kinds are dropped rather than trusted.
pub fn parse(reply: &str) -> Vec<Proposal> {
    let (Some(a), Some(b)) = (reply.find('['), reply.rfind(']')) else { return Vec::new() };
    let raw: Vec<Value> = serde_json::from_str(&reply[a..=b]).unwrap_or_default();
    let s = |v: &Value, k: &str, n: usize| v[k].as_str().unwrap_or("").replace(['\n', '\r'], " ").trim().chars().take(n).collect::<String>();
    let mut out = Vec::new();
    for v in raw.iter().take(8) {
        let kind = s(v, "kind", 10).to_lowercase();
        let title = s(v, "title", 100);
        if title.is_empty() || !(kind == "action" || kind == "event") {
            continue;
        }
        let date = s(v, "date", 10);
        let date = if valid_date(&date) { date } else { String::new() };
        if kind == "event" && date.is_empty() {
            continue; // an event without a date can't go on the calendar
        }
        let t = |k: &str| { let x = s(v, k, 5); if valid_time(&x) { x } else { String::new() } };
        let area = s(v, "area", 10);
        let area = ["Home", "School", "Self", "Tech"].iter().find(|a| a.eq_ignore_ascii_case(&area)).map(|a| a.to_string()).unwrap_or_default();
        out.push(Proposal { kind, title, date, start: t("start"), end: t("end"), place: s(v, "place", 80), next_action: s(v, "next_action", 100), area, note: s(v, "note", 160) });
    }
    out
}

/// Re-checks a proposal that came back from the browser (the user can edit fields): same rules as `parse`.
pub fn sanitize(p: Proposal) -> Option<Proposal> {
    let one = |s: &str, n: usize| s.replace(['\n', '\r'], " ").trim().chars().take(n).collect::<String>();
    let kind = p.kind.to_lowercase();
    let title = one(&p.title, 100);
    let date = if valid_date(p.date.trim()) { p.date.trim().to_string() } else { String::new() };
    if title.is_empty() || !(kind == "action" || kind == "event") || (kind == "event" && date.is_empty()) {
        return None;
    }
    let t = |x: &str| if valid_time(x.trim()) { x.trim().to_string() } else { String::new() };
    let area = ["Home", "School", "Self", "Tech"].iter().find(|a| a.eq_ignore_ascii_case(p.area.trim())).map(|a| a.to_string()).unwrap_or_default();
    Some(Proposal { kind, title, date, start: t(&p.start), end: t(&p.end), place: one(&p.place, 80), next_action: one(&p.next_action, 100), area, note: one(&p.note, 160) })
}

/// The lines (bullet first) an approved proposal adds under its date in the events file.
pub fn event_lines(p: &Proposal, label: &str, today: &str) -> Vec<String> {
    let title = if p.kind == "action" { format!("Due: {}", p.title) } else { p.title.clone() };
    let mut bits: Vec<String> = Vec::new();
    if !p.start.is_empty() {
        bits.push(if p.end.is_empty() { p.start.clone() } else { format!("{}–{}", p.start, p.end) });
    }
    if !p.place.is_empty() {
        bits.push(p.place.clone());
    }
    if p.kind == "action" && !p.next_action.is_empty() {
        bits.push(format!("first step: {}", p.next_action));
    }
    if !p.note.is_empty() {
        bits.push(p.note.clone());
    }
    let detail = if bits.is_empty() { String::new() } else { format!(" — {}", bits.join(", ")) };
    vec![format!("- **{title}**{detail} *(extracted from {label}, {today})*")]
}

fn is_month(h: &str) -> bool {
    Regex::new(r"^\d{4}-\d{2}$").unwrap().is_match(h.trim())
}

/// Inserts `lines` under `### <date>` inside `## <YYYY-MM>`, creating either heading in date order. Returns the new text.
pub fn insert_event(text: &str, date: &str, day_name: &str, lines: &[String]) -> String {
    let month = &date[..7];
    let mut ls: Vec<String> = text.lines().map(String::from).collect();
    let heading = format!("### {date} — {day_name}");
    let last_content = |ls: &[String], from: usize, to: usize| -> Option<usize> { (from..to).rev().find(|&i| !ls[i].trim().is_empty()) };
    match ls.iter().position(|l| l.trim() == format!("## {month}")) {
        None => {
            let pos = ls.iter().position(|l| l.starts_with("## ") && is_month(&l[3..]) && l[3..].trim() > month).unwrap_or(ls.len());
            let mut block = vec![format!("## {month}"), String::new(), heading];
            block.extend(lines.iter().cloned());
            block.push(String::new());
            if pos == ls.len() && ls.last().is_some_and(|l| !l.trim().is_empty()) {
                block.insert(0, String::new());
            }
            for (k, b) in block.into_iter().enumerate() {
                ls.insert(pos + k, b);
            }
        }
        Some(m) => {
            let end = (m + 1..ls.len()).find(|&i| ls[i].starts_with("## ")).unwrap_or(ls.len());
            match (m + 1..end).find(|&i| ls[i].starts_with(&format!("### {date}"))) {
                Some(d) => {
                    let e = (d + 1..end).find(|&i| ls[i].starts_with('#')).unwrap_or(end);
                    let at = last_content(&ls, d + 1, e).map_or(d + 1, |i| i + 1);
                    for (k, l) in lines.iter().enumerate() {
                        ls.insert(at + k, l.clone());
                    }
                }
                None => {
                    let later = (m + 1..end).find(|&i| ls[i].starts_with("### ") && ls[i].len() >= 14 && &ls[i][4..14] > date);
                    let mut block = vec![heading.clone()];
                    block.extend(lines.iter().cloned());
                    block.push(String::new());
                    match later {
                        Some(i) => {
                            for (k, b) in block.into_iter().enumerate() {
                                ls.insert(i + k, b);
                            }
                        }
                        None => {
                            // end of the month: after its last bullet; the blank line that followed it stays after the new block
                            let at = last_content(&ls, m + 1, end).map_or(m + 1, |i| i + 1);
                            let mut block = vec![String::new(), heading];
                            block.extend(lines.iter().cloned());
                            for (k, b) in block.into_iter().enumerate() {
                                ls.insert(at + k, b);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut out = ls.join("\n");
    if text.ends_with('\n') || !text.contains('\n') {
        out.push('\n');
    }
    out
}

/// Every original line still present, in order (blank lines aside): the safety check before overwriting the file.
pub fn preserves(old: &str, new: &str) -> bool {
    let mut it = new.lines();
    old.lines().filter(|l| !l.trim().is_empty()).all(|l| it.any(|n| n == l))
}

pub fn safe_filename(title: &str) -> String {
    let s: String = title.chars().map(|c| if "/\\:*?\"<>|#^[]".contains(c) { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(80).collect::<String>().trim().to_string()
}

/// An undated action as an Inbox note: tagged for triage, with the source and what was suggested. No message text.
pub fn inbox_note(p: &Proposal, label: &str, link: &str, today: &str) -> String {
    let mut s = String::from("---\ntags: [action]\nestimate:\n");
    s.push_str(&format!("next_action: {}\n", p.next_action.replace(':', " -")));
    if !link.is_empty() {
        s.push_str(&format!("source: {link}\n"));
    }
    s.push_str(&format!("---\n# {}\n\n", p.title));
    if !p.next_action.is_empty() {
        s.push_str(&format!("- [ ] {}\n", p.next_action));
    }
    if !p.area.is_empty() {
        s.push_str(&format!("\nSuggested area: {}.\n", p.area));
    }
    if !p.note.is_empty() {
        s.push_str(&format!("\n{}\n", p.note));
    }
    s.push_str(&format!("\nCaptured from {label} on {today} with Loki Extract.\n"));
    s
}

fn seen_path() -> Option<std::path::PathBuf> {
    let d = dirs::data_dir()?.join("loki");
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join("extract_seen.json"))
}
pub fn seen(key: &str) -> bool {
    seen_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<HashMap<String, u64>>(&t).ok()).is_some_and(|m| m.contains_key(key))
}
pub fn mark_seen(key: &str) {
    let Some(p) = seen_path() else { return };
    let mut m: HashMap<String, u64> = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    m.insert(key.to_string(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    if m.len() > 2000 {
        m.clear();
    }
    let _ = std::fs::write(p, serde_json::to_string(&m).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    const EV: &str = "# Upcoming Events\n\n---\n\n## 2026-10\n\n### 2026-10-27 — Tuesday\n- **research project ask**\n  - detail\n\n### 2026-10-29 — Thursday\n- **Call**\n\n## 2026-12\n\n### 2026-12-13 — Sunday\n- **race MILE**\n";

    fn lines(t: &str) -> Vec<String> { vec![format!("- **{t}**")] }

    #[test]
    fn parses_and_cleans_proposals() {
        let p = parse("sure: [{\"kind\":\"event\",\"title\":\"Inspection\",\"date\":\"2026-11-03\",\"start\":\"10:00\",\"end\":\"25:99\"},{\"kind\":\"event\",\"title\":\"No date\"},{\"kind\":\"action\",\"title\":\"Reply\",\"date\":\"someday\",\"area\":\"school\"},{\"kind\":\"junk\",\"title\":\"x\"}]");
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].start.as_str(), p[0].end.as_str()), ("10:00", ""));
        assert_eq!((p[1].date.as_str(), p[1].area.as_str()), ("", "School"));
    }

    #[test]
    fn inserts_in_date_order_and_keeps_everything() {
        // existing day: appended to its block
        let a = insert_event(EV, "2026-10-27", "Tuesday", &lines("New"));
        assert!(a.contains("  - detail\n- **New**\n\n### 2026-10-29"));
        // new day between two days
        let b = insert_event(EV, "2026-10-28", "Wednesday", &lines("Mid"));
        let (i27, i28, i29) = (b.find("### 2026-10-27").unwrap(), b.find("### 2026-10-28").unwrap(), b.find("### 2026-10-29").unwrap());
        assert!(i27 < i28 && i28 < i29);
        assert!(preserves(EV, &b));
        // new day at the end of an existing month
        let c = insert_event(EV, "2026-10-31", "Saturday", &lines("Late"));
        assert!(c.find("### 2026-10-31").unwrap() < c.find("## 2026-12").unwrap());
        assert!(preserves(EV, &c) && c.contains("- **Late**\n\n## 2026-12"));
        // new month between, and a new month at the end
        let d = insert_event(EV, "2026-11-02", "Monday", &lines("Nov"));
        assert!(d.find("## 2026-10").unwrap() < d.find("## 2026-11").unwrap() && d.find("## 2026-11").unwrap() < d.find("## 2026-12").unwrap());
        let e = insert_event(EV, "2027-01-05", "Tuesday", &lines("Jan"));
        assert!(e.trim_end().ends_with("- **Jan**") && preserves(EV, &e));
    }

    #[test]
    fn builds_lines_and_notes() {
        let p = Proposal { kind: "action".into(), title: "Renew policy".into(), date: "2026-11-05".into(), next_action: "compare quotes".into(), area: "Home".into(), ..Default::default() };
        let l = event_lines(&p, "an email", "2026-10-27");
        assert_eq!(l[0], "- **Due: Renew policy** — first step: compare quotes *(extracted from an email, 2026-10-27)*");
        let note = inbox_note(&p, "an email", "https://mail.google.com/x", "2026-10-27");
        assert!(note.starts_with("---\ntags: [action]") && note.contains("Suggested area: Home."));
        assert_eq!(safe_filename("Re: a/b? [x] #1"), "Re a b x 1");
    }
}
