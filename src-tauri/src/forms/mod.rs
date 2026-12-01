//! Routines as forms. You fill the fields, code reads and writes the vault, and a local model is only called for the few things
//! that need judgment, using the editable prompts in `prompts`. Anything that moves or deletes a note is listed first and only
//! happens for the items you approve.

pub mod csc;
pub mod journal;
pub mod prompts;
pub mod review;
pub mod triage;
pub mod week;

use crate::core::Core;
use crate::providers::Message;
use serde_json::Value;
use std::collections::HashMap;

pub fn today() -> String {
    crate::conversation_log::date_format("%Y-%m-%d").unwrap_or_default()
}

pub fn fmt_date(date: &str, fmt: &str) -> String {
    crate::conversation_log::date_format_for(date, fmt).unwrap_or_default()
}

/// `date` moved by a `date -d` step such as `+3 day` or `-1 week`.
pub fn shift(date: &str, step: &str) -> String {
    fmt_date(&format!("{date} {step}"), "%Y-%m-%d")
}

/// The ISO week a date falls in (`2026-W49`).
pub fn week_of(date: &str) -> String {
    fmt_date(date, "%G-W%V")
}

/// The Monday of the week a date falls in.
pub fn monday_of(date: &str) -> String {
    let n: i64 = fmt_date(date, "%u").parse().unwrap_or(1);
    shift(date, &format!("-{} day", n - 1))
}

/// A name that is safe as a vault file name.
pub fn file_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if "\\/:*?\"<>|#^[]".contains(c) || c.is_control() { ' ' } else { c }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(['.', ' ']).chars().take(120).collect::<String>().trim().to_string()
}

/// A vault path a form may write: relative, a note, no tricks.
pub fn safe_note(p: &str) -> bool {
    p.ends_with(".md") && !p.starts_with('/') && !p.split('/').any(|s| s.is_empty() || s == ".." || s.starts_with('.'))
}

/// The body of the first heading line starting with `heading`, up to the next heading of the same or higher level.
pub fn section_text(note: &str, heading: &str) -> String {
    let lines: Vec<String> = note.lines().map(String::from).collect();
    crate::routine_forms::section(&lines, heading).map(|(a, b)| lines[a..b].join("\n").trim().trim_end_matches("---").trim().to_string()).unwrap_or_default()
}

/// Replaces the body under a heading (keeping a closing `---` rule); blank text leaves the note as it is.
pub fn set_section(lines: &mut Vec<String>, heading: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let body: Vec<String> = text.trim_end().lines().map(String::from).collect();
    crate::routine_forms::set_body(lines, heading, &body)
}

/// A model reply reduced to its JSON value (object or array).
pub fn json_reply(reply: &str) -> Option<Value> {
    let t = reply.rsplit("</think>").next().unwrap_or(reply);
    let start = t.find(['{', '['])?;
    let close = if t.as_bytes()[start] == b'{' { '}' } else { ']' };
    let end = t.rfind(close)?;
    serde_json::from_str(t.get(start..=end)?).ok()
}

impl Core {
    /// Notes directly in a folder (no subfolders, no `_README` or `AGENTS`).
    pub(crate) async fn list_notes(&self, dir: &str) -> Result<Vec<String>, String> {
        match self.obsidian.list_files(Some(dir)).await {
            Ok(f) => Ok(f.into_iter().filter(|n| n.ends_with(".md") && !n.contains('/') && !n.starts_with('_') && n != "AGENTS.md" && n != "CLAUDE.md").collect()),
            Err(e) if e.to_string().contains("404") => Ok(Vec::new()),
            Err(e) => Err(format!("couldn't list {dir}: {e}")),
        }
    }

    pub(crate) async fn read_required(&self, path: &str) -> Result<String, String> {
        self.read_if_there(path).await?.ok_or_else(|| format!("{path} doesn't exist"))
    }

    /// Writes a note that must not already exist.
    pub(crate) async fn create_new(&self, path: &str, content: &str) -> Result<(), String> {
        if !safe_note(path) {
            return Err(format!("not a valid note path: {path}"));
        }
        if self.read_if_there(path).await?.is_some() {
            return Err(format!("{path} already exists, so nothing was written over it"));
        }
        self.write_checked(path, content).await
    }

    /// Moves a note: writes the new copy, reads it back, and only then deletes the original. Call only for approved items.
    pub(crate) async fn move_note(&self, from: &str, to: &str, content: &str) -> Result<(), String> {
        if !safe_note(from) || !safe_note(to) || from == to {
            return Err(format!("can't move {from} to {to}"));
        }
        self.create_new(to, content).await?;
        self.delete_approved(from).await.map_err(|e| format!("{to} was written, but {from} couldn't be removed: {e}"))
    }

    pub(crate) async fn delete_approved(&self, path: &str) -> Result<(), String> {
        if !safe_note(path) {
            return Err(format!("not a valid note path: {path}"));
        }
        let result = self.obsidian.delete_file(path).await;
        crate::activity_log::record(&self.obsidian, "routine_form", path, result.is_ok(), &serde_json::json!({ "path": path })).await;
        result.map_err(|e| e.to_string())
    }

    /// One tool-free request to a LOCAL model using a named prompt (yours from the vault if there, else the built-in one).
    pub(crate) async fn ask_local(&self, prompt: &str, input: &str, secs: u64) -> Result<String, String> {
        let provider = self.local_llm().ok_or("no local model is available")?;
        let path = format!("{}/prompts/{prompt}.md", crate::profile::get().vault.agent);
        let system = match self.read_if_there(&path).await? {
            Some(t) if !prompts::body(&t).is_empty() => prompts::body(&t).to_string(),
            _ => prompts::default(prompt).ok_or("unknown prompt")?.to_string(),
        };
        let msgs = vec![Message::system(system), Message::user(format!("# INPUT\n\n{input}"))];
        let reply = tokio::time::timeout(std::time::Duration::from_secs(secs), provider.chat_low_effort(&msgs)).await.map_err(|_| "the local model took too long; fill it in yourself or try again".to_string())?.map_err(|e| e.to_string())?;
        Ok(reply.content)
    }

    pub async fn form_get(&self, name: &str, q: &HashMap<String, String>) -> Result<Value, String> {
        match name {
            "journal" => self.journal_form().await,
            "csc" => self.csc_form().await,
            "bow" => self.bow_form(q).await,
            "eow" => self.eow_form(q).await,
            "inbox" => self.inbox_form().await,
            "backlog" => self.backlog_form(q).await,
            "bom" | "boq" => self.review_form(name, q).await,
            _ => Err("there is no form with that name".into()),
        }
    }

    pub async fn form_post(&self, name: &str, body: Value) -> Result<Value, String> {
        let action = body.get("action").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        match name {
            "journal" => self.journal_post(&action, body).await,
            "csc" => self.csc_post(&action, body).await,
            "bow" => self.bow_post(&action, body).await,
            "eow" => self.eow_post(&action, body).await,
            "inbox" => self.inbox_post(&action, body).await,
            "backlog" => self.backlog_post(&action, body).await,
            "bom" | "boq" => self.review_post(name, &action, body).await,
            _ => Err("there is no form with that name".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths_stay_inside_the_vault() {
        assert_eq!(file_name("A/B: \"c\" [d]?..."), "A B c d");
        assert!(safe_note("00 - Inbox/x.md"));
        for bad in ["/etc/x.md", "../x.md", "a/../x.md", ".obsidian/x.md", "a//x.md", "x.txt"] {
            assert!(!safe_note(bad), "{bad}");
        }
        assert_eq!(json_reply("<think>x</think>\nSure: [1,2] done").unwrap(), serde_json::json!([1, 2]));
        assert!(json_reply("no json").is_none());
    }
}
