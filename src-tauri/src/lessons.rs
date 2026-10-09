//! Lessons learned from Claude's audits of the local model. Approved lessons are injected into
//! the local model's system prompt (`agent::system_prompt`) — the "tailoring" half of the
//! audit loop. Pending lessons wait for the owner's approval; nothing is injected unapproved.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lesson {
    pub id: String,
    pub text: String,
    /// "pending" | "approved" | "rejected"
    pub status: String,
    pub created: u64,
    /// Audit that suggested it (session id + turn index), if any.
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditSettings {
    /// "off" | "downvotes" | "all_local"
    pub auto: String,
}

impl Default for AuditSettings {
    fn default() -> Self {
        Self { auto: "downvotes".into() }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    lessons: Vec<Lesson>,
    #[serde(default)]
    settings: AuditSettings,
}

fn path() -> Option<PathBuf> {
    let d = dirs::data_dir()?.join("loki");
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join("lessons.json"))
}

fn load() -> Store {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(s: &Store) {
    if let Some(p) = path() {
        let tmp = p.with_extension("json.tmp");
        if let Ok(b) = serde_json::to_vec_pretty(s) {
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn list() -> Vec<Lesson> {
    let _g = LOCK.lock().unwrap();
    let mut l = load().lessons;
    l.sort_by(|a, b| b.created.cmp(&a.created));
    l
}

pub fn settings() -> AuditSettings {
    let _g = LOCK.lock().unwrap();
    load().settings
}

pub fn set_auto(mode: &str) -> Result<(), String> {
    if !matches!(mode, "off" | "downvotes" | "all_local") {
        return Err("auto must be off, downvotes or all_local".into());
    }
    let _g = LOCK.lock().unwrap();
    let mut s = load();
    s.settings.auto = mode.to_string();
    save(&s);
    Ok(())
}

/// Adds suggested lessons as pending, skipping near-duplicates of existing ones.
pub fn add_pending(texts: &[String], source: &str) -> usize {
    let _g = LOCK.lock().unwrap();
    let mut s = load();
    let mut added = 0;
    for t in texts {
        let t = t.trim();
        if t.is_empty() || t.len() > 400 {
            continue;
        }
        let key = t.to_lowercase();
        if s.lessons.iter().any(|l| l.text.to_lowercase() == key) {
            continue;
        }
        s.lessons.push(Lesson {
            id: format!("l{:x}{:04x}", now(), rand::random::<u16>()),
            text: t.to_string(),
            status: "pending".into(),
            created: now(),
            source: Some(source.to_string()),
        });
        added += 1;
    }
    if added > 0 {
        save(&s);
    }
    added
}

/// `action`: approve | reject | delete | edit (with `text`).
pub fn update(id: &str, action: &str, text: Option<&str>) -> Result<(), String> {
    let _g = LOCK.lock().unwrap();
    let mut s = load();
    let Some(pos) = s.lessons.iter().position(|l| l.id == id) else { return Err("no such lesson".into()) };
    match action {
        "approve" => s.lessons[pos].status = "approved".into(),
        "reject" => s.lessons[pos].status = "rejected".into(),
        "delete" => {
            s.lessons.remove(pos);
        }
        "edit" => {
            let t = text.map(str::trim).filter(|t| !t.is_empty() && t.len() <= 400).ok_or("edit needs 1–400 characters of text")?;
            s.lessons[pos].text = t.to_string();
        }
        _ => return Err("action must be approve, reject, delete or edit".into()),
    }
    save(&s);
    Ok(())
}

/// The block appended to the local model's system prompt: approved lessons, newest first,
/// capped so it can't crowd out the context window.
pub fn prompt_block() -> String {
    let approved: Vec<Lesson> = list().into_iter().filter(|l| l.status == "approved").collect();
    if approved.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n\nLessons learned from past reviews of your answers (follow them):\n");
    let mut used = 0;
    for l in approved.iter().take(15) {
        used += l.text.len();
        if used > 2400 {
            break;
        }
        out.push_str(&format!("- {}\n", l.text));
    }
    out
}

/// Short restatement placed just before the latest user message.
pub fn reminder_block() -> String {
    let approved: Vec<Lesson> = list().into_iter().filter(|l| l.status == "approved").collect();
    if approved.is_empty() {
        return String::new();
    }
    let mut out = String::from("Before you answer, follow these rules learned from reviews of your earlier answers:\n");
    for l in approved.iter().take(8) {
        out.push_str(&format!("- {}\n", l.text));
    }
    out
}
