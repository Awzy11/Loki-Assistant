//! Background staff jobs (phase 1 of the front-desk / back-room design): `ask_staff` with `background: true` hands the job to a
//! local staff member and the chat turn carries on. The job is saved to `<data>/loki/jobs.json` (mode 600) so it survives a
//! restart; when it finishes, the result is posted into the conversation it came from, with a push if nobody is watching.
//! The GPU box runs at most `[agent] local_background_jobs` of them at once (default 2: its shared model has two request slots), and
//! only one while the busy-gpu-box warning is on. Staff stay read-only, and every safety rule applies to them as in the chat.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Working,
    /// Waiting on the user (an approval or a question). Staff are read-only, so phase 1 never sets it.
    NeedsYou,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub task: String,
    pub status: Status,
    pub created: u64,
    pub updated: u64,
    #[serde(default)]
    pub note: String,
}

static LOCK: Mutex<()> = Mutex::new(());
static LIMIT: AtomicUsize = AtomicUsize::new(2);
static RUNNING: Mutex<usize> = Mutex::new(0);

pub fn set_limit(n: usize) {
    LIMIT.store(n.max(1), Ordering::SeqCst);
}

/// How many local jobs may run now: the setting, or 1 while the busy-gpu-box warning is on (experiments are using it).
pub fn limit_now(setting: usize, busy: bool) -> usize {
    if busy { 1 } else { setting.max(1) }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn path() -> Option<std::path::PathBuf> {
    crate::paths::data_dir().map(|d| d.join("loki").join("jobs.json"))
}

pub fn load() -> Vec<Job> {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(jobs: &[Job]) {
    let Some(p) = path() else { return };
    let tmp = p.with_extension("json.tmp");
    let ok = serde_json::to_vec_pretty(jobs).ok().and_then(|b| std::fs::write(&tmp, b).ok()).is_some();
    if ok {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// Adds or replaces a job. Finished jobs older than 14 days are dropped.
pub fn upsert(job: &Job) {
    let _g = LOCK.lock().unwrap();
    let mut jobs = load();
    let cutoff = now().saturating_sub(14 * 86400);
    jobs.retain(|j| j.id != job.id && !(matches!(j.status, Status::Done | Status::Failed) && j.updated < cutoff));
    jobs.push(job.clone());
    save(&jobs);
}

pub fn set_status(job: &mut Job, status: Status, note: &str) {
    job.status = status;
    job.note = note.to_string();
    job.updated = now();
    upsert(job);
}

/// Jobs a restart interrupted (queued or working), to run again.
pub fn unfinished() -> Vec<Job> {
    load().into_iter().filter(|j| matches!(j.status, Status::Queued | Status::Working)).collect()
}

/// Waits for a free gpu-box slot; the returned guard frees it.
pub async fn acquire() -> Slot {
    loop {
        {
            let mut r = RUNNING.lock().unwrap();
            if *r < limit_now(LIMIT.load(Ordering::SeqCst), crate::engines::busy_warning().is_some()) {
                *r += 1;
                return Slot;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

pub struct Slot;
impl Drop for Slot {
    fn drop(&mut self) {
        let mut r = RUNNING.lock().unwrap();
        *r = r.saturating_sub(1);
    }
}

/// One line in the Tasks panel's Done tab: a finished job, or a Needs-you item marked done.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DoneEntry {
    pub id: String,
    pub title: String,
    /// Seconds since the epoch; 0 when unknown (an older decision).
    pub at: u64,
    /// "job" or "needs_you".
    pub kind: String,
    /// The conversation a job came from, so the card can open it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub session_id: String,
}

/// What `GET /api/v1/jobs` returns: the jobs still open, newest first, and what was finished today.
/// Built on the server, so every device shows the same Working and Done lists.
pub fn view(jobs: &[Job], decisions: &[crate::needs_you::Decision], today: &str, midnight: u64) -> serde_json::Value {
    let mut open: Vec<&Job> = jobs.iter().filter(|j| matches!(j.status, Status::Queued | Status::Working | Status::NeedsYou)).collect();
    open.sort_by(|a, b| b.created.cmp(&a.created));
    let mut done: Vec<DoneEntry> = jobs
        .iter()
        .filter(|j| matches!(j.status, Status::Done | Status::Failed) && j.updated >= midnight)
        .map(|j| DoneEntry { id: j.id.clone(), title: title_of(j), at: j.updated, kind: "job".into(), session_id: j.session_id.clone() })
        .collect();
    done.extend(decisions.iter().filter(|d| d.action == "done" && d.on == today).map(|d| DoneEntry { id: d.id.clone(), title: d.title.clone(), at: d.at, kind: "needs_you".into(), session_id: String::new() }));
    done.sort_by(|a, b| b.at.cmp(&a.at));
    serde_json::json!({ "date": today, "jobs": open, "done": done })
}

/// A short title for a job: the first line of its task, cut to 80 characters.
pub fn title_of(j: &Job) -> String {
    let first = j.task.lines().next().unwrap_or("").trim();
    let t: String = first.chars().take(80).collect();
    if t.is_empty() { format!("{} job", j.role) } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_drops_to_one_while_gpu_box_is_busy() {
        assert_eq!(limit_now(2, false), 2);
        assert_eq!(limit_now(2, true), 1);
        assert_eq!(limit_now(0, false), 1);
    }

    #[test]
    fn status_is_saved_in_snake_case() {
        assert_eq!(serde_json::to_string(&Status::NeedsYou).unwrap(), "\"needs_you\"");
        let j: Job = serde_json::from_str(r#"{"id":"a","session_id":"s","role":"researcher","task":"t","status":"working","created":1,"updated":1}"#).unwrap();
        assert_eq!(j.status, Status::Working);
    }

    fn job(id: &str, status: Status, created: u64, updated: u64) -> Job {
        Job { id: id.into(), session_id: "s1".into(), role: "researcher".into(), task: format!("Task {id}\nmore detail"), status, created, updated, note: String::new() }
    }

    #[test]
    fn view_splits_open_jobs_from_todays_done_and_adds_needs_you_items() {
        use crate::needs_you::Decision;
        let jobs = vec![job("a", Status::Working, 10, 10), job("b", Status::Queued, 20, 20), job("c", Status::Done, 5, 150), job("old", Status::Done, 1, 50)];
        let dec = |id: &str, action: &str, on: &str, at: u64| Decision { id: id.into(), title: format!("Item {id}"), action: action.into(), until: None, reason: String::new(), rating: String::new(), on: on.into(), at };
        let decisions = vec![dec("n1", "done", "2026-12-22", 200), dec("n2", "not_now", "2026-12-22", 210), dec("n3", "done", "2026-12-21", 90)];
        let v = view(&jobs, &decisions, "2026-12-22", 100);
        let open: Vec<&str> = v["jobs"].as_array().unwrap().iter().map(|j| j["id"].as_str().unwrap()).collect();
        assert_eq!(open, ["b", "a"], "open jobs, newest first");
        let done: Vec<(&str, &str)> = v["done"].as_array().unwrap().iter().map(|d| (d["id"].as_str().unwrap(), d["kind"].as_str().unwrap())).collect();
        assert_eq!(done, [("n1", "needs_you"), ("c", "job")], "only today's, newest first");
        assert_eq!(v["done"][1]["title"], "Task c");
    }
}
