//! Public stand-in for "Troubleshoot with Claude", which reads the owner's own server logs and source
//! checkout and is not part of this build. Jobs still exist, so the routes answer, but no bundle is
//! gathered and no reports are kept.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UiSnapshot {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub info: serde_json::Value,
    #[serde(default)]
    pub rendered: String,
    #[serde(default)]
    pub screenshot_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub id: String,
    pub status: String,
    pub result: String,
    pub dir: String,
    pub created: u64,
}

static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(Default::default);

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn new_job(dir: &PathBuf) -> String {
    let id = format!("t{:x}{:04x}", now(), rand::random::<u16>());
    JOBS.lock().unwrap().insert(id.clone(), Job { id: id.clone(), status: "running".into(), result: String::new(), dir: dir.display().to_string(), created: now() });
    id
}

pub fn finish(id: &str, ok: bool, result: String) {
    if let Some(j) = JOBS.lock().unwrap().get_mut(id) {
        j.status = if ok { "done" } else { "error" }.into();
        j.result = result;
    }
}

pub fn job(id: &str) -> Option<Job> {
    JOBS.lock().unwrap().get(id).cloned()
}

pub fn bundle_dir() -> anyhow::Result<PathBuf> {
    anyhow::bail!("Troubleshoot with Claude is not part of this build")
}

pub fn write_ui(_dir: &PathBuf, _ui: &UiSnapshot) {}

pub fn prompt(_note: &str, _dir: &PathBuf, _repo: &str, _has_png: bool) -> String {
    String::new()
}

pub fn claude_args(_dir: &PathBuf, _repo: &str) -> Vec<String> {
    Vec::new()
}

pub fn find_dir(_id: &str) -> Option<PathBuf> {
    None
}

pub fn list_reports(_limit: usize) -> Vec<serde_json::Value> {
    Vec::new()
}

pub fn report_detail(_id: &str) -> Option<serde_json::Value> {
    None
}

pub fn record_fix(_id: &str, _action: &str, _outcome: serde_json::Value) -> Result<(), String> {
    Err("Troubleshoot with Claude is not part of this build".into())
}
