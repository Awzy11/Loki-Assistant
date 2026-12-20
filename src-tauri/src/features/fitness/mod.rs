//! Fitness in Loki: read and fill in training notes, and see the program, methodology, PRs and flags.
//! The notes stay the source of truth: Loki edits cells and assessment lines in place and writes the
//! whole note back only if it hasn't changed in Obsidian since it was opened.

use crate::note_store::NoteStore;
use serde_json::{json, Value};

pub const TRAINING: &str = "15 - Training/";
pub const HEALTH: &str = "80 - Reference/Health/";
pub const PRS: &str = "80 - Reference/Health/Personal Records.md";
pub const FLAGS: &str = "80 - Reference/Health/Training Flags.md";
pub const METHOD: &str = "80 - Reference/Health/Workout Program Structure.md";

fn clean(p: &str) -> bool {
    p.ends_with(".md") && !p.contains("..") && !p.starts_with('/') && !p.contains('\\')
}

/// Loki may read training notes (archive included) and the health reference notes.
pub fn readable(p: &str) -> bool {
    clean(p) && (p.starts_with(TRAINING) || p.starts_with(HEALTH))
}

/// Loki may write this week's-style training notes (top level of the folder, not the archive), the PRs note and the flags note.
pub fn writable(p: &str) -> bool {
    clean(p) && ((p.starts_with(TRAINING) && !p[TRAINING.len()..].contains('/') && !p.ends_with("AGENTS.md")) || p == PRS || p == FLAGS)
}

fn frontmatter_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    rest[..end].lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim()))
}

/// The note's date from its file name (`YYYY-MM-DD — …`).
fn date_of(name: &str) -> Option<&str> {
    let d = name.get(..10)?;
    (d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-').then_some(d)
}

/// A session counts as logged once its assessment says it was completed, or any "Actual" cell is filled.
pub fn logged(text: &str) -> bool {
    let completed = text.lines().any(|l| {
        let t = l.trim();
        t.strip_prefix("**Completed:**").is_some_and(|v| !v.trim().is_empty() && !v.trim().starts_with('*'))
    });
    if completed {
        return true;
    }
    // any table whose header has an "Actual" column with a value in that column
    let mut actual_col: Option<usize> = None;
    for l in text.lines() {
        let t = l.trim();
        if !t.starts_with('|') {
            actual_col = None;
            continue;
        }
        let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
        if cells.iter().all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ') && !c.is_empty()) {
            continue;
        }
        match actual_col {
            None => actual_col = cells.iter().position(|c| c.to_lowercase().starts_with("actual")),
            Some(i) => {
                if cells.get(i).is_some_and(|c| !c.is_empty()) {
                    return true;
                }
            }
        }
    }
    false
}

/// Monday of the ISO week holding `date` (YYYY-MM-DD), by simple day arithmetic.
pub fn monday_of(date: &str) -> Option<String> {
    let y: i64 = date.get(0..4)?.parse().ok()?;
    let m: i64 = date.get(5..7)?.parse().ok()?;
    let d: i64 = date.get(8..10)?.parse().ok()?;
    let days = days_from_civil(y, m, d);
    let wd = (days + 3).rem_euclid(7); // 0 = Monday
    Some(civil_from_days(days - wd))
}

pub fn add_days(date: &str, n: i64) -> Option<String> {
    let y: i64 = date.get(0..4)?.parse().ok()?;
    let m: i64 = date.get(5..7)?.parse().ok()?;
    let d: i64 = date.get(8..10)?.parse().ok()?;
    Some(civil_from_days(days_from_civil(y, m, d) + n))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> String {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

/// Overview for the Fitness page: the current program, this week's (or `week_of`'s) training notes, and the reference notes.
pub async fn overview(obs: &dyn NoteStore, today: &str, week_of: Option<&str>) -> Value {
    let anchor = week_of.unwrap_or(today);
    let mon = monday_of(anchor).unwrap_or_else(|| today.to_string());
    let sun = add_days(&mon, 6).unwrap_or_default();

    // the program: the health note with the latest `program_start` on or before the week's Sunday
    let mut program: Option<(String, String)> = None;
    if let Ok(files) = obs.list_files(Some(HEALTH)).await {
        for f in files.iter().filter(|f| f.ends_with(".md")) {
            let path = format!("{HEALTH}{f}");
            let Ok(text) = obs.read_file(&path).await else { continue };
            if let Some(start) = frontmatter_field(&text, "program_start") {
                if start <= sun.as_str() && program.as_ref().is_none_or(|(s, _)| start > s.as_str()) {
                    program = Some((start.to_string(), path));
                }
            }
        }
    }

    let mut notes: Vec<Value> = Vec::new();
    if let Ok(files) = obs.list_files(Some(TRAINING)).await {
        let mut names: Vec<&String> = files.iter().filter(|f| f.ends_with(".md") && date_of(f).is_some_and(|d| d >= mon.as_str() && d <= sun.as_str())).collect();
        names.sort();
        for f in names {
            let path = format!("{TRAINING}{f}");
            let text = obs.read_file(&path).await.unwrap_or_default();
            let title = f.trim_end_matches(".md").splitn(2, " — ").nth(1).unwrap_or(f).trim_end_matches(" Day").to_string();
            notes.push(json!({ "path": path, "date": date_of(f), "title": title, "logged": logged(&text) }));
        }
    }
    let exists = |p: &str| {
        let p = p.to_string();
        async move { obs.read_file(&p).await.is_ok() }
    };
    json!({
        "today": today, "monday": mon, "sunday": sun,
        "program": program.map(|(start, path)| json!({ "path": path, "start": start })),
        "notes": notes,
        "refs": { "method": METHOD, "prs": PRS, "flags": FLAGS, "prs_exists": exists(PRS).await, "flags_exists": exists(FLAGS).await },
    })
}

pub const PRS_TEMPLATE: &str = "---\ntags: [reference, health, training]\n---\n\n# Personal Records\n\nBest efforts, newest first within each lift. Kept by Loki's Fitness page and by hand.\n\n| Lift / Event | Best | Date | Session | Notes |\n| --- | --- | --- | --- | --- |\n\nLinked: [[Workout Program Structure]]\n";

pub const FLAGS_TEMPLATE: &str = "---\ntags: [reference, health, training]\n---\n\n# Training Flags\n\nBody flags that shape every session. Loki's Fitness page edits this table; new training notes should read it for their Body status line.\n\n| Area | Status | Rule | Updated |\n| --- | --- | --- | --- |\n| Back (spine arthritis) | active | Hex bar over conventional, goblet/box squat, no spinal flexion; stop on sharp or radiating pain | 2026-12-14 |\n| Right shoulder | active | Landmine press instead of overhead; face pulls and band pull-aparts every session; strict pull-ups only | 2026-12-14 |\n| Left knee | watch | Drop lunges or step-overs to bodyweight if it flares | 2026-12-14 |\n| Shins | watch | Regular shoes only; check after back-to-back run days | 2026-12-14 |\n| Grip | watch | Farmer carry set-downs are the limiter; note where the grip gives out | 2026-12-14 |\n\nLinked: [[Workout Program Structure]] · [[Spine Health — Arthritis Management]]\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert!(writable("15 - Training/2026-12-15 — Strength A Day.md"));
        assert!(!writable("15 - Training/Training Archive/2026-11-01 — X Day.md"));
        assert!(!writable("15 - Training/AGENTS.md"));
        assert!(writable(PRS) && writable(FLAGS));
        assert!(!writable("80 - Reference/Health/Capacity Build — Dec 2026-Jan 2027.md"));
        assert!(readable("80 - Reference/Health/Capacity Build — Dec 2026-Jan 2027.md"));
        assert!(!readable("15 - Training/../10 - Daily/x.md"));
        assert!(!readable("10 - Daily/2026-12-15.md"));
    }

    #[test]
    fn weeks() {
        assert_eq!(monday_of("2026-12-15").as_deref(), Some("2026-12-14"));
        assert_eq!(monday_of("2026-12-20").as_deref(), Some("2026-12-14"));
        assert_eq!(monday_of("2026-12-21").as_deref(), Some("2026-12-21"));
        assert_eq!(add_days("2026-12-28", 6).as_deref(), Some("2027-01-03"));
    }

    #[test]
    fn logged_detection() {
        assert!(!logged("## Session Assessment\n**Completed:**\n\n| Set | Goal Reps | Actual Reps |\n| --- | --- | --- |\n| 1 | 5 | |\n"));
        assert!(logged("| Set | Goal Reps | Actual Reps |\n| --- | --- | --- |\n| 1 | 5 | 5 |\n"));
        assert!(logged("**Completed:** yes, all sets\n"));
        assert!(!logged("**Completed:** *(fill in)*\n"));
    }
}

// ---- HTTP routes (moved from server.rs; merged into the authenticated /api/v1 router) ----

use crate::core::Core;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use std::collections::HashMap;
use std::sync::Arc;

/// This feature's routes.
pub fn routes() -> Router<Arc<Core>> {
    Router::new().route("/api/v1/fitness", get(v1_fitness)).route("/api/v1/fitness/note", get(v1_fitness_note).post(v1_fitness_save))
}

/// `GET /api/v1/fitness?week=YYYY-MM-DD` — the program, that week's training notes, and the reference notes.
async fn v1_fitness(State(core): State<Arc<Core>>, Query(q): Query<HashMap<String, String>>) -> Json<serde_json::Value> {
    let today = crate::needs_you::clock().date;
    Json(crate::fitness::overview(&*core.obsidian, &today, q.get("week").map(String::as_str)).await)
}

/// `GET /api/v1/fitness/note?path=` — a training or health-reference note. The PRs and flags notes come back as
/// their starting templates (with `exists: false`) until the first save creates them.
async fn v1_fitness_note(State(core): State<Arc<Core>>, Query(q): Query<HashMap<String, String>>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let path = q.get("path").cloned().unwrap_or_default();
    if !crate::fitness::readable(&path) {
        return Err((StatusCode::BAD_REQUEST, "not a training or health note".into()));
    }
    match core.obsidian.read_file(&path).await {
        Ok(content) => Ok(Json(serde_json::json!({ "path": path, "content": content, "exists": true }))),
        Err(_) if path == crate::fitness::PRS => Ok(Json(serde_json::json!({ "path": path, "content": crate::fitness::PRS_TEMPLATE, "exists": false }))),
        Err(_) if path == crate::fitness::FLAGS => Ok(Json(serde_json::json!({ "path": path, "content": crate::fitness::FLAGS_TEMPLATE, "exists": false }))),
        Err(e) => Err((StatusCode::NOT_FOUND, e.to_string())),
    }
}

#[derive(serde::Deserialize)]
struct FitnessSave {
    path: String,
    content: String,
    /// the note as it was when opened; "" when creating the PRs or flags note
    base: String,
}

/// `POST /api/v1/fitness/note` — saves a training note (or the PRs / flags note) if it hasn't changed since it was opened.
async fn v1_fitness_save(State(core): State<Arc<Core>>, Json(r): Json<FitnessSave>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if !crate::fitness::writable(&r.path) {
        return Err((StatusCode::BAD_REQUEST, "Loki only saves training notes, Personal Records and Training Flags here".into()));
    }
    let cur = core.obsidian.read_file(&r.path).await.ok();
    match &cur {
        Some(c) if *c != r.base => return Err((StatusCode::CONFLICT, "This note changed in Obsidian since you opened it. Reopen it to see the latest, then enter again.".into())),
        None if !r.base.is_empty() => return Err((StatusCode::CONFLICT, "This note was moved or deleted in Obsidian since you opened it.".into())),
        None if r.path != crate::fitness::PRS && r.path != crate::fitness::FLAGS => return Err((StatusCode::NOT_FOUND, "Loki doesn't create training notes from here yet; ask Loki to prep the session.".into())),
        _ => {}
    }
    crate::backlog_edit::rewrite_ok(cur.as_deref().unwrap_or(""), &r.content).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    core.obsidian.put_content(&r.path, &r.content).await.map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(serde_json::json!({ "message": "Saved to the note.", "content": r.content })))
}

