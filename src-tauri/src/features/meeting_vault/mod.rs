//! Meeting assistant → vault. The meeting worker (Mimir) keeps each meeting's notes, questions and transcript in its
//! own database and offers them as a markdown export. This writes that export into the vault's transcripts folder as a
//! note with front matter, next to the transcripts Recordings write. Each meeting has one fixed note path, so saving
//! again (for example after the final notes settle) updates the same note instead of making a copy.

use serde_json::Value;

/// The vault path for a meeting: `<folder>/YYYY-MM-DD - <title> (HHMM).md`. The start time keeps meetings that share
/// a title (every untitled one is "Meeting MM/DD/YYYY") apart, and stays the same each time the meeting is saved.
pub fn note_path(folder: &str, session: &Value, export_md: &str) -> String {
    let (date, time) = started_local(export_md);
    let title = crate::recordings::clean_title(session["title"].as_str().unwrap_or("Meeting"));
    let title = if title.is_empty() { "Meeting".to_string() } else { title };
    format!("{folder}/{date} - {title} ({}).md", time.replace(':', ""))
}

/// The local start date and time from the export's "Started YYYY-MM-DD HH:MM" line, which the worker writes in the
/// server's local time. Without it the note is still saved, under "undated".
pub fn started_local(export_md: &str) -> (String, String) {
    export_md
        .lines()
        .take(5)
        .find_map(|l| {
            let rest = l.strip_prefix("Started ")?;
            let (d, t) = (rest.get(..10)?, rest.get(11..16)?);
            let ok = d.len() == 10 && d.as_bytes()[4] == b'-' && t.as_bytes()[2] == b':';
            ok.then(|| (d.to_string(), t.to_string()))
        })
        .unwrap_or_else(|| ("undated".to_string(), "0000".to_string()))
}

/// The note: front matter, then the worker's export unchanged (its first heading becomes the note's heading).
pub fn meeting_note(session: &Value, export_md: &str) -> String {
    let started = session["started"].as_f64().unwrap_or(0.0);
    let (date, time) = started_local(export_md);
    let ended = session["ended"].as_f64();
    let duration = ended.map(|e| {
        let m = ((e - started).max(0.0) / 60.0).round() as u64;
        format!("{}:{:02}", m / 60, m % 60)
    });
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut fm = vec![
        "---".to_string(),
        "tags:".into(),
        "  - transcript".into(),
        "  - meeting".into(),
        format!("date: {date}"),
        format!("recorded: {date}T{time}"),
    ];
    if let Some(d) = duration {
        fm.push(format!("duration: \"{d}\""));
    }
    fm.push(format!("pack: \"{}\"", q(session["pack_name"].as_str().unwrap_or(""))));
    fm.push(format!("meeting_id: {}", session["id"].as_i64().unwrap_or(0)));
    fm.push(format!("status: {}", if ended.is_some() { "final" } else { "in progress" }));
    fm.push("source: loki-meeting".into());
    fm.push("---".into());
    format!("{}\n\n{}\n", fm.join("\n"), export_md.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(ended: Option<f64>) -> Value {
        // 2026-12-18 14:01:33 UTC
        json!({ "id": 5, "title": "Meeting 12/18/2026", "started": 1797602493.0, "ended": ended, "pack_name": "General \"meeting\"" })
    }

    const EXPORT: &str = "# Meeting 12/18/2026\nStarted 2026-12-18 09:01 · pack: General\n\n## Notes\n\n**Now:** x\n";

    #[test]
    fn path_is_stable_and_safe_for_untitled_meetings() {
        let p = note_path("71 - Transcripts", &session(None), EXPORT);
        assert_eq!(p, "71 - Transcripts/2026-12-18 - Meeting 12 18 2026 (0901).md");
        assert_eq!(p, note_path("71 - Transcripts", &session(Some(1797606093.0)), EXPORT), "saving again after Stop keeps the same note");
    }

    #[test]
    fn empty_title_and_missing_start_fall_back() {
        let s = json!({ "id": 1, "title": "///", "started": 1797602493.0 });
        assert_eq!(note_path("T", &s, "# x\nno start line"), "T/undated - Meeting (0000).md");
    }

    #[test]
    fn note_has_front_matter_and_the_export() {
        let n = meeting_note(&session(Some(1797602493.0 + 3600.0)), EXPORT);
        assert!(n.starts_with("---\ntags:\n  - transcript\n  - meeting\n"));
        assert!(n.contains("date: 2026-12-18\nrecorded: 2026-12-18T09:01\n"));
        assert!(n.contains("duration: \"1:00\""));
        assert!(n.contains("status: final"));
        assert!(n.contains("meeting_id: 5"));
        assert!(n.contains("pack: \"General \\\"meeting\\\"\""), "quotes in the pack name are escaped");
        assert!(n.contains("\n---\n\n# Meeting 12/18/2026\n"));
        assert!(n.contains("## Notes"));
    }

    #[test]
    fn a_live_meeting_is_marked_in_progress() {
        let n = meeting_note(&session(None), "# M");
        assert!(n.contains("status: in progress"));
        assert!(!n.contains("duration:"));
    }
}
pub mod routes;
