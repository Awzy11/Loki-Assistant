//! Inbox and backlog triage on the two matrices (Eisenhower: should it be done; GAIN: how). Code reads the notes, files what you
//! decide and logs the run. Moves, archives and deletions only happen for items you chose and confirmed in the form. The model
//! can suggest quadrants; you place them.

use super::*;
use crate::routine_forms::{self as rf, join, one_line, plain};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const QUADRANTS: [&str; 4] = ["Q1", "Q2", "Q3", "Q4"];
pub const GAINS: [&str; 4] = ["G", "A", "I", "N"];
const STALE_DAYS: i64 = 42;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub path: String,
    pub title: String,
    /// Backlog area, or empty for the inbox.
    pub area: String,
    pub tags: Vec<String>,
    pub excerpt: String,
    pub estimate: String,
    pub next_action: String,
    pub empty: bool,
    pub stale: bool,
    pub last: String,
    pub quadrant: String,
    pub gain: String,
    /// Inbox: "leave" | "backlog:<Area>" | "folder:<path>" | "delete". Backlog: "keep" | "done" | "superseded" | "dropped" | "delete".
    pub action: String,
    /// Inbox: keep a second copy as a note too.
    pub also_note: bool,
    /// Why it was closed.
    pub note: String,
}

/// `(frontmatter lines, body)`.
pub fn split(text: &str) -> (Vec<String>, String) {
    if let Some(rest) = text.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---") {
            let after = &rest[end + 4..];
            return (rest[..end].lines().map(String::from).collect(), after.trim_start_matches('\n').to_string());
        }
    }
    (Vec::new(), text.to_string())
}

/// Tags written inline (`[a, b]`) or as a block list.
pub fn tags(fm: &[String]) -> Vec<String> {
    let Some(i) = fm.iter().position(|l| l.starts_with("tags:")) else { return Vec::new() };
    let inline = fm[i][5..].trim().trim_matches(['[', ']']);
    let raw: Vec<String> = if inline.is_empty() {
        fm[i + 1..].iter().map_while(|l| l.trim_start().strip_prefix("- ").map(String::from)).collect()
    } else {
        inline.split(',').map(String::from).collect()
    };
    raw.iter().map(|t| t.trim().trim_matches(['"', '\'', '#']).to_string()).filter(|t| !t.is_empty()).collect()
}

/// The newest date the note's `Linked:` or `Captured` lines name.
pub fn last_touched(text: &str) -> String {
    let re = Regex::new(r"20\d\d-\d\d-\d\d").unwrap();
    text.lines().filter(|l| l.starts_with("Linked:") || l.contains("Captured") || l.starts_with("linked:")).flat_map(|l| re.find_iter(l).map(|m| m.as_str().to_string()).collect::<Vec<_>>()).max().unwrap_or_default()
}

pub fn item(path: &str, area: &str, text: &str, stale_before: &str) -> Item {
    let (fm, body) = split(text);
    let title = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".md").to_string();
    let content: String = body.lines().filter(|l| !l.starts_with("# ") && !l.starts_with("Linked:") && !l.starts_with("## Resources")).collect::<Vec<_>>().join("\n").trim().to_string();
    let get = |k: &str| rf::property(text, k);
    let pick = |v: String, set: &[&str]| set.iter().find(|s| s.eq_ignore_ascii_case(&v)).map(|s| s.to_string()).unwrap_or_default();
    let last = last_touched(text);
    // Tagged both ways: file the action and keep the knowledge, unless you untick it.
    let both = area.is_empty() && { let t = tags(&fm); t.iter().any(|x| x == "action") && t.iter().any(|x| x == "knowledge") };
    let empty = content.is_empty();
    Item {
        path: path.to_string(),
        title,
        area: area.to_string(),
        tags: tags(&fm),
        excerpt: content.chars().take(600).collect(),
        estimate: get("estimate"),
        next_action: get("next_action"),
        empty,
        stale: !last.is_empty() && last.as_str() < stale_before,
        last,
        quadrant: pick(get("quadrant"), &QUADRANTS),
        gain: pick(get("gain"), &GAINS),
        action: if area.is_empty() { "leave".into() } else { "keep".into() },
        also_note: both,
        ..Default::default()
    }
}

fn set_matrix(text: &str, i: &Item) -> String {
    let mut t = text.to_string();
    for (key, value, set) in [("quadrant", &i.quadrant, QUADRANTS), ("gain", &i.gain, GAINS)] {
        if set.contains(&value.as_str()) && rf::property(&t, key) != *value {
            t = crate::backlog_edit::set_field(&t, key, value);
        }
    }
    t
}

/// An inbox note as a backlog item: the same words, with the backlog's fields and footer.
pub fn as_backlog(text: &str, i: &Item, title: &str, today: &str) -> String {
    let (fm, body) = split(text);
    let mut tag_list = vec!["action".to_string()];
    tag_list.extend(tags(&fm).into_iter().filter(|t| t != "action" && t != "inbox"));
    let mut t = if fm.is_empty() { format!("---\ntags: []\n---\n{body}") } else { text.to_string() };
    t = crate::backlog_edit::set_field(&t, "tags", &format!("[{}]", tag_list.join(", ")));
    for k in ["estimate", "actual", "next_action"] {
        if !split(&t).0.iter().any(|l| l.starts_with(&format!("{k}:"))) {
            t = crate::backlog_edit::set_field(&t, k, "");
        }
    }
    if !i.estimate.trim().is_empty() {
        t = crate::backlog_edit::set_field(&t, "estimate", &one_line(&i.estimate));
    }
    if !i.next_action.trim().is_empty() {
        t = crate::backlog_edit::set_field(&t, "next_action", &format!("\"{}\"", one_line(&i.next_action).replace('"', "'")));
    }
    t = set_matrix(&t, i);
    let mut l: Vec<String> = t.trim_end().lines().map(String::from).collect();
    let head = split(&t).1;
    if !head.lines().any(|x| x.starts_with("# ")) {
        let at = (1..l.len()).find(|&k| l[k] == "---").map_or(0, |k| k + 1);
        l.splice(at..at, [String::new(), format!("# {title}")]);
    }
    if !l.iter().any(|x| x.starts_with("Linked:")) {
        l.push(String::new());
        l.push(format!("Linked: [[{today}]]"));
    }
    if !l.iter().any(|x| x.starts_with("## Resources")) {
        l.push(String::new());
        l.push("## Resources".into());
    }
    join(l)
}

fn cell(s: &str) -> String {
    plain(&one_line(s)).replace('|', "\\|")
}

pub fn log_table(rows: &[(String, String, String, String)]) -> String {
    let mut out = String::from("| Item | Eisenhower | GAIN | Result |\n|---|---|---|---|\n");
    for (a, b, c, d) in rows {
        let dash = |s: &str| if s.is_empty() { "—".to_string() } else { cell(s) };
        out.push_str(&format!("| {} | {} | {} | {} |\n", dash(a), dash(b), dash(c), dash(d)));
    }
    out
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Request {
    items: Vec<Item>,
}

impl Core {
    /// Folders an inbox note can be filed into.
    async fn destinations(&self) -> Result<Vec<Value>, String> {
        let p = crate::profile::get();
        let mut out: Vec<Value> = p.backlog.areas.iter().map(|a| json!({ "value": format!("backlog:{a}"), "label": format!("Backlog / {a}") })).collect();
        let mut folders = vec![p.vault.notes.clone()];
        for root in [p.vault.notes.clone(), p.vault.sources.clone(), p.vault.projects.clone(), p.vault.reference.clone()] {
            if root != p.vault.notes {
                folders.push(root.clone());
            }
            if let Ok(names) = self.obsidian.list_files(Some(&root)).await {
                folders.extend(names.into_iter().filter(|n| n.ends_with('/')).map(|n| format!("{root}/{}", n.trim_end_matches('/'))));
            }
        }
        out.extend(folders.into_iter().map(|f| json!({ "value": format!("folder:{f}"), "label": f })));
        Ok(out)
    }

    pub(crate) async fn inbox_form(&self) -> Result<Value, String> {
        let p = crate::profile::get();
        let dir = p.vault.inbox.clone();
        let stale = shift(&today(), &format!("-{STALE_DAYS} day"));
        let mut items = Vec::new();
        for f in self.list_notes(&dir).await? {
            let path = format!("{dir}/{f}");
            let text = self.read_if_there(&path).await?.unwrap_or_default();
            let mut i = item(&path, "", &text, &stale);
            if i.empty {
                i.action = "delete".into();
            }
            items.push(i);
        }
        Ok(json!({ "items": items, "destinations": self.destinations().await?, "today": today() }))
    }

    pub(crate) async fn backlog_form(&self, q: &std::collections::HashMap<String, String>) -> Result<Value, String> {
        let p = crate::profile::get();
        let only = q.get("area").cloned().unwrap_or_default();
        let stale = shift(&today(), &format!("-{STALE_DAYS} day"));
        let sprint = self.read_if_there(&p.week_path(&week_of(&today()))).await?.unwrap_or_default();
        let mut items = Vec::new();
        for (title, area, path) in self.backlog_index().await? {
            if !only.is_empty() && only != "All" && only != area {
                continue;
            }
            let text = self.read_if_there(&path).await?.unwrap_or_default();
            items.push(item(&path, &area, &text, &stale));
            let _ = title;
        }
        let in_sprint: Vec<String> = items.iter().filter(|i| sprint.contains(&format!("[[{}", i.title))).map(|i| i.path.clone()).collect();
        Ok(json!({ "items": items, "areas": p.backlog.areas, "in_sprint": in_sprint, "stale_days": STALE_DAYS }))
    }

    /// Suggestions only: nothing is written.
    async fn suggest(&self, items: &[Item]) -> Result<Value, String> {
        let mut all = Vec::new();
        for chunk in items.iter().take(60).collect::<Vec<_>>().chunks(12) {
            let input = chunk.iter().enumerate().map(|(k, i)| format!("{}. {}\n{}", k + 1, i.title, i.excerpt.chars().take(280).collect::<String>())).collect::<Vec<_>>().join("\n\n");
            let reply = self.ask_local("triage_suggest", &format!("TODAY: {}\n\n{input}", today()), 120).await?;
            let Some(Value::Array(found)) = json_reply(&reply) else { continue };
            for f in found {
                let n = f["n"].as_u64().unwrap_or(0) as usize;
                let (q, g) = (f["quadrant"].as_str().unwrap_or_default(), f["gain"].as_str().unwrap_or_default());
                if n >= 1 && n <= chunk.len() {
                    all.push(json!({ "path": chunk[n - 1].path, "quadrant": if QUADRANTS.contains(&q) { q } else { "" }, "gain": if GAINS.contains(&g) { g } else { "" }, "why": f["why"].as_str().unwrap_or_default() }));
                }
            }
        }
        if all.is_empty() {
            return Err("the model didn't answer in the expected shape; try again".into());
        }
        Ok(json!({ "suggestions": all }))
    }

    pub(crate) async fn inbox_post(&self, action: &str, body: Value) -> Result<Value, String> {
        let r: Request = serde_json::from_value(body).map_err(|e| e.to_string())?;
        if action == "suggest" {
            return self.suggest(&r.items).await;
        }
        if action != "apply" {
            return Err("unknown action".into());
        }
        let p = crate::profile::get();
        let today = today();
        let inbox = format!("{}/", p.vault.inbox);
        let allowed: Vec<String> = self.destinations().await?.iter().filter_map(|d| d["value"].as_str().map(String::from)).collect();
        let mut done = Vec::new();
        let mut rows = Vec::new();
        for i in r.items.iter().filter(|i| i.action != "leave" && !i.action.is_empty()) {
            let result: Result<String, String> = async {
                if !i.path.starts_with(&inbox) || !safe_note(&i.path) || i.path[inbox.len()..].starts_with('_') {
                    return Err("not an inbox note".into());
                }
                let text = self.read_required(&i.path).await?;
                let title = file_name(&i.title);
                if title.is_empty() {
                    return Err("needs a title".into());
                }
                if i.action == "delete" {
                    self.delete_approved(&i.path).await?;
                    return Ok("deleted".to_string());
                }
                if !allowed.contains(&i.action) {
                    return Err("unknown destination".into());
                }
                let (target, content) = if let Some(area) = i.action.strip_prefix("backlog:") {
                    (format!("{}/{area}/{title}.md", p.vault.backlog), as_backlog(&text, i, &title, &today))
                } else {
                    (format!("{}/{title}.md", i.action.trim_start_matches("folder:")), text.clone())
                };
                if i.also_note {
                    let copy = format!("{}/{title}.md", p.vault.notes);
                    if copy != target {
                        self.create_new(&copy, &text).await?;
                    }
                }
                self.move_note(&i.path, &target, &content).await?;
                Ok(format!("→ {target}"))
            }
            .await;
            let outcome = match result {
                Ok(o) => o,
                Err(e) => format!("NOT done: {e}"),
            };
            done.push(format!("{}: {outcome}", i.title));
            rows.push((i.title.clone(), i.quadrant.clone(), i.gain.clone(), outcome));
        }
        if !rows.is_empty() {
            let path = format!("{}/Two-Matrix Triage — {today}.md", p.vault.mocs);
            let section = format!("## Inbox Triage — {today}\n\n{}", log_table(&rows));
            match self.read_if_there(&path).await? {
                Some(old) => self.write_checked(&path, &format!("{}\n\n{section}", old.trim_end())).await?,
                None => self.write_checked(&path, &format!("---\ntags: [moc]\ncreated: {today}\n---\n\n# Two-Matrix Triage — {today}\n\n{section}")).await?,
            }
            done.push(format!("Logged in {path}"));
        } else {
            done.push("Nothing was chosen to move.".into());
        }
        Ok(json!({ "done": done }))
    }

    pub(crate) async fn backlog_post(&self, action: &str, body: Value) -> Result<Value, String> {
        let r: Request = serde_json::from_value(body).map_err(|e| e.to_string())?;
        if action == "suggest" {
            return self.suggest(&r.items).await;
        }
        if action != "apply" {
            return Err("unknown action".into());
        }
        let p = crate::profile::get();
        let today = today();
        let week = week_of(&today);
        let mut done = Vec::new();
        let mut closed = Vec::new();
        let mut placed = 0;
        for i in &r.items {
            if !crate::backlog_edit::allowed_path(&i.path) {
                continue;
            }
            let result: Result<Option<String>, String> = async {
                let Some(text) = self.read_if_there(&i.path).await? else { return Err("the note is gone".into()) };
                match i.action.as_str() {
                    "delete" => {
                        self.delete_approved(&i.path).await?;
                        Ok(Some("deleted".into()))
                    }
                    s @ ("done" | "superseded" | "dropped") => {
                        let target = p.archive_target(&i.path).ok_or("no archive folder for it")?;
                        let archived = crate::backlog_edit::archived(&set_matrix(&text, i), s, &today, &week, &i.note)?;
                        self.move_note(&i.path, &target, &archived).await?;
                        Ok(Some(format!("{s} → {target}")))
                    }
                    _ => {
                        let new = set_matrix(&text, i);
                        if new != text {
                            self.write_checked(&i.path, &new).await?;
                            placed += 1;
                        }
                        Ok(None)
                    }
                }
            }
            .await;
            match result {
                Ok(Some(o)) => {
                    done.push(format!("{}: {o}", i.title));
                    closed.push((i.title.clone(), i.quadrant.clone(), i.gain.clone(), o));
                }
                Ok(None) => {}
                Err(e) => done.push(format!("{}: NOT done: {e}", i.title)),
            }
        }
        if placed > 0 {
            done.push(format!("Saved matrix placement on {placed} item(s)"));
        }
        let path = format!("{}/System/Two-Matrix Task Filter.md", p.vault.reference);
        if (placed > 0 || !closed.is_empty()) && self.read_if_there(&path).await?.is_some() {
            let count = |q: &str| r.items.iter().filter(|i| i.quadrant == q && matches!(i.action.as_str(), "keep" | "")).count();
            let g: Vec<String> = r.items.iter().filter(|i| i.gain == "G" && matches!(i.action.as_str(), "keep" | "")).map(|i| i.title.clone()).collect();
            let mut section = format!("\n\n## Run — {today}\n\n- Covered {} items. Kept: Q1 {}, Q2 {}, Q3 {}, Q4 {}. Closed: {}.\n", r.items.len(), count("Q1"), count("Q2"), count("Q3"), count("Q4"), closed.len());
            if !g.is_empty() {
                section.push_str(&format!("- Give-to-AI batch: {}\n", g.join("; ")));
            }
            if !closed.is_empty() {
                section.push('\n');
                section.push_str(&log_table(&closed));
            }
            self.obsidian.append_content(&path, &section).await.map_err(|e| e.to_string())?;
            done.push(format!("Logged in {path}"));
        }
        if done.is_empty() {
            done.push("Nothing changed.".into());
        }
        Ok(json!({ "done": done }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\ntags:\n  - action\nestimate: 1h\nquadrant: q2\n---\n\n# Fix the gate\n\nThe latch sticks.\n\nLinked: [[2026-09-01]] · [[2026-09-20]]\n";

    #[test]
    fn notes_are_read_for_the_matrices() {
        let i = item("30 - Backlog/Home/Fix the gate.md", "Home", NOTE, "2026-10-19");
        assert_eq!((i.title.as_str(), i.quadrant.as_str(), i.gain.as_str(), i.action.as_str(), i.stale), ("Fix the gate", "Q2", "", "keep", true));
        assert_eq!(i.tags, ["action"]);
        assert_eq!(i.excerpt, "The latch sticks.");
        assert!(item("00 - Inbox/e.md", "", "---\ntags: [x]\n---\n\n# e\n", "2026-01-01").empty);
        assert_eq!(tags(&split("---\ntags: [action, knowledge]\n---\nx").0), ["action", "knowledge"]);
    }

    #[test]
    fn an_inbox_note_becomes_a_backlog_item_with_its_words_intact() {
        let i = Item { quadrant: "Q1".into(), gain: "N".into(), estimate: "30m".into(), next_action: "Open the \"box\"".into(), ..Default::default() };
        let out = as_backlog("---\ntags: [action, home]\n---\n\nCall about the fence.\n", &i, "Fence call", "2026-11-30");
        assert!(out.starts_with("---\ntags: [action, home]\n"), "{out}");
        for want in ["estimate: 30m", "actual:", "next_action: \"Open the 'box'\"", "quadrant: Q1", "gain: N", "# Fence call", "Call about the fence.", "Linked: [[2026-11-30]]", "## Resources"] {
            assert!(out.contains(want), "{want}\n{out}");
        }
        let bare = as_backlog("just a line", &Item::default(), "Line", "2026-11-30");
        assert!(bare.contains("tags: [action]") && bare.contains("just a line") && !bare.contains("quadrant"));
    }

    #[test]
    fn the_log_table_stays_a_table() {
        assert!(log_table(&[("a|b".into(), "".into(), "G".into(), "→ x".into())]).contains("| a\\|b | — | G | → x |"));
    }
}
