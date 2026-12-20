//! The Library page: transcripts and source notes from the vault, grouped by folder, plus reading one note.
//! The vault stays the source of truth; this only lists and reads (through the Obsidian REST API).

use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Folders the Library shows. Each top folder is walked one level of subfolders deep.
pub const ROOTS: &[(&str, &str)] = &[("Transcripts", "71 - Transcripts"), ("Sources", "70 - Sources")];

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub path: String,
    pub title: String,
    /// `YYYY-MM-DD` when the file name starts with one.
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub section: String,
    pub name: String,
    pub path: String,
    pub notes: Vec<Note>,
}

fn cache() -> &'static Mutex<Option<(Instant, Vec<Group>)>> {
    static C: std::sync::OnceLock<Mutex<Option<(Instant, Vec<Group>)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

pub fn note_from(folder: &str, file: &str) -> Option<Note> {
    let name = file.strip_suffix(".md")?;
    let date = (name.len() >= 10 && name.as_bytes()[4] == b'-' && name.as_bytes()[7] == b'-' && name[..4].bytes().all(|b| b.is_ascii_digit())).then(|| name[..10].to_string());
    let title = match &date {
        Some(_) => name[10..].trim_start_matches([' ', '-']).to_string(),
        None => name.to_string(),
    };
    Some(Note { path: format!("{folder}/{file}"), title, date })
}

/// Lists every group, newest dated notes first, others A–Z. Cached for five minutes; `fresh` skips the cache.
pub async fn groups(obsidian: &dyn crate::note_store::NoteStore, fresh: bool) -> Vec<Group> {
    if !fresh {
        if let Some((at, g)) = cache().lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(300) {
                return g.clone();
            }
        }
    }
    let mut out = Vec::new();
    for (section, root) in ROOTS {
        let Ok(entries) = obsidian.list_files(Some(root)).await else { continue };
        let mut top = Group { section: section.to_string(), name: section.to_string(), path: root.to_string(), notes: Vec::new() };
        let mut subs = Vec::new();
        for e in entries {
            if let Some(dir) = e.strip_suffix('/') {
                let folder = format!("{root}/{dir}");
                let Ok(files) = obsidian.list_files(Some(&folder)).await else { continue };
                let notes: Vec<Note> = files.iter().filter_map(|f| note_from(&folder, f)).collect();
                if !notes.is_empty() {
                    subs.push(Group { section: section.to_string(), name: dir.to_string(), path: folder, notes });
                }
            } else if let Some(n) = note_from(root, &e) {
                if !e.eq_ignore_ascii_case("AGENTS.md") {
                    top.notes.push(n);
                }
            }
        }
        if !top.notes.is_empty() {
            out.push(top);
        }
        out.extend(subs);
    }
    for g in &mut out {
        g.notes.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    }
    *cache().lock().unwrap() = Some((Instant::now(), out.clone()));
    out
}

/// Only notes inside the Library's folders can be read through it.
pub fn readable(path: &str) -> bool {
    path.ends_with(".md") && !path.contains("..") && ROOTS.iter().any(|(_, r)| path.starts_with(&format!("{r}/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dated_titles_and_paths() {
        let n = note_from("71 - Transcripts", "2026-11-12 - Gen Bolden Lecture.md").unwrap();
        assert_eq!((n.date.as_deref(), n.title.as_str()), (Some("2026-11-12"), "Gen Bolden Lecture"));
        let s = note_from("70 - Sources/Leadership", "Armed-Forces-Officer.md").unwrap();
        assert_eq!((s.date, s.title.as_str()), (None, "Armed-Forces-Officer"));
        assert!(note_from("x", "pic.png").is_none());
        assert!(readable("70 - Sources/Leadership/A.md") && !readable("10 - Daily/2026-12-09.md") && !readable("70 - Sources/../x.md"));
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
    Router::new().route("/api/v1/library", get(v1_library)).route("/api/v1/library/note", get(v1_library_note))
}

/// `GET /api/v1/library?fresh=1` — transcripts and sources, grouped by folder.
async fn v1_library(State(core): State<Arc<Core>>, Query(q): Query<HashMap<String, String>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "groups": crate::library::groups(&*core.obsidian, q.contains_key("fresh")).await }))
}

/// `GET /api/v1/library/note?path=` — one Library note's text.
async fn v1_library_note(State(core): State<Arc<Core>>, Query(q): Query<HashMap<String, String>>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let path = q.get("path").cloned().unwrap_or_default();
    if !crate::library::readable(&path) {
        return Err((StatusCode::BAD_REQUEST, "not a Library note".into()));
    }
    let content = core.obsidian.read_file(&path).await.map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(Json(serde_json::json!({ "path": path, "content": content })))
}

