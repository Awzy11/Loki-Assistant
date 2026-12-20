//! The journal: date, time, setting and your words, saved exactly as written. A button can ask the local model for note ideas and
//! found wants; nothing from it is filed unless you tick it.

use super::*;
use crate::routine_forms::{join, one_line, set_property};
use regex::Regex;
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Entry {
    date: String,
    time: String,
    setting: String,
    text: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Idea {
    title: String,
    idea: String,
    want: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Filing {
    source: String,
    text: String,
    notes: Vec<Idea>,
    wants: Vec<Idea>,
}

/// `YYYY-MM-DD HHMM - setting.md`
pub fn name(date: &str, time: &str, setting: &str) -> Result<String, String> {
    if !crate::extract::is_date(date) {
        return Err("date must be YYYY-MM-DD".into());
    }
    if !Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").unwrap().is_match(time) {
        return Err("time must be HH:MM (24-hour)".into());
    }
    let slug: String = setting.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join("-").chars().take(60).collect();
    let slug = if slug.is_empty() { "entry".to_string() } else { slug };
    Ok(format!("{date} {} - {slug}.md", time.replace(':', "")))
}

pub fn note(date: &str, time: &str, setting: &str, text: &str) -> String {
    let s = one_line(setting).replace('"', "'");
    format!("---\ndate: {date}\ntime: \"{time}\"\nsetting: \"{s}\"\ntags: [journal]\n---\n\n{}\n", text.replace("\r\n", "\n").trim_end())
}

/// A new permanent-note stub from one ticked idea.
fn stub(source: &str, today: &str, title: &str, seed: &str) -> String {
    format!("---\ntags: [permanent-note, stub]\nsource: \"[[{source}]]\"\ncreated: {today}\n---\n\n# {title}\n\n{seed}\n\n---\n\n*Stub: develop further.*\n")
}

/// Adds ticked wants to the end of the Found Wants note, leaving what is there.
pub fn add_wants(old: &str, source: &str, today: &str, wants: &[(String, String)]) -> Result<String, String> {
    let mut out = old.trim_end().to_string();
    for (title, want) in wants {
        if old.lines().any(|l| l.trim().eq_ignore_ascii_case(&format!("## {title}"))) {
            continue;
        }
        out.push_str(&format!("\n\n## {title}\n\nSurfaced: [[{source}]]\n\n{want}"));
    }
    let mut lines: Vec<String> = out.lines().map(String::from).collect();
    if lines.first().map(String::as_str) == Some("---") {
        set_property(&mut lines, "updated", today);
    }
    let new = join(lines);
    let kept = old.lines().filter(|l| !l.starts_with("updated:")).all(|l| new.contains(l));
    if !kept {
        return Err("stopped: the edit would have changed existing lines. Nothing was written.".into());
    }
    Ok(new)
}

impl Core {
    pub(crate) async fn journal_form(&self) -> Result<Value, String> {
        let dir = crate::profile::get().vault.journal.clone();
        let mut recent = self.list_notes(&dir).await?;
        recent.sort();
        recent.reverse();
        recent.truncate(5);
        Ok(json!({ "date": today(), "time": crate::conversation_log::date_format("%H:%M").unwrap_or_default(), "folder": dir, "recent": recent }))
    }

    pub(crate) async fn journal_post(&self, action: &str, body: Value) -> Result<Value, String> {
        let profile = crate::profile::get();
        match action {
            "save" => {
                let e: Entry = serde_json::from_value(body).map_err(|e| e.to_string())?;
                if e.text.trim().is_empty() {
                    return Err("write something first".into());
                }
                let base = name(&e.date, &e.time, &e.setting)?;
                let mut path = format!("{}/{base}", profile.vault.journal);
                let mut n = 2;
                while self.read_if_there(&path).await?.is_some() {
                    if n > 20 {
                        return Err("there are already many entries with that date, time and setting".into());
                    }
                    path = format!("{}/{} {n}.md", profile.vault.journal, base.trim_end_matches(".md"));
                    n += 1;
                }
                self.create_new(&path, &note(&e.date, &e.time, &e.setting, &e.text)).await?;
                Ok(json!({ "done": [format!("Saved {path}")], "path": path }))
            }
            "ideas" => {
                let f: Filing = serde_json::from_value(body).map_err(|e| e.to_string())?;
                if f.text.trim().is_empty() {
                    return Err("there is no entry to read".into());
                }
                let reply = self.ask_local("journal_ideas", &f.text.chars().take(16000).collect::<String>(), 120).await?;
                let v = json_reply(&reply).ok_or("the model didn't answer in the expected shape; try again")?;
                Ok(json!({ "notes": v.get("notes").cloned().unwrap_or_else(|| json!([])), "wants": v.get("wants").cloned().unwrap_or_else(|| json!([])) }))
            }
            "file" => {
                let f: Filing = serde_json::from_value(body).map_err(|e| e.to_string())?;
                if !safe_note(&f.source) || !f.source.starts_with(&format!("{}/", profile.vault.journal)) {
                    return Err("save the entry first".into());
                }
                let source = f.source.trim_end_matches(".md").to_string();
                let today = today();
                let mut done = Vec::new();
                for i in f.notes.iter().take(8) {
                    let title = file_name(&i.title);
                    if title.is_empty() {
                        continue;
                    }
                    let path = format!("{}/{title}.md", profile.vault.notes);
                    match self.create_new(&path, &stub(&source, &today, &title, &one_line(&i.idea))).await {
                        Ok(()) => done.push(format!("Created {path}")),
                        Err(e) => done.push(format!("Skipped: {e}")),
                    }
                }
                let wants: Vec<(String, String)> = f.wants.iter().take(6).map(|w| (one_line(&w.title), one_line(&w.want))).filter(|(t, _)| !t.is_empty()).collect();
                if !wants.is_empty() {
                    let path = profile.values_path();
                    let old = self.read_required(&path).await?;
                    let new = add_wants(&old, &source, &today, &wants)?;
                    if new != old {
                        self.write_checked(&path, &new).await?;
                        done.push(format!("Added to {path}"));
                    }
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

    #[test]
    fn the_entry_is_saved_as_written() {
        assert_eq!(name("2026-03-28", "08:30", "Morning coffee!").unwrap(), "2026-03-28 0830 - morning-coffee.md");
        assert_eq!(name("2026-03-28", "23:59", "  ").unwrap(), "2026-03-28 2359 - entry.md");
        assert!(name("28 March", "08:30", "x").is_err() && name("2026-03-28", "830", "x").is_err());
        let n = note("2026-03-28", "08:30", "the \"porch\"", "teh typo stays.\n\n  indented too\n");
        assert!(n.contains("setting: \"the 'porch'\"") && n.ends_with("\nteh typo stays.\n\n  indented too\n"));
    }

    #[test]
    fn wants_are_appended_and_nothing_else_changes() {
        let old = "---\nupdated: 2026-01-01\n---\n# Found Wants\n\n## Quiet mornings\n\nOld text.\n";
        let new = add_wants(old, "95 - Journal/x", "2026-11-30", &[("Quiet mornings".into(), "dup".into()), ("Making things".into(), "I like building.".into())]).unwrap();
        assert!(new.contains("updated: 2026-11-30") && new.contains("## Making things\n\nSurfaced: [[95 - Journal/x]]\n\nI like building."));
        assert_eq!(new.matches("## Quiet mornings").count(), 1);
        assert!(new.contains("Old text."));
    }
}
