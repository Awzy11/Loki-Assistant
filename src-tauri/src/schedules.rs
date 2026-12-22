//! Schedules set by asking: reminders, routines and watches you create, list and cancel from chat.
//!
//! - A **reminder** sends a phone push and posts a note in the conversation it was set in.
//! - A **routine** runs a worker task (`Core::start_worker`) on its schedule, which reports back like any task.
//! - A **watch** runs a worker that checks something and stays silent unless it finds something that needs you.
//!
//! Creating one goes through the approval gate: the local tool is Tier 2 (`ConfirmRequired`), and Claude's request through
//! `loki-bridge-mcp` asks the user on the server (`server::bridge_schedule`). The worker a schedule starts runs under the same
//! tool rules and approvals as the chat. Saved to `<data>/loki/schedules.json` (mode 600).
//!
//! When it fires, written the way the model is asked to write it:
//! `once 2026-12-24 18:00` · `daily 07:30` · `weekdays 16:45` · `weekly Mon,Thu 09:00` · `every 3 hours` · `every 30 minutes`.
//! Times are the server's local time.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Schedule {
    pub id: String,
    /// "reminder", "routine" or "watch".
    pub kind: String,
    pub title: String,
    /// What to do (a routine's or watch's brief; a reminder's detail).
    #[serde(default)]
    pub what: String,
    /// The schedule as written (see the module doc).
    pub when: String,
    /// The conversation it was set in; reminders and results go there.
    pub session_id: String,
    /// Next time it fires (seconds since the epoch); 0 once a one-off has fired.
    pub next: u64,
    pub enabled: bool,
    pub created: u64,
    #[serde(default)]
    pub last_run: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum When {
    Once { date: String, hm: String },
    /// Days of the week, 1 = Monday … 7 = Sunday.
    Days { days: Vec<u32>, hm: String },
    Every { secs: u64 },
}

const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn valid_hm(hm: &str) -> Option<String> {
    let (h, m) = hm.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// Reads a schedule written as in the module doc. Watches and routines may not run more often than every 15 minutes.
pub fn parse(spec: &str) -> Result<When, String> {
    let s = spec.trim().to_ascii_lowercase();
    let mut w = s.split_whitespace();
    let bad = || format!("couldn't read the schedule '{spec}': write it like 'once 2026-12-24 18:00', 'daily 07:30', 'weekdays 16:45', 'weekly mon,thu 09:00' or 'every 3 hours'");
    match (w.next(), w.next(), w.next(), w.next()) {
        (Some("once"), Some(date), Some(hm), None) => {
            let ok_date = date.len() == 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-' && date.replace('-', "").chars().all(|c| c.is_ascii_digit());
            match (ok_date, valid_hm(hm)) {
                (true, Some(hm)) => Ok(When::Once { date: date.to_string(), hm }),
                _ => Err(bad()),
            }
        }
        (Some("daily"), Some(hm), None, None) => valid_hm(hm).map(|hm| When::Days { days: (1..=7).collect(), hm }).ok_or_else(bad),
        (Some("weekdays"), Some(hm), None, None) => valid_hm(hm).map(|hm| When::Days { days: (1..=5).collect(), hm }).ok_or_else(bad),
        (Some("weekends"), Some(hm), None, None) => valid_hm(hm).map(|hm| When::Days { days: vec![6, 7], hm }).ok_or_else(bad),
        (Some("weekly"), Some(days), Some(hm), None) => {
            let mut out = Vec::new();
            for d in days.split(',') {
                let i = DAY_NAMES.iter().position(|n| d.trim().starts_with(n)).ok_or_else(bad)?;
                out.push(i as u32 + 1);
            }
            out.sort();
            out.dedup();
            valid_hm(hm).map(|hm| When::Days { days: out, hm }).ok_or_else(bad)
        }
        (Some("every"), Some(n), Some(unit), None) => {
            let n: u64 = n.parse().map_err(|_| bad())?;
            let secs = if unit.starts_with("hour") { n * 3600 } else if unit.starts_with("min") { n * 60 } else { return Err(bad()) };
            if !(900..=7 * 86400).contains(&secs) {
                return Err("a repeating schedule runs at most every 15 minutes and at least once a week".into());
            }
            Ok(When::Every { secs })
        }
        _ => Err(bad()),
    }
}

/// The epoch seconds and weekday (1 = Monday) of a local date and time, or `None` when it doesn't exist (a DST gap).
pub type LocalClock = dyn Fn(&str, &str) -> Option<(u64, u32)>;

fn system_clock(date: &str, hm: &str) -> Option<(u64, u32)> {
    let out = crate::conversation_log::date_format_for(&format!("{date} {hm}"), "%s %u")?;
    let (s, d) = out.split_once(' ')?;
    Some((s.parse().ok()?, d.parse().ok()?))
}

/// The first time after `now` it fires. `today` is the local date. `None` when a one-off is in the past.
pub fn next_after(when: &When, now: u64, today: &str, clock: &LocalClock) -> Option<u64> {
    match when {
        When::Once { date, hm } => clock(date, hm).map(|(t, _)| t).filter(|t| *t > now),
        When::Days { days, hm } => (0..=8).find_map(|d| {
            let date = crate::needs_you::add_days(today, d);
            clock(&date, hm).filter(|(t, wd)| *t > now && days.contains(wd)).map(|(t, _)| t)
        }),
        When::Every { secs } => Some(now + secs),
    }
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
    crate::paths::data_dir().map(|d| d.join("loki").join("schedules.json"))
}

pub fn load() -> Vec<Schedule> {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(list: &[Schedule]) -> Result<(), String> {
    let p = path().ok_or("no data folder")?;
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

pub const KINDS: [&str; 3] = ["reminder", "routine", "watch"];

/// Checks and saves a new schedule. Returns it, with its first time.
pub fn create(kind: &str, title: &str, what: &str, when: &str, session_id: &str) -> Result<Schedule, String> {
    let kind = kind.trim().to_ascii_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err("kind must be reminder, routine or watch".into());
    }
    let title = title.trim().chars().take(80).collect::<String>();
    if title.is_empty() {
        return Err("give it a title".into());
    }
    if kind != "reminder" && what.trim().is_empty() {
        return Err("say what the routine or watch should do in `what`".into());
    }
    let parsed = parse(when)?;
    if kind == "watch" && matches!(parsed, When::Every { secs } if secs < 3600) {
        return Err("a watch checks at most once an hour".into());
    }
    let now = crate::jobs::now();
    let next = next_after(&parsed, now, &crate::needs_you::clock().date, &system_clock).ok_or("that time has already passed")?;
    let _g = LOCK.lock().unwrap();
    let mut list = load();
    // Keep fired one-offs and cancelled ones for a week so "list" can still show them.
    list.retain(|s| s.enabled || s.last_run.max(s.created) + 7 * 86400 > now);
    if list.iter().filter(|s| s.enabled).count() >= 50 {
        return Err("there are already 50 schedules: cancel some first".into());
    }
    let sched = Schedule { id: format!("sch-{}", now % 10_000_000), kind, title, what: what.trim().to_string(), when: when.trim().to_string(), session_id: session_id.to_string(), next, enabled: true, created: now, last_run: 0 };
    list.push(sched.clone());
    save(&list)?;
    Ok(sched)
}

/// Cancels a schedule. `false` if there is no active one with this id.
pub fn cancel(id: &str) -> bool {
    let _g = LOCK.lock().unwrap();
    let mut list = load();
    let Some(s) = list.iter_mut().find(|s| s.id == id && s.enabled) else { return false };
    s.enabled = false;
    save(&list).is_ok()
}

/// Active schedules, soonest first.
pub fn active() -> Vec<Schedule> {
    let mut v: Vec<Schedule> = load().into_iter().filter(|s| s.enabled).collect();
    v.sort_by_key(|s| s.next);
    v
}

/// One line per active schedule, for the model and `/schedules`.
pub fn render(list: &[Schedule]) -> String {
    if list.is_empty() {
        return "No reminders, routines or watches are set.".into();
    }
    list.iter()
        .map(|s| format!("- {} · {} \"{}\" · {} · next {}", s.id, s.kind, s.title, s.when, crate::conversation_log::date_format_at(s.next as i64, "%a %d %b %H:%M")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Takes the schedules due at `now`, moving each to its next time (a one-off is switched off). A time missed by more than six
/// hours (the server was off) is skipped, not replayed.
pub fn take_due(now: u64, today: &str, clock: &LocalClock) -> Vec<Schedule> {
    let _g = LOCK.lock().unwrap();
    let mut list = load();
    let mut due = Vec::new();
    for s in list.iter_mut().filter(|s| s.enabled && s.next <= now) {
        let late = now.saturating_sub(s.next) > 6 * 3600;
        if !late {
            due.push(s.clone());
            s.last_run = now;
        }
        match parse(&s.when).ok().and_then(|w| next_after(&w, now, today, clock)) {
            Some(n) => s.next = n,
            None => {
                s.enabled = false;
                s.next = 0;
            }
        }
    }
    let _ = save(&list);
    due
}

/// Checks every 30 seconds and fires what is due (`Core::fire_schedule`).
pub fn spawn(core: std::sync::Arc<crate::core::Core>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let now = crate::jobs::now();
            if !load().iter().any(|s| s.enabled && s.next <= now) {
                continue;
            }
            for s in take_due(now, &crate::needs_you::clock().date, &system_clock) {
                core.clone().fire_schedule(s).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake local clock: 2026-12-21 is a Monday; each day starts at day_index * 86400.
    fn clock(date: &str, hm: &str) -> Option<(u64, u32)> {
        let day: i64 = match date {
            "2026-12-21" => 0, "2026-12-22" => 1, "2026-12-23" => 2, "2026-12-24" => 3, "2026-12-25" => 4,
            "2026-12-26" => 5, "2026-12-27" => 6, "2026-12-28" => 7, "2026-12-29" => 8, "2026-12-30" => 9,
            _ => return None,
        };
        let (h, m) = hm.split_once(':')?;
        let secs = day * 86400 + h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60;
        Some((secs as u64 + 1_000_000, (day % 7) as u32 + 1))
    }
    const T0: u64 = 1_000_000; // 2026-12-21 00:00

    #[test]
    fn reads_the_written_forms() {
        assert_eq!(parse("daily 7:30").unwrap(), When::Days { days: (1..=7).collect(), hm: "07:30".into() });
        assert_eq!(parse("Weekly Thu,mon 09:00").unwrap(), When::Days { days: vec![1, 4], hm: "09:00".into() });
        assert_eq!(parse("once 2026-12-24 18:00").unwrap(), When::Once { date: "2026-12-24".into(), hm: "18:00".into() });
        assert_eq!(parse("every 3 hours").unwrap(), When::Every { secs: 10800 });
        assert!(parse("every 5 minutes").is_err());
        assert!(parse("daily 25:00").is_err());
        assert!(parse("sometime soon").is_err());
    }

    #[test]
    fn finds_the_next_time() {
        let now = T0 + 86400 + 10 * 3600; // Tuesday 10:00
        let at = |d: u64, h: u64| T0 + d * 86400 + h * 3600;
        assert_eq!(next_after(&parse("daily 09:00").unwrap(), now, "2026-12-22", &clock), Some(at(2, 9)), "tomorrow, today's has passed");
        assert_eq!(next_after(&parse("daily 11:00").unwrap(), now, "2026-12-22", &clock), Some(at(1, 11)));
        assert_eq!(next_after(&parse("weekdays 09:00").unwrap(), at(4, 10), "2026-12-25", &clock), Some(at(7, 9)), "Friday after nine: Monday");
        assert_eq!(next_after(&parse("weekly mon 08:00").unwrap(), now, "2026-12-22", &clock), Some(at(7, 8)));
        assert_eq!(next_after(&parse("once 2026-12-21 09:00").unwrap(), now, "2026-12-22", &clock), None, "in the past");
    }

    #[test]
    fn due_schedules_fire_once_and_move_on_and_old_misses_are_skipped() {
        let file = std::env::temp_dir().join(format!("loki-sched-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_file(&file);
        TEST_FILE.with(|f| *f.borrow_mut() = Some(file.clone()));
        let mk = |id: &str, when: &str, next: u64| Schedule { id: id.into(), kind: "reminder".into(), title: id.into(), what: String::new(), when: when.into(), session_id: "s".into(), next, enabled: true, created: 0, last_run: 0 };
        let now = T0 + 86400 + 9 * 3600 + 60; // Tuesday 09:01
        save(&[mk("daily", "daily 09:00", now - 60), mk("once", "once 2026-12-22 09:00", now - 60), mk("missed", "daily 09:00", now - 8 * 3600), mk("later", "daily 18:00", now + 3600)]).unwrap();
        let due: Vec<String> = take_due(now, "2026-12-22", &clock).into_iter().map(|s| s.id).collect();
        assert_eq!(due, ["daily", "once"]);
        let after = load();
        let get = |id: &str| after.iter().find(|s| s.id == id).unwrap().clone();
        assert_eq!(get("daily").next, T0 + 2 * 86400 + 9 * 3600);
        assert!(!get("once").enabled);
        assert!(get("missed").enabled && get("missed").next > now && get("missed").last_run == 0, "skipped, not replayed");
        assert!(take_due(now, "2026-12-22", &clock).is_empty(), "nothing fires twice");
        assert!(cancel("later"));
        assert!(!cancel("later"));
        let _ = std::fs::remove_file(&file);
    }
}
