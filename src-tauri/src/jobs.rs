//! Tasks: the record behind the Tasks panel (Duet-style). A task is work Loki does for you away from the chat turn: a
//! background staff job, a cloud worker, a scheduled run or a check-in. It has a title and summary, steps (each finished
//! step can carry a finding), outputs (notes and files it wrote, pages it made), and one of Duet's four states:
//! Working (queued or running), Ready for you (it asks a question you answer with a tap), Stopped (blocked, cancelled or it
//! didn't finish) and Done. Needs-you items from the vault are shown as tasks too (`tasks_view`).
//!
//! Saved to `<data>/loki/jobs.json` (mode 600), so tasks survive a restart. The GPU box runs at most `[agent] local_background_jobs`
//! local tasks at once (default 2), and only one while the busy-gpu-box warning is on. Every safety rule applies to a task's
//! tools as in the chat.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Working,
    /// Ready for you: waiting on your answer (`question`, `choices`) or an approval.
    NeedsYou,
    Done,
    /// Blocked, cancelled, or it didn't finish. Older saves call this "failed".
    #[serde(alias = "failed", alias = "cancelled")]
    Stopped,
}

impl Status {
    /// Duet's four states, in plain words.
    pub fn label(&self) -> &'static str {
        match self {
            Status::Queued | Status::Working => "Working",
            Status::NeedsYou => "Ready for you",
            Status::Stopped => "Stopped",
            Status::Done => "Done",
        }
    }
    pub fn is_open(&self) -> bool {
        matches!(self, Status::Queued | Status::Working | Status::NeedsYou)
    }
}

/// One step of a task. A finished step can carry what it found.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Step {
    pub text: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub finding: String,
    #[serde(default)]
    pub at: u64,
}

/// Something a task produced: a vault note it wrote, a file, a page or a link.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Output {
    /// "note", "file", "page" or "link".
    pub kind: String,
    pub label: String,
    /// A vault path for a note, an id or URL for the rest.
    pub target: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Job {
    pub id: String,
    /// The conversation it came from; results and cards are posted there.
    pub session_id: String,
    /// The staff role, or "claude" for a cloud worker.
    pub role: String,
    /// The full brief.
    pub task: String,
    pub status: Status,
    pub created: u64,
    pub updated: u64,
    #[serde(default)]
    pub note: String,
    /// "staff" (local background staff), "worker" (agent loop in its own thread), "schedule" or "checkin".
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default)]
    pub outputs: Vec<Output>,
    /// While Ready for you: what it asks, and the answers offered as taps.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub question: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// The worker's own conversation, which you can open and reply in to steer it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread: String,
}

impl Default for Status {
    fn default() -> Self {
        Status::Queued
    }
}

fn default_kind() -> String {
    "staff".into()
}

/// The task the conversation `thread` belongs to, if it is a worker's own thread.
pub type Task = Job;

static LOCK: Mutex<()> = Mutex::new(());
/// Workers waiting on your answer, by task id.
static WAITING: Mutex<Option<HashMap<String, tokio::sync::oneshot::Sender<String>>>> = Mutex::new(None);
/// Running tasks that can be stopped, by task id.
static RUNNING_TASKS: Mutex<Option<HashMap<String, tokio::task::AbortHandle>>> = Mutex::new(None);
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

#[cfg(test)]
thread_local! {
    /// Tests keep their tasks in their own file, without touching the environment other tests read.
    static TEST_FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn path() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_FILE.with(|f| f.borrow().clone()) {
        return Some(p);
    }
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
    jobs.retain(|j| j.id != job.id && !(matches!(j.status, Status::Done | Status::Stopped) && j.updated < cutoff));
    jobs.push(job.clone());
    save(&jobs);
}

pub fn set_status(job: &mut Job, status: Status, note: &str) {
    job.status = status;
    job.note = note.to_string();
    job.updated = now();
    upsert(job);
}

/// One task by id.
pub fn get(id: &str) -> Option<Job> {
    load().into_iter().find(|j| j.id == id)
}

/// The task whose own thread is `session_id`.
pub fn by_thread(session_id: &str) -> Option<Job> {
    if session_id.is_empty() {
        return None;
    }
    load().into_iter().find(|j| j.thread == session_id)
}

/// Changes one task in place and saves it. `None` when there is no such task.
pub fn update(id: &str, f: impl FnOnce(&mut Job)) -> Option<Job> {
    let _g = LOCK.lock().unwrap();
    let mut jobs = load();
    let j = jobs.iter_mut().find(|j| j.id == id)?;
    f(j);
    j.updated = now();
    let out = j.clone();
    save(&jobs);
    Some(out)
}

/// Adds a step (not yet done).
pub fn add_step(id: &str, text: &str) -> Option<Job> {
    let text = text.trim().chars().take(200).collect::<String>();
    update(id, |j| j.steps.push(Step { text, done: false, finding: String::new(), at: now() }))
}

/// Marks the first unfinished step with this text (or, if `text` is empty, the first unfinished step) done, with a finding.
/// A step that wasn't listed is added as done.
pub fn finish_step(id: &str, text: &str, finding: &str) -> Option<Job> {
    let (text, finding) = (text.trim().chars().take(200).collect::<String>(), finding.trim().chars().take(600).collect::<String>());
    update(id, |j| {
        let at = now();
        match j.steps.iter_mut().find(|s| !s.done && (text.is_empty() || s.text == text)) {
            Some(s) => {
                s.done = true;
                s.finding = finding;
                s.at = at;
            }
            None => j.steps.push(Step { text, done: true, finding, at }),
        }
    })
}

/// Links something the task produced. The same target is listed once.
pub fn add_output(id: &str, out: Output) -> Option<Job> {
    update(id, |j| {
        if !j.outputs.iter().any(|o| o.target == out.target && o.kind == out.kind) {
            j.outputs.push(out);
        }
    })
}

/// Puts the task in Ready for you with a question and tap answers, and waits for your answer (`answer`).
/// Returns `None` if the task is stopped or the wait ends (24 h) without an answer.
pub async fn ask(id: &str, question: &str, choices: &[String]) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    WAITING.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_string(), tx);
    update(id, |j| {
        j.status = Status::NeedsYou;
        j.question = question.to_string();
        j.choices = choices.to_vec();
    });
    let got = tokio::time::timeout(std::time::Duration::from_secs(24 * 3600), rx).await.ok().and_then(|r| r.ok());
    WAITING.lock().unwrap().get_or_insert_with(HashMap::new).remove(id);
    update(id, |j| {
        if j.status == Status::NeedsYou {
            j.status = Status::Working;
        }
        j.question.clear();
        j.choices.clear();
    });
    got
}

/// Your answer to a task that is Ready for you. `false` when nothing is waiting on it.
pub fn answer(id: &str, choice: &str) -> bool {
    let tx = WAITING.lock().unwrap().get_or_insert_with(HashMap::new).remove(id);
    match tx {
        Some(tx) => tx.send(choice.to_string()).is_ok(),
        None => false,
    }
}

/// Registers a running task so it can be stopped.
pub fn track(id: &str, handle: tokio::task::AbortHandle) {
    RUNNING_TASKS.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_string(), handle);
}

/// Forgets a task that finished on its own.
pub fn untrack(id: &str) {
    RUNNING_TASKS.lock().unwrap().get_or_insert_with(HashMap::new).remove(id);
}

/// Stops a task: aborts it if it is running, and marks it Stopped. `false` if there is no open task with this id.
pub fn stop(id: &str) -> bool {
    if let Some(h) = RUNNING_TASKS.lock().unwrap().get_or_insert_with(HashMap::new).remove(id) {
        h.abort();
    }
    WAITING.lock().unwrap().get_or_insert_with(HashMap::new).remove(id);
    let mut stopped = false;
    update(id, |j| {
        if j.status.is_open() {
            j.status = Status::Stopped;
            j.note = "stopped by you".into();
            j.question.clear();
            j.choices.clear();
            stopped = true;
        }
    });
    stopped
}

/// Jobs a restart interrupted (queued or working), to run again.
pub fn unfinished() -> Vec<Job> {
    load().into_iter().filter(|j| matches!(j.status, Status::Queued | Status::Working | Status::NeedsYou) && j.kind == "staff").collect()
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
    let mut open: Vec<&Job> = jobs.iter().filter(|j| j.status.is_open()).collect();
    open.sort_by(|a, b| b.created.cmp(&a.created));
    let mut done: Vec<DoneEntry> = jobs
        .iter()
        .filter(|j| matches!(j.status, Status::Done | Status::Stopped) && j.updated >= midnight)
        .map(|j| DoneEntry { id: j.id.clone(), title: title_of(j), at: j.updated, kind: "job".into(), session_id: j.session_id.clone() })
        .collect();
    done.extend(decisions.iter().filter(|d| d.action == "done" && d.on == today).map(|d| DoneEntry { id: d.id.clone(), title: d.title.clone(), at: d.at, kind: "needs_you".into(), session_id: String::new() }));
    done.sort_by(|a, b| b.at.cmp(&a.at));
    serde_json::json!({ "date": today, "jobs": open, "done": done })
}

/// One task as the Tasks panel shows it.
pub fn task_json(j: &Job) -> serde_json::Value {
    serde_json::json!({
        "id": j.id, "source": "task", "kind": j.kind, "role": j.role, "title": title_of(j),
        "summary": if j.summary.is_empty() { j.note.clone() } else { j.summary.clone() },
        "status": j.status, "state": j.status.label(), "steps": j.steps, "outputs": outputs_json(&j.outputs),
        "question": j.question, "choices": j.choices, "session_id": j.session_id, "thread": j.thread,
        "created": j.created, "updated": j.updated,
    })
}

/// Outputs with a link to open each: a vault note opens in Obsidian, an address as itself.
fn outputs_json(outs: &[Output]) -> Vec<serde_json::Value> {
    outs.iter().map(|o| {
        let href = if o.target.starts_with("http://") || o.target.starts_with("https://") || o.target.starts_with('/') { o.target.clone() } else if o.kind == "note" { crate::needs_you::note_url(&o.target) } else { String::new() };
        serde_json::json!({ "kind": o.kind, "label": o.label, "target": o.target, "href": href })
    }).collect()
}

/// Needs-you items from the vault, shown as tasks that are Ready for you, with Done / Not now as tap answers.
pub fn needs_you_tasks(needs: &serde_json::Value) -> Vec<serde_json::Value> {
    needs["items"].as_array().map(|items| items.iter().map(|it| {
        let s = |k: &str| it[k].as_str().unwrap_or("").to_string();
        let summary = if s("next_action").is_empty() { s("why") } else { s("next_action") };
        serde_json::json!({
            "id": format!("needs:{}", s("id")), "source": "needs_you", "kind": "needs_you", "title": s("title"), "summary": summary,
            "status": "needs_you", "state": "Ready for you", "steps": [], "outputs": [],
            "question": "", "choices": ["Done", "Not now"], "meta": format!("{}{}", s("source"), if s("when").is_empty() { String::new() } else { format!(" · {}", s("when")) }),
            "needs_id": s("id"), "source_path": s("source_path"),
        })
    }).collect()).unwrap_or_default()
}

/// `GET /api/v1/tasks`: every open task (yours from the vault first, then Loki's, newest first) and what finished today.
pub fn tasks_view(jobs: &[Job], needs: &serde_json::Value, decisions: &[crate::needs_you::Decision], today: &str, midnight: u64) -> serde_json::Value {
    let mut open: Vec<&Job> = jobs.iter().filter(|j| j.status.is_open()).collect();
    open.sort_by(|a, b| (a.status != Status::NeedsYou).cmp(&(b.status != Status::NeedsYou)).then(b.created.cmp(&a.created)));
    let mut tasks: Vec<serde_json::Value> = open.into_iter().map(task_json).collect();
    let ready = tasks.iter().take_while(|t| t["status"] == "needs_you").count();
    let mut needs_tasks = needs_you_tasks(needs);
    // Loki's tasks that are Ready for you first, then the vault's, then the rest.
    let rest = tasks.split_off(ready);
    tasks.append(&mut needs_tasks);
    tasks.extend(rest);
    let finished: Vec<serde_json::Value> = jobs.iter().filter(|j| matches!(j.status, Status::Done | Status::Stopped) && j.updated >= midnight).map(task_json).collect();
    serde_json::json!({ "date": today, "tasks": tasks, "finished": finished, "done": view(jobs, decisions, today, midnight)["done"] })
}

/// A short title for a job: its title, or the first line of its task, cut to 80 characters.
pub fn title_of(j: &Job) -> String {
    if !j.title.trim().is_empty() {
        return j.title.trim().chars().take(80).collect();
    }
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
        Job { id: id.into(), session_id: "s1".into(), role: "researcher".into(), task: format!("Task {id}\nmore detail"), status, created, updated, note: String::new(), ..Default::default() }
    }

    #[test]
    fn old_saves_load_and_failed_reads_as_stopped() {
        let j: Job = serde_json::from_str(r#"{"id":"a","session_id":"s","role":"researcher","task":"t","status":"failed","created":1,"updated":1}"#).unwrap();
        assert_eq!(j.status, Status::Stopped);
        assert_eq!(j.kind, "staff");
        assert_eq!(Status::Queued.label(), "Working");
        assert_eq!(Status::NeedsYou.label(), "Ready for you");
    }

    #[test]
    fn tasks_view_puts_ready_for_you_first_and_shows_needs_you_items_as_tasks() {
        let mut ready = job("r", Status::NeedsYou, 5, 5);
        ready.question = "Which draft?".into();
        ready.choices = vec!["A".into(), "B".into()];
        let jobs = vec![job("w", Status::Working, 30, 30), ready, job("d", Status::Done, 1, 500)];
        let needs = serde_json::json!({"items": [{"id": "n1", "title": "Call the plumber", "next_action": "ring him", "source": "Backlog", "source_path": "30 - Backlog/Home/Call the plumber.md"}]});
        let v = tasks_view(&jobs, &needs, &[], "2026-12-22", 100);
        let ids: Vec<&str> = v["tasks"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["r", "needs:n1", "w"]);
        assert_eq!(v["tasks"][0]["state"], "Ready for you");
        assert_eq!(v["tasks"][0]["choices"], serde_json::json!(["A", "B"]));
        assert_eq!(v["tasks"][1]["choices"], serde_json::json!(["Done", "Not now"]));
        assert_eq!(v["tasks"][1]["summary"], "ring him");
        assert_eq!(v["finished"][0]["id"], "d");
    }

    #[test]
    fn steps_findings_outputs_questions_and_stop() {
        let file = std::env::temp_dir().join(format!("loki-tasks-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_file(&file);
        TEST_FILE.with(|f| *f.borrow_mut() = Some(file.clone()));
        let id = format!("t{}", now());
        upsert(&Job { id: id.clone(), session_id: "s".into(), role: "claude".into(), task: "Brief".into(), status: Status::Working, ..Default::default() });
        add_step(&id, "Read the notes");
        add_step(&id, "Draft the memo");
        let j = finish_step(&id, "Read the notes", "Three notes mention the date").unwrap();
        assert!(j.steps[0].done && j.steps[0].finding.contains("Three"));
        assert!(!j.steps[1].done);
        add_output(&id, Output { kind: "note".into(), label: "Memo".into(), target: "40 - Projects/Memo.md".into() });
        let j = add_output(&id, Output { kind: "note".into(), label: "Memo".into(), target: "40 - Projects/Memo.md".into() }).unwrap();
        assert_eq!(j.outputs.len(), 1, "listed once");
        assert!(!answer(&id, "A"), "nothing is waiting yet");
        assert!(stop(&id));
        assert_eq!(get(&id).unwrap().status, Status::Stopped);
        assert!(!stop(&id), "already stopped");
        let _ = std::fs::remove_file(&file);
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
