//! The monthly check-in and the quarterly review as forms. Recent notes are shown beside the questions, the note is written from
//! your template, and the north-star notes only change in the sections you edited.

use super::*;
use crate::routine_forms::{self as rf, join, one_line, section, set_property};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const DOMAINS: [&str; 4] = ["School", "Home", "Physical Fitness", "Projects"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub name: String,
    /// Domain status, or "5-year still true?".
    pub a: String,
    /// Note, what shipped, or "10-year still true?".
    pub b: String,
    /// "Still matches?" or notes.
    pub c: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    pub heading: String,
    pub text: String,
    /// What it said when the form was opened: a section is only written if you changed it.
    pub was: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Review {
    pub period: String,
    pub domains: Vec<Row>,
    pub vision: Vec<Row>,
    pub changed: String,
    pub flagged: String,
    pub priorities_changed: String,
    pub vision_changed: String,
    pub north_star: Vec<Row>,
    pub priorities: Vec<Section>,
    pub long_term: Vec<Section>,
}

/// `## ` sections of a note: (heading line, body).
pub fn sections(note: &str) -> Vec<Section> {
    let lines: Vec<String> = note.lines().map(String::from).collect();
    lines
        .iter()
        .filter(|l| l.starts_with("## "))
        .map(|h| {
            let text = section_text(note, h);
            Section { heading: h.clone(), was: text.clone(), text }
        })
        .collect()
}

/// Replaces only the sections that were edited. A section that changed on disk since the form opened is refused.
pub fn apply_sections(note: &str, edits: &[Section]) -> Result<(String, usize), String> {
    let mut l: Vec<String> = note.lines().map(String::from).collect();
    let norm = |s: &str| s.replace("\r\n", "\n").trim().to_string();
    let mut n = 0;
    for e in edits.iter().filter(|e| norm(&e.text) != norm(&e.was) && !norm(&e.text).is_empty()) {
        if norm(&section_text(&join(l.clone()), &e.heading)) != norm(&e.was) {
            return Err(format!("\"{}\" changed since the form opened. Reload the form and redo that edit.", e.heading));
        }
        if e.text.lines().any(|x| x.starts_with("## ") || x.starts_with("# ")) {
            return Err(format!("\"{}\" can't contain another top-level heading", e.heading));
        }
        set_section(&mut l, &e.heading, &norm(&e.text))?;
        n += 1;
    }
    let out = join(l);
    let headings = |t: &str| t.lines().filter(|x| x.starts_with("## ")).map(String::from).collect::<Vec<_>>();
    if headings(note) != headings(&out) {
        return Err("stopped: the edit would have changed the note's headings. Nothing was written.".into());
    }
    Ok((out, n))
}

fn cell(s: &str) -> String {
    one_line(s).replace('|', "\\|")
}

/// Fills the table rows of a section: `| School | status | note |`. Blank rows are left as they are.
fn fill_table(lines: &mut [String], heading: &str, rows: &[Row], columns: usize) -> Result<(), String> {
    let (a, b) = section(lines, heading).ok_or_else(|| format!("the template has no \"{heading}\" section"))?;
    for r in rows.iter().filter(|r| !(r.a.is_empty() && r.b.trim().is_empty() && r.c.trim().is_empty())) {
        if let Some(i) = (a..b).find(|&i| lines[i].starts_with(&format!("| {} |", r.name))) {
            let values: Vec<String> = [&r.a, &r.b, &r.c].iter().take(columns).map(|v| cell(v)).collect();
            lines[i] = format!("| {} | {} |", r.name, values.join(" | "));
        }
    }
    Ok(())
}

/// The review note: the template (or the note already there) with your answers in place.
pub fn review_note(base: &str, quarterly: bool, r: &Review) -> Result<String, String> {
    let token = if quarterly { "YYYY-QN" } else { "YYYY-MM" };
    let text = base.replace(token, &r.period);
    let mut l: Vec<String> = text.lines().map(String::from).collect();
    set_property(&mut l, "period", &r.period);
    // Only answers that differ from what the note already says are written, so saving again changes nothing.
    let now = answers(&text, quarterly);
    let rows_now = |key: &str| -> Vec<Row> { serde_json::from_value(now[key].clone()).unwrap_or_default() };
    let fresh = |new: &[Row], key: &str, columns: usize| -> Vec<Row> {
        let have = rows_now(key);
        let same = |a: &str, b: &str| one_line(a) == one_line(b);
        new.iter().filter(|r| !have.iter().any(|h| h.name == r.name && same(&h.a, &r.a) && (columns < 2 || same(&h.b, &r.b)) && (columns < 3 || same(&h.c, &r.c)))).cloned().collect()
    };
    let changed_text = |new: &str, key: &str| if now[key].as_str().unwrap_or_default().trim() == new.trim() { String::new() } else { new.to_string() };
    let keep_linked = |l: &mut Vec<String>, heading: &str, value: &str| -> Result<(), String> {
        if value.trim().is_empty() {
            return Ok(());
        }
        let (a, b) = section(l, heading).ok_or_else(|| format!("the template has no \"{heading}\" section"))?;
        let end = (a..b).find(|&i| l[i].starts_with("Linked:")).unwrap_or(b);
        let mut new: Vec<String> = value.trim().lines().map(String::from).collect();
        new.push(String::new());
        l.splice(a..end, new);
        Ok(())
    };
    if quarterly {
        fill_table(&mut l, "## Domain Deep Reset", &fresh(&r.domains, "domains", 3), 3)?;
        fill_table(&mut l, "## Check Against Long-Term Vision", &fresh(&r.vision, "vision", 3), 3)?;
        keep_linked(&mut l, "## Current Priorities.md — What Changed", &changed_text(&r.priorities_changed, "priorities_changed"))?;
        keep_linked(&mut l, "## Long-Term Vision.md — What Changed", &changed_text(&r.vision_changed, "vision_changed"))?;
        let (a, b) = section(&l, "## Next Quarter's North Star").ok_or("the template has no North Star section")?;
        for n in fresh(&r.north_star, "north_star", 1).iter().filter(|n| !n.a.trim().is_empty()) {
            if let Some(i) = (a..b).find(|&i| l[i].starts_with(&format!("- **{}:**", n.name))) {
                l[i] = format!("- **{}:** {}", n.name, one_line(&n.a));
            }
        }
    } else {
        fill_table(&mut l, "## Status by Domain", &fresh(&r.domains, "domains", 2), 2)?;
        keep_linked(&mut l, "## What changed this month", &changed_text(&r.changed, "changed"))?;
        keep_linked(&mut l, "## Flagged for next Quarterly Review", &changed_text(&r.flagged, "flagged"))?;
    }
    Ok(join(l))
}

/// What the answers already in a review note are.
fn answers(note: &str, quarterly: bool) -> Value {
    let rows = |heading: &str| -> Vec<Row> {
        section_text(note, heading)
            .lines()
            .filter(|l| l.starts_with('|') && !l.starts_with("|---"))
            .skip(1)
            .map(|l| {
                let c: Vec<String> = crate::routine_forms::split_row(l).iter().map(|s| s.trim().replace("\\|", "|")).collect();
                let g = |i: usize| c.get(i).cloned().unwrap_or_default();
                Row { name: g(0), a: g(1), b: g(2), c: g(3) }
            })
            .collect()
    };
    let text = |h: &str| section_text(note, h).lines().filter(|l| !l.starts_with("Linked:")).collect::<Vec<_>>().join("\n").trim().to_string();
    let star: Vec<Row> = DOMAINS
        .iter()
        .map(|d| {
            let mark = format!("- **{d}:**");
            Row { name: d.to_string(), a: note.lines().find(|l| l.starts_with(&mark)).map(|l| l[mark.len()..].trim().to_string()).unwrap_or_default(), ..Default::default() }
        })
        .collect();
    if quarterly {
        json!({ "domains": rows("## Domain Deep Reset"), "vision": rows("## Check Against Long-Term Vision"), "priorities_changed": text("## Current Priorities.md — What Changed"), "vision_changed": text("## Long-Term Vision.md — What Changed"), "north_star": star })
    } else {
        json!({ "domains": rows("## Status by Domain"), "changed": text("## What changed this month"), "flagged": text("## Flagged for next Quarterly Review") })
    }
}

fn check_period(period: &str, quarterly: bool) -> Result<(), String> {
    let re = if quarterly { r"^20\d\d-Q[1-4]$" } else { r"^20\d\d-(0[1-9]|1[0-2])$" };
    Regex::new(re).unwrap().is_match(period).then_some(()).ok_or_else(|| format!("the period must look like {}", if quarterly { "2026-Q4" } else { "2026-11" }))
}

pub fn quarter_of(date: &str) -> String {
    let m: u32 = date.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    format!("{}-Q{}", date.get(..4).unwrap_or_default(), (m + 2) / 3)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SuggestRequest {
    period: String,
}

impl Core {
    /// What happened lately, from the weekly sprint notes (live and archived), newest first.
    async fn recent_weeks(&self, n: usize) -> Result<Vec<Value>, String> {
        let p = crate::profile::get();
        let mut out = Vec::new();
        for k in 0..(n as i64 + 2) {
            if out.len() >= n {
                break;
            }
            let week = week_of(&shift(&today(), &format!("-{k} week")));
            let mut note = self.read_if_there(&format!("{}/Weekly/{week}/{week}.md", p.vault.archive)).await?;
            if note.is_none() {
                note = self.read_if_there(&p.week_path(&week)).await?;
            }
            let Some(t) = note else { continue };
            let f = |h: &str, l: &str| {
                let v = rf::field(&t, h, l);
                if rf::placeholder(&v) { String::new() } else { v }
            };
            out.push(json!({ "week": week, "goal": section_text(&t, "## Sprint Goal").lines().next().unwrap_or_default(), "completed": f("## Sprint Review", "Completed"), "returned": f("## Sprint Review", "Returned to backlog"),
                "worked": f("## Sprint Retrospective", "What worked"), "didnt": f("## Sprint Retrospective", "What didn't") }));
        }
        Ok(out)
    }

    pub(crate) async fn review_form(&self, name: &str, q: &std::collections::HashMap<String, String>) -> Result<Value, String> {
        let quarterly = name == "boq";
        let p = crate::profile::get();
        let t = today();
        let period = q.get("period").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| if quarterly { quarter_of(&t) } else { t.get(..7).unwrap_or_default().to_string() });
        check_period(&period, quarterly)?;
        let (dir, template) = if quarterly { (p.vault.quarters.clone(), "Quarterly Review") } else { (p.vault.months.clone(), "Monthly Check-In") };
        let path = format!("{dir}/{period}.md");
        let existing = self.read_if_there(&path).await?;
        let template_path = format!("{}/{template}.md", p.vault.templates);
        let base = match &existing {
            Some(n) => n.clone(),
            None => self.read_required(&template_path).await?,
        };
        let priorities = self.read_if_there(&p.priorities_path()).await?.unwrap_or_default();
        let mut previous = self.list_notes(&dir).await?;
        previous.retain(|f| f.trim_end_matches(".md") < period.as_str());
        previous.sort();
        let mut earlier = Vec::new();
        for f in previous.iter().rev().take(if quarterly { 1 } else { 1 }) {
            earlier.push(json!({ "name": f.trim_end_matches(".md"), "text": self.read_if_there(&format!("{dir}/{f}")).await?.unwrap_or_default() }));
        }
        let mut out = json!({ "period": period, "path": path, "exists": existing.is_some(), "answers": answers(&base, quarterly), "domains": DOMAINS,
            "priorities": sections(&priorities), "weeks": self.recent_weeks(if quarterly { 8 } else { 4 }).await?, "previous": earlier });
        if quarterly {
            let vision = self.read_if_there(&p.long_term_vision_path()).await?.unwrap_or_default();
            let months = self.list_notes(&p.vault.months).await?;
            let mut recent = Vec::new();
            let mut sorted = months;
            sorted.sort();
            for f in sorted.iter().rev().take(3) {
                recent.push(json!({ "name": f.trim_end_matches(".md"), "text": self.read_if_there(&format!("{}/{f}", p.vault.months)).await?.unwrap_or_default() }));
            }
            out["vision"] = json!(sections(&vision));
            out["months"] = json!(recent);
        }
        Ok(out)
    }

    pub(crate) async fn review_post(&self, name: &str, action: &str, body: Value) -> Result<Value, String> {
        let quarterly = name == "boq";
        let p = crate::profile::get();
        match action {
            "suggest" => {
                let r: SuggestRequest = serde_json::from_value(body).map_err(|e| e.to_string())?;
                check_period(&r.period, quarterly)?;
                let priorities = self.read_if_there(&p.priorities_path()).await?.unwrap_or_default();
                let weeks = self.recent_weeks(4).await?;
                let input = format!("PERIOD: {}\n\nSTATED PRIORITIES:\n{}\n\nRECENT WEEKS:\n{}", r.period, priorities.chars().take(5000).collect::<String>(), serde_json::to_string_pretty(&weeks).unwrap_or_default().chars().take(6000).collect::<String>());
                let reply = self.ask_local("review_status", &input, 180).await?;
                json_reply(&reply).map(|v| json!({ "suggestions": v })).ok_or_else(|| "the model didn't answer in the expected shape; try again".to_string())
            }
            "apply" => {
                let r: Review = serde_json::from_value(body).map_err(|e| e.to_string())?;
                check_period(&r.period, quarterly)?;
                let (dir, template) = if quarterly { (p.vault.quarters.clone(), "Quarterly Review") } else { (p.vault.months.clone(), "Monthly Check-In") };
                let path = format!("{dir}/{}.md", r.period);
                // The north-star edits are checked first, so a conflict stops everything before any write.
                let mut stars = Vec::new();
                if quarterly {
                    for (file, edits) in [(p.priorities_path(), &r.priorities), (p.long_term_vision_path(), &r.long_term)] {
                        let old = self.read_required(&file).await?;
                        let (new, n) = apply_sections(&old, edits)?;
                        if n > 0 {
                            stars.push((file, new, n));
                        }
                    }
                }
                let existing = self.read_if_there(&path).await?;
                let base = match &existing {
                    Some(n) => n.clone(),
                    None => self.read_required(&format!("{}/{template}.md", p.vault.templates)).await?,
                };
                let note = review_note(&base, quarterly, &r)?;
                self.write_checked(&path, &note).await?;
                let mut done = vec![format!("{} {path}", if existing.is_some() { "Updated" } else { "Created" })];
                for (file, new, n) in stars {
                    self.write_checked(&file, &new).await?;
                    done.push(format!("Rewrote {n} section(s) of {file}"));
                }
                Ok(json!({ "done": done }))
            }
            _ => Err("unknown action".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONTH: &str = "---\ntags: [monthly-review]\nperiod: YYYY-MM\n---\n\n# Monthly Check-In — YYYY-MM\n\n## Status by Domain\n\n| Domain | Status | Note |\n|---|---|---|\n| School | | |\n| Home | | |\n\n**Status key:** x\n\n## What changed this month\n\n\n## Flagged for next Quarterly Review\n\n\nLinked: [[Current Priorities]]\n";

    #[test]
    fn the_monthly_note_is_filled_and_reads_back() {
        let r = Review { period: "2026-12".into(), domains: vec![Row { name: "School".into(), a: "✅ on track".into(), b: "papers | in".into(), ..Default::default() }, Row { name: "Home".into(), ..Default::default() }], changed: "PC-B began.".into(), flagged: "Projects".into(), ..Default::default() };
        let out = review_note(MONTH, false, &r).unwrap();
        assert!(out.contains("period: 2026-12") && out.contains("# Monthly Check-In — 2026-12") && out.contains("| School | ✅ on track | papers \\| in |") && out.contains("| Home | | |"));
        assert!(out.contains("## What changed this month\nPC-B began.\n\n## Flagged for next Quarterly Review\nProjects\n\nLinked: [[Current Priorities]]"), "{out}");
        let a = answers(&out, false);
        assert_eq!((a["changed"].as_str(), a["domains"][0]["b"].as_str()), (Some("PC-B began."), Some("papers | in")));
        assert_eq!(review_note(&out, false, &r).unwrap(), out);
        assert!(check_period("2026-12", false).is_ok() && check_period("2026-Q4", true).is_ok() && check_period("Dec", false).is_err());
        assert_eq!(quarter_of("2026-11-30"), "2026-Q4");
    }

    #[test]
    fn long_lines_survive_and_resaving_changes_nothing() {
        let long = "word ".repeat(600).trim().to_string();
        let t = format!("---\nperiod: 2026-Q4\n---\n\n## Domain Deep Reset\n\n| Domain | Status | Shipped | Matches |\n|---|---|---|---|\n| School |  |  |  |\n\n## Check Against Long-Term Vision\n\n## Current Priorities.md — What Changed\n\n\ntext here\n\n## Long-Term Vision.md — What Changed\n\n\n## Next Quarter's North Star\n- **School:** {long}\n");
        let a = answers(&t, true);
        let r = Review { period: "2026-Q4".into(), domains: serde_json::from_value(a["domains"].clone()).unwrap(), north_star: serde_json::from_value(a["north_star"].clone()).unwrap(), priorities_changed: "text here".into(), ..Default::default() };
        assert_eq!(review_note(&t, true, &r).unwrap(), t);
    }

    #[test]
    fn only_edited_sections_of_the_north_star_change() {
        let note = "# P\n\nintro\n\n## School\nold school\n\n---\n\n## Home\nold home\n";
        let mut s = sections(note);
        assert_eq!(s.iter().map(|x| x.heading.as_str()).collect::<Vec<_>>(), ["## School", "## Home"]);
        s[0].text = "new school".into();
        let (out, n) = apply_sections(note, &s).unwrap();
        assert_eq!(n, 1);
        assert!(out.contains("new school") && out.contains("old home") && out.contains("intro") && out.contains("---"));
        assert!(apply_sections(&out, &s).unwrap_err().contains("changed since"));
        let bad = vec![Section { heading: "## Home".into(), was: "old home".into(), text: "x\n## Sneaky".into() }];
        assert!(apply_sections(note, &bad).is_err());
        assert_eq!(apply_sections(note, &sections(note)).unwrap().1, 0);
    }
}
