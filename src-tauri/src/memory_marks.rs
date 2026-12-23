//! Memory with marks: what Loki keeps about you, each entry marked by how sure it is.
//!
//! - A **rule** is something you told Loki to do or not do, kept in your own words. Confirmed when you said it.
//! - A **goal** is something you're working toward. Confirmed when you said it; inferred when Loki worked it out.
//! - A **guess** is something Loki noticed about you. Always inferred until you tap yes.
//!
//! Inferred entries are shown to the models as unconfirmed, never as fact, and wait on the Memory page for a yes (it becomes
//! confirmed) or a no (it is removed). Saved to `<data>/loki/memory_marks.json` (mode 600). The dated log of what you talked
//! through (`talk_log`) is built from the conversations Loki already keeps, not stored twice.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    /// "rule", "goal" or "guess".
    pub kind: String,
    /// In your words for a rule or a goal you stated; Loki's wording for an inferred one.
    pub text: String,
    /// "confirmed" or "inferred".
    pub mark: String,
    pub created: u64,
    #[serde(default)]
    pub confirmed_at: u64,
    /// The conversation it came from.
    #[serde(default)]
    pub session_id: String,
}

static LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
thread_local! {
    static TEST_FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn path() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_FILE.with(|f| f.borrow().clone()) {
        return Some(p);
    }
    crate::paths::data_dir().map(|d| d.join("loki").join("memory_marks.json"))
}

pub fn list() -> Vec<Entry> {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(v: &[Entry]) -> Result<(), String> {
    let p = path().ok_or("no data folder")?;
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    crate::paths::write_private(&p, serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// The mark a new entry gets: a rule or goal you said yourself is confirmed; a guess, or anything Loki worked out, is inferred.
pub fn mark_for(kind: &str, said_by_user: bool) -> &'static str {
    if said_by_user && kind != "guess" { "confirmed" } else { "inferred" }
}

fn norm(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Keeps a new entry. The same text of the same kind is kept once (saying it yourself confirms an inferred one).
pub fn add(kind: &str, text: &str, said_by_user: bool, session_id: &str) -> Result<Entry, String> {
    let kind = kind.trim().to_ascii_lowercase();
    if !["rule", "goal", "guess"].contains(&kind.as_str()) {
        return Err("kind must be rule, goal or guess".into());
    }
    let text = text.trim().chars().take(400).collect::<String>();
    if text.is_empty() {
        return Err("text is empty".into());
    }
    let _g = LOCK.lock().unwrap();
    let mut v = list();
    let now = crate::jobs::now();
    let mark = mark_for(&kind, said_by_user);
    if let Some(e) = v.iter_mut().find(|e| e.kind == kind && norm(&e.text) == norm(&text)) {
        if mark == "confirmed" && e.mark != "confirmed" {
            e.mark = "confirmed".into();
            e.confirmed_at = now;
        }
        let out = e.clone();
        save(&v)?;
        return Ok(out);
    }
    if v.len() >= 300 {
        return Err("memory holds 300 entries: remove some on the Memory page first".into());
    }
    let e = Entry { id: format!("m{now}{}", v.len()), kind, text, mark: mark.into(), created: now, confirmed_at: if mark == "confirmed" { now } else { 0 }, session_id: session_id.to_string() };
    v.push(e.clone());
    save(&v)?;
    Ok(e)
}

/// Your answer on the Memory page: "yes" confirms, "no" removes, "edit" replaces the text (and confirms it: it's now in
/// your words). `false` when there is no such entry.
pub fn decide(id: &str, action: &str, text: &str) -> Result<bool, String> {
    let _g = LOCK.lock().unwrap();
    let mut v = list();
    let Some(i) = v.iter().position(|e| e.id == id) else { return Ok(false) };
    let now = crate::jobs::now();
    match action {
        "yes" => {
            v[i].mark = "confirmed".into();
            v[i].confirmed_at = now;
        }
        "no" => {
            v.remove(i);
        }
        "edit" if !text.trim().is_empty() => {
            v[i].text = text.trim().chars().take(400).collect();
            v[i].mark = "confirmed".into();
            v[i].confirmed_at = now;
        }
        _ => return Err("action must be yes, no or edit (with text)".into()),
    }
    save(&v)?;
    Ok(true)
}

/// The block every model sees: confirmed rules and goals as standing instructions, inferred ones as unconfirmed.
pub fn prompt_block_for(v: &[Entry]) -> String {
    if v.is_empty() {
        return String::new();
    }
    let pick = |kind: &str, mark: &str| v.iter().filter(|e| e.kind == kind && e.mark == mark).map(|e| format!("- {}", e.text)).collect::<Vec<_>>();
    let mut out = String::from("\n\n## What you know about the user (memory)\n");
    let rules = pick("rule", "confirmed");
    if !rules.is_empty() {
        out.push_str(&format!("Rules he gave you, in his words (follow them):\n{}\n", rules.join("\n")));
    }
    let goals = pick("goal", "confirmed");
    if !goals.is_empty() {
        out.push_str(&format!("His goals (confirmed):\n{}\n", goals.join("\n")));
    }
    let inferred: Vec<String> = v.iter().filter(|e| e.mark == "inferred").map(|e| format!("- ({}) {}", e.kind, e.text)).collect();
    if !inferred.is_empty() {
        out.push_str(&format!("Inferred, NOT confirmed by him (don't treat as fact or mention as settled; ask if it matters):\n{}\n", inferred.join("\n")));
    }
    out.push_str("To keep something new, use `memory_note`: a rule or goal in his own words when he states it (said_by_user true), or a guess you noticed (said_by_user false).\n");
    out
}

pub fn prompt_block() -> String {
    prompt_block_for(&list())
}

/// One line per entry, for the model's `memory_list`.
pub fn render(v: &[Entry]) -> String {
    if v.is_empty() {
        return "Nothing is kept yet.".into();
    }
    v.iter().map(|e| format!("- {} · {} · {} · {}", e.id, e.kind, e.mark, e.text)).collect::<Vec<_>>().join("\n")
}

/// The dated log of what you talked through: conversations by day (newest first), each with its title and, when Loki has
/// summarised it, the summary's first sentence. Task threads are left out (their task is the record).
pub fn talk_log(sessions: &[crate::session_store::SessionSummary], summary_of: &dyn Fn(&str) -> String, days: usize) -> Vec<serde_json::Value> {
    use std::collections::BTreeMap;
    let mut by_day: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
    for s in sessions.iter().filter(|s| s.updated > 0 && s.turns > 0 && crate::jobs::task_of_thread(&s.session_id).is_none()) {
        let date = crate::conversation_log::date_format_at(s.updated as i64, "%Y-%m-%d");
        if date.is_empty() {
            continue;
        }
        let sum = summary_of(&s.session_id);
        let first: String = sum.split_inclusive(['.', '\n']).next().unwrap_or("").trim().chars().take(200).collect();
        by_day.entry(date).or_default().push(serde_json::json!({ "session_id": s.session_id, "title": s.title, "summary": first, "turns": s.turns }));
    }
    by_day.into_iter().rev().take(days).map(|(date, talks)| serde_json::json!({ "date": date, "talks": talks })).collect()
}

/// Shared context: finished tasks join the talk log under their day and space, with their result's first sentence. A task
/// whose result stayed local already says so in its result, so nothing private is added.
pub fn add_task_records(log: &mut Vec<serde_json::Value>, jobs: &[crate::jobs::Job], days: usize) {
    use std::collections::BTreeMap;
    let mut by_day: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
    for j in jobs.iter().filter(|j| j.status == crate::jobs::Status::Done && !j.thread.is_empty() && j.kind != "suggestion" && j.kind != "watch") {
        let date = crate::conversation_log::date_format_at(j.updated as i64, "%Y-%m-%d");
        if date.is_empty() {
            continue;
        }
        let first: String = j.summary.split_inclusive(['.', '\n']).next().unwrap_or("").trim().chars().take(200).collect();
        by_day.entry(date).or_default().push(serde_json::json!({ "session_id": j.thread, "title": crate::jobs::title_of(j), "summary": first, "task": true, "space": j.space.as_deref().map(crate::spaces::label).unwrap_or("General") }));
    }
    for (date, tasks) in by_day {
        match log.iter_mut().find(|d| d["date"] == date.as_str()) {
            Some(d) => d["talks"].as_array_mut().into_iter().for_each(|a| a.extend(tasks.clone())),
            None => log.push(serde_json::json!({ "date": date, "talks": tasks })),
        }
    }
    log.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
    log.truncate(days);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> std::path::PathBuf {
        let f = std::env::temp_dir().join(format!("loki-mem-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_file(&f);
        TEST_FILE.with(|t| *t.borrow_mut() = Some(f.clone()));
        f
    }

    #[test]
    fn marks_follow_who_said_it() {
        assert_eq!(mark_for("rule", true), "confirmed");
        assert_eq!(mark_for("goal", false), "inferred");
        assert_eq!(mark_for("guess", true), "inferred", "a guess waits for a yes even if he seemed to say it");
    }

    #[test]
    fn a_guess_waits_for_yes_and_no_removes_it() {
        let f = temp();
        let g = add("guess", "Prefers early gym slots", false, "s").unwrap();
        assert_eq!(g.mark, "inferred");
        let r = add("rule", "No tasks before 0730 on weekdays", true, "s").unwrap();
        assert_eq!(r.mark, "confirmed");
        assert!(prompt_block().contains("Inferred, NOT confirmed"));
        assert!(decide(&g.id, "yes", "").unwrap());
        assert_eq!(list().iter().find(|e| e.id == g.id).unwrap().mark, "confirmed");
        assert!(decide(&r.id, "no", "").unwrap());
        assert!(list().iter().all(|e| e.id != r.id));
        assert!(!decide("missing", "yes", "").unwrap());
        // Saying an inferred goal yourself confirms it instead of adding a second copy.
        add("goal", "Run the MCM 8K under 40 minutes", false, "s").unwrap();
        let c = add("goal", "run the MCM 8K  under 40 minutes", true, "s").unwrap();
        assert_eq!(c.mark, "confirmed");
        assert_eq!(list().iter().filter(|e| e.kind == "goal").count(), 1);
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn the_prompt_block_separates_confirmed_from_inferred() {
        let e = |kind: &str, text: &str, mark: &str| Entry { id: text.into(), kind: kind.into(), text: text.into(), mark: mark.into(), created: 0, confirmed_at: 0, session_id: String::new() };
        let b = prompt_block_for(&[e("rule", "Water the plants on Sundays", "confirmed"), e("goal", "Finish the garden shed", "confirmed"), e("guess", "Likes Brave", "inferred")]);
        assert!(b.contains("in his words (follow them):\n- Water the plants on Sundays"));
        assert!(b.contains("His goals (confirmed):\n- Finish the garden shed"));
        assert!(b.contains("NOT confirmed by him (don't treat as fact or mention as settled; ask if it matters):\n- (guess) Likes Brave"));
        assert_eq!(prompt_block_for(&[]), "");
    }

    #[test]
    fn finished_tasks_join_the_talk_log_under_their_space() {
        use crate::jobs::{Job, Status};
        let t = 1_800_000_000;
        let day = crate::conversation_log::date_format_at(t as i64, "%Y-%m-%d");
        let mut log = vec![serde_json::json!({ "date": day, "talks": [{ "title": "A chat" }] })];
        let jobs = vec![
            Job { id: "1".into(), title: "Plan runs".into(), status: Status::Done, updated: t, thread: "th1".into(), space: Some("fitness".into()), summary: "Three easy runs. Then more.".into(), ..Default::default() },
            Job { id: "2".into(), title: "Still going".into(), status: Status::Working, updated: t, thread: "th2".into(), ..Default::default() },
            Job { id: "3".into(), title: "Older".into(), status: Status::Done, updated: t - 86_400 * 3, thread: "th3".into(), summary: "ok".into(), ..Default::default() },
        ];
        add_task_records(&mut log, &jobs, 14);
        let talks = log[0]["talks"].as_array().unwrap();
        assert_eq!(talks.len(), 2);
        assert_eq!(talks[1]["space"], "Fitness");
        assert_eq!(talks[1]["summary"], "Three easy runs.");
        assert_eq!(log.len(), 2, "an older day is added");
        assert_eq!(log[1]["talks"][0]["space"], "General");
        add_task_records(&mut log, &[], 1);
        assert_eq!(log.len(), 1);
    }
}
