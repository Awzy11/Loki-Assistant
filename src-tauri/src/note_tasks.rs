//! Ticking a task in a daily or sprint note from Loki. Exactly one checkbox line changes (and optionally gets a short
//! dated comment on the end); every other line is left as it was, and the edit is refused if that isn't true.

use crate::needs_you::clean_md;

/// Notes Loki may tick tasks in: today's and past daily notes, and sprint notes.
pub fn allowed_path(p: &str) -> bool {
    (p.starts_with("10 - Daily/") || p.starts_with("20 - Weeks/")) && p.ends_with(".md") && !p.contains("..") && p.matches('/').count() == 1
}

/// Comparable form of a task's text: markdown cleaned, lowercase, and no whitespace at all (cards show "School : 2303" for
/// "School *(MIT 1)*: 2303").
fn norm(s: &str) -> String {
    clean_md(s).trim_end_matches('…').chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

/// `(done, text after the checkbox)` for a task line, or `None`.
fn parse(line: &str) -> Option<(bool, &str)> {
    let t = line.trim_start();
    if let Some(r) = t.strip_prefix("- [ ] ") {
        Some((false, r))
    } else {
        t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")).map(|r| (true, r))
    }
}

/// A comment as it is written on the line: one line, no markdown that would break the task, short.
pub fn clean_comment(c: &str) -> String {
    c.replace(['\n', '\r', '*', '`'], " ").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

/// Sets, clears or leaves a task's checkbox (`done`: `Some(true)` tick, `Some(false)` reopen, `None` comment only) and adds
/// `comment` (dated `stamp`, e.g. "10/27") to the end of the line. `text` is the task as shown (markdown cleaned).
/// `section` narrows the match when the same text appears under more than one heading.
pub fn mark(note: &str, text: &str, section: &str, done: Option<bool>, comment: &str, stamp: &str) -> Result<(String, String), String> {
    let want = norm(text);
    if want.is_empty() {
        return Err("no task text".into());
    }
    let mut sec = String::new();
    let mut in_tasks = false;
    let mut hits: Vec<usize> = Vec::new();
    let lines: Vec<&str> = note.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if let Some(h) = l.strip_prefix("## ") {
            // only the task areas: a daily note's Tasks, a sprint note's Sprint Backlog
            in_tasks = h.trim().starts_with("Tasks") || h.trim().starts_with("Sprint Backlog");
            sec.clear();
        }
        if let Some(h) = l.strip_prefix("### ") {
            sec = h.trim().to_string();
        }
        if !in_tasks {
            continue;
        }
        if let Some((_, rest)) = parse(l) {
            let have = norm(rest);
            // the text shown on a card may be shortened, so a prefix of the line also matches
            if have == want || (want.chars().count() >= 10 && have.starts_with(&want)) {
                if section.is_empty() || sec.eq_ignore_ascii_case(section) {
                    hits.push(i);
                }
            }
        }
    }
    let at = match hits.as_slice() {
        [one] => *one,
        [] => return Err("couldn't find that task in the note (it may have been edited or moved)".into()),
        _ => return Err("that task appears more than once in the note, so I won't guess which to change".into()),
    };
    let line = lines[at];
    let (was_done, _) = parse(line).unwrap();
    let mut new = line.to_string();
    match done {
        Some(true) if !was_done => new = new.replacen("- [ ] ", "- [x] ", 1),
        Some(false) if was_done => new = new.replacen("- [x] ", "- [ ] ", 1).replacen("- [X] ", "- [ ] ", 1),
        _ => {}
    }
    let c = clean_comment(comment);
    if !c.is_empty() {
        new = format!("{} *({stamp}: {c})*", new.trim_end());
    }
    if new == line {
        return Ok((note.to_string(), line.to_string()));
    }
    let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    out[at] = new.clone();
    let mut text_out = out.join("\n");
    if note.ends_with('\n') {
        text_out.push('\n');
    }
    // safety: only that one line may differ
    let changed = note.lines().zip(text_out.lines()).filter(|(a, b)| a != b).count();
    if changed != 1 || note.lines().count() != text_out.lines().count() {
        return Err("stopped: the edit would have changed more than one line. Nothing was written.".into());
    }
    Ok((text_out, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# 2026-10-27\n\n## Tasks\n\n### School\n- [ ] School *(MIT 1)*: 2303 · 2304\n- [x] Read the brief\n\n### Home\n- [ ] Evening reset + Endel\n- [ ] Read the brief\n\n## Captures\n- [ ] not a task\n";

    #[test]
    fn ticks_exactly_one_line_and_keeps_the_rest() {
        let (n, line) = mark(NOTE, "School : 2303 · 2304", "", Some(true), "", "10/27").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(line, "- [x] School *(MIT 1)*: 2303 · 2304");
        assert_eq!(NOTE.lines().zip(n.lines()).filter(|(a, b)| a != b).count(), 1);
        assert!(n.ends_with('\n'));
    }

    #[test]
    fn adds_a_dated_comment_and_can_reopen() {
        let (n, line) = mark(NOTE, "Evening reset + Endel", "", Some(true), "did it *early* after dinner\nwith Alex", "10/27").unwrap();
        assert_eq!(line, "- [x] Evening reset + Endel *(10/27: did it early after dinner with Alex)*");
        let (back, l2) = mark(&n, "Evening reset + Endel (10/27: did it early after dinner with Alex)", "", Some(false), "", "10/27").unwrap();
        assert!(l2.starts_with("- [ ] Evening reset + Endel"));
        assert!(back.contains("- [ ] Evening reset + Endel"));
        let (c, l3) = mark(NOTE, "Evening reset + Endel", "", None, "pushed to tomorrow", "10/27").unwrap();
        assert!(l3.starts_with("- [ ] Evening reset + Endel *(10/27: pushed to tomorrow)*") && c.contains("pushed to tomorrow"));
    }

    #[test]
    fn refuses_to_guess() {
        assert!(mark(NOTE, "Read the brief", "", Some(true), "", "x").unwrap_err().contains("more than once"));
        let (_, l) = mark(NOTE, "Read the brief", "Home", Some(true), "", "x").unwrap();
        assert_eq!(l, "- [x] Read the brief");
        assert!(mark(NOTE, "something that isn't there", "", Some(true), "", "x").is_err());
        assert!(mark(NOTE, "not a task", "", Some(true), "", "x").is_err(), "checkboxes outside the Tasks area are never touched");
        assert!(mark(NOTE, "", "", Some(true), "", "x").is_err());
    }

    #[test]
    fn only_daily_and_sprint_notes_are_allowed() {
        assert!(allowed_path("10 - Daily/2026-10-27.md") && allowed_path("20 - Weeks/2026-W44.md"));
        for bad in ["30 - Backlog/Home/x.md", "10 - Daily/../AGENTS.md", "10 - Daily/sub/x.md", "10 - Daily/x.txt", "AI Infrastructure/bod.md"] {
            assert!(!allowed_path(bad), "{bad}");
        }
    }
}
