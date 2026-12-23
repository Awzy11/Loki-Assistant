//! Tasks: the record behind the Tasks panel (Duet-style). A task is work Loki does for you away from the chat turn: a
//! background staff job, a cloud worker, a scheduled run or a check-in. It has a title and summary, steps (each finished
//! step can carry a finding), outputs (notes and files it wrote, pages it made), and one of Duet's four states:
//! Working (queued or running), Ready for you (it asks a question you answer with a tap), Stopped (blocked, cancelled or it
//! didn't finish) and Done. Needs-you items from the vault are shown as tasks too (`tasks_view`).
//!
//! Saved to `<data>/loki/jobs.json` (mode 600), so tasks survive a restart. The GPU box runs at most `[agent] local_background_jobs`
//! local tasks at once (default 2), and only one while the busy-gpu-box warning is on. Every safety rule applies to a task's
//! tools as in the chat.

use regex::Regex;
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
    /// An approval the task's thread is waiting on (the bridge request id), answered with Allow / Deny.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub approval: String,
    /// Three levels (`levels`): the space the task lives in; `None` is General, under Main. Old jobs have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// Three levels: the chat it was started from, when its thread reports to a space chat instead.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub started_from: String,
    /// Shared context (`shared_context`): what the worker noted as it went (`task_note`), for the task's record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<String>,
}

/// What a step for a tool call says: the tool's short name and, when it names one, the note, query or address.
pub fn describe_call(name: &str, input: &serde_json::Value) -> String {
    let short = name.rsplit("__").next().unwrap_or(name).replace('_', " ");
    let target = ["filepath", "path", "file_path", "query", "url", "title", "pattern_name", "host"].iter().find_map(|k| input.get(*k).and_then(|v| v.as_str())).map(|t| t.chars().take(70).collect::<String>());
    match target {
        Some(t) if !t.is_empty() => format!("{short}: {t}"),
        _ => short,
    }
}

/// Thread sessions that belong to a task (thread → task id), so the bus can update a task without reading the store per event.
static THREADS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn with_threads<R>(f: impl FnOnce(&mut HashMap<String, String>) -> R) -> R {
    let mut g = THREADS.lock().unwrap();
    let map = g.get_or_insert_with(|| load().into_iter().filter(|j| !j.thread.is_empty()).map(|j| (j.thread, j.id)).collect());
    f(map)
}

pub fn register_thread(thread: &str, id: &str) {
    with_threads(|m| m.insert(thread.to_string(), id.to_string()));
}

/// The task id whose thread is `session`, from memory.
pub fn task_of_thread(session: &str) -> Option<String> {
    with_threads(|m| m.get(session).cloned())
}

/// Called for every event on the bus: in a task's thread, a tool call becomes a step (finished when its result comes, with
/// the error as its finding if it failed), and an approval puts the task in Ready for you until it is answered.
pub fn observe(session: &str, ev: &crate::events::ChatEvent) {
    use crate::events::ChatEvent as E;
    if !matches!(ev, E::ToolStart { .. } | E::ToolResult { .. } | E::PermissionRequest { .. } | E::Resolved { .. }) {
        return;
    }
    let Some(id) = task_of_thread(session) else { return };
    match ev {
        E::ToolStart { id: call, name, input } => {
            if name.contains("__approve") {
                return;
            }
            let text = describe_call(name, input);
            update(&id, |j| j.steps.push(Step { text, done: false, finding: String::new(), at: now() }));
            CALLS.lock().unwrap().get_or_insert_with(HashMap::new).insert(call.clone(), id.clone());
        }
        E::ToolResult { id: call, content, is_error } => {
            if CALLS.lock().unwrap().get_or_insert_with(HashMap::new).remove(call).is_none() {
                return;
            }
            let finding = if *is_error { content.lines().next().unwrap_or("").trim_start_matches("error:").trim().chars().take(160).collect() } else { String::new() };
            update(&id, |j| {
                if let Some(s) = j.steps.iter_mut().rev().find(|s| !s.done) {
                    s.done = true;
                    s.finding = finding;
                    s.at = now();
                }
            });
        }
        E::PermissionRequest { id: req, tool, input } => {
            let draft = crate::bridge::is_draft_tool(tool);
            update(&id, |j| {
                j.status = Status::NeedsYou;
                j.approval = req.clone();
                if draft {
                    j.question = "A draft is ready: open the thread to check it, edit it and send.".into();
                    j.choices.clear();
                } else {
                    j.question = format!("Allow {}?", describe_call(tool, input));
                    j.choices = vec!["Allow".into(), "Deny".into()];
                }
            });
        }
        E::Resolved { id: req } => {
            update(&id, |j| {
                if &j.approval == req {
                    j.approval.clear();
                    j.question.clear();
                    j.choices.clear();
                    if j.status == Status::NeedsYou {
                        j.status = Status::Working;
                    }
                }
            });
        }
        _ => {}
    }
}

/// Tool calls in flight in task threads (call id → task id).
static CALLS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// How a worker's reply ends: a question for the user, with tap answers when it lists them on a last line
/// "Choices: A | B | C" or in brackets after the question ("…? (Joplin, Logseq or Trilium)"). `None` when the reply doesn't
/// end on a question. The last line counts as a question when it ends in "?", or when only a bracketed list, a closing
/// quote or emphasis follows its last "?".
pub fn ending_question(reply: &str) -> Option<(String, Vec<String>)> {
    let lines: Vec<&str> = reply.trim().lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let last = *lines.last()?;
    let (mut choices, rest) = match last.strip_prefix("Choices:").or_else(|| last.strip_prefix("**Choices:**")) {
        Some(c) => (c.split('|').map(|x| x.trim().trim_matches('*').to_string()).filter(|x| !x.is_empty()).take(4).collect::<Vec<_>>(), &lines[..lines.len() - 1]),
        None => (Vec::new(), &lines[..]),
    };
    let line = rest.last().copied().unwrap_or("");
    let plain = line.trim_end_matches(|c: char| c == '*' || c == '_' || c == '"' || c == '”' || c == '\'' || c.is_whitespace());
    let q = if plain.ends_with('?') {
        Some(plain.to_string())
    } else if let Some(i) = plain.rfind('?') {
        // Only a bracketed list of options may follow the question mark.
        let tail = plain[i + 1..].trim();
        let inner = tail.strip_prefix('(').and_then(|t| t.strip_suffix(')')).or_else(|| tail.strip_prefix('[').and_then(|t| t.strip_suffix(']')));
        match inner {
            Some(inner) if !inner.contains('(') => {
                if choices.is_empty() {
                    choices = split_options(inner);
                }
                Some(plain[..=i].trim().to_string())
            }
            _ => None,
        }
    } else {
        None
    };
    match q {
        Some(q) => Some((q.chars().take(300).collect(), choices)),
        None if !choices.is_empty() => Some((line.chars().take(300).collect(), choices)),
        None => None,
    }
}

/// "Joplin, Logseq, or Trilium" → three options (two to four short items, else none).
fn split_options(text: &str) -> Vec<String> {
    let parts: Vec<String> = text
        .split(|c| c == ',' || c == '/' || c == '|')
        .flat_map(|p| p.split(" or "))
        .map(|p| p.trim().trim_start_matches("or ").trim().trim_matches('*').to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if (2..=4).contains(&parts.len()) && parts.iter().all(|p| p.chars().count() <= 40) {
        parts
    } else {
        Vec::new()
    }
}

/// A short title for a task from its brief: the job itself, without polite or handoff openers ("Please do this in the
/// background:", "Hand this off as a task:", "Could you…"), at most 80 characters.
pub fn title_from(text: &str) -> String {
    let first = text.trim().lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut t = first.trim_start_matches('#').trim().to_string();
    // A lead-in before a colon that only says how to run it ("do this in the background:") gives way to what follows.
    if let Some((lead, rest)) = t.split_once(':') {
        let l = lead.to_lowercase();
        let meta = ["background", "hand", "task", "this chat", "for me", "please", "do this", "could you", "can you", "when you can", "quick job", "job"];
        if !rest.trim().is_empty() && lead.split_whitespace().count() <= 10 && meta.iter().any(|m| l.contains(m)) {
            t = rest.trim().to_string();
        }
    }
    // Polite and handoff phrases at the start, repeatedly ("Please could you, in the background, …").
    let leads = ["please ", "could you ", "can you ", "would you ", "kindly ", "in the background,", "in the background ", "as a task,", "as a task ", "hand this off ", "hand it off ", "do this ", "go ahead and ", "i'd like you to ", "i want you to ", "put together ", "make me ", "give me ", "write me ", "a ", "an "];
    loop {
        let low = t.to_lowercase();
        // An opener counts when followed by a space or a comma ("Could you, in the background, …").
        let hit = leads.iter().map(|l| l.trim_end_matches(|c: char| c == ',' || c == ' ')).find(|l| low.starts_with(*l) && low[l.len()..].starts_with(|c: char| c == ' ' || c == ','));
        match hit {
            Some(l) => t = t[l.len()..].trim_start_matches(|c: char| c == ',' || c.is_whitespace()).to_string(),
            None => break,
        }
    }
    // One sentence or clause: stop at the first full stop, question mark or semicolon, and drop trailing handoff words.
    let mut t: String = t.split(|c| c == '.' || c == '?' || c == ';').next().unwrap_or("").trim().to_string();
    for tail in [" in the background", " as a task", " for me", " please"] {
        if t.to_lowercase().ends_with(tail) {
            t.truncate(t.len() - tail.len());
        }
    }
    let t = t.trim().trim_end_matches(',');
    let mut out: String = t.chars().take(80).collect();
    if out.chars().count() == 80 {
        if let Some(i) = out.rfind(' ') {
            out.truncate(i);
        }
    }
    if let Some(c) = out.chars().next() {
        out = c.to_uppercase().collect::<String>() + &out[c.len_utf8()..];
    }
    if out.is_empty() { "Task".into() } else { out }
}

/// Whether the provider that answered a turn (`SentTurn::via`) is a model on the user's own machines: Ollama, or the
/// configured local model when that isn't a cloud one. `configured` / `configured_cloud` describe `Core::llm`.
pub fn via_is_local(via: &str, configured: &str, configured_cloud: bool) -> bool {
    let v = via.trim();
    v == "ollama" || v.starts_with("ollama") || (!configured_cloud && !v.is_empty() && v == configured)
}

/// Whether an engine id names a model on the user's own machines (gpu-box), so its tasks are labelled "local".
pub fn engine_is_local(engine: &str) -> bool {
    let e = engine.trim();
    e.starts_with("ollama:") || e == "configured" || e.starts_with("local")
}

/// Whether a chat message asks for work that will likely take more than a minute or several tool rounds: research across
/// several sources, a comparison, a write-up from pages or notes, or an explicit "in the background". Used to remind the
/// main chat to hand it to `start_task`. Quick questions, single lookups and routines are not long.
pub fn looks_long(message: &str) -> bool {
    let m = message.to_lowercase();
    if m.trim_start().starts_with('/') || m.split_whitespace().count() < 8 {
        return false;
    }
    let explicit = ["in the background", "background task", "hand it off", "hand this off", "hand off", "as a task", "while i", "keep this chat free", "so this chat stays free"];
    if explicit.iter().any(|k| m.contains(k)) {
        return true;
    }
    let work = ["summary", "summarize", "summarise", "compare", "comparing", "comparison", "research", "report", "write-up", "write up", "overview", "review of", "survey", "brief on", "analysis", "analyse", "analyze", "look into", "dig into", "go through"];
    let sources = ["web", "website", "websites", "pages", "docs", "documentation", "sources", "articles", "notes", "papers", "repos", "sites", "reviews"];
    let many = Regex::new(r"\b(three|four|five|six|several|multiple|all the|each of|[3-9]|\d{2})\b").expect("count");
    let has_work = work.iter().any(|k| m.contains(k));
    let has_sources = sources.iter().any(|k| Regex::new(&format!(r"\b{k}\b")).map(|r| r.is_match(&m)).unwrap_or(false));
    has_work && (has_sources || many.is_match(&m)) && (many.is_match(&m) || m.split_whitespace().count() >= 20)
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

/// Copies `jobs.json` into `dir` (a migration's backup folder). No file yet is fine.
pub fn backup_into(dir: &std::path::Path) -> std::io::Result<()> {
    match path() {
        Some(p) if p.exists() => std::fs::copy(p, dir.join("jobs.json")).map(|_| ()),
        _ => Ok(()),
    }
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

/// Removes a task (a suggestion you passed on: "Not now" leaves no record).
pub fn remove(id: &str) {
    let _g = LOCK.lock().unwrap();
    let mut jobs = load();
    jobs.retain(|j| j.id != id);
    save(&jobs);
}

/// A suggested task: shown in Needs you with Add / Not now. At most three wait at once; the same title is suggested once.
pub fn suggest(session_id: &str, title: &str, why: &str) -> Result<Job, String> {
    let title = title.trim().chars().take(100).collect::<String>();
    if title.is_empty() {
        return Err("give the suggestion a title".into());
    }
    let open: Vec<Job> = load().into_iter().filter(|j| j.kind == "suggestion" && j.status.is_open()).collect();
    if open.iter().any(|j| j.title.eq_ignore_ascii_case(&title)) {
        return Err("that is already suggested".into());
    }
    if open.len() >= 3 {
        return Err("three suggestions are already waiting: let the user get to those first".into());
    }
    let t = now();
    let job = Job { id: format!("sug-{t}-{:04x}", rand::random::<u16>()), session_id: session_id.to_string(), role: "suggestion".into(), task: why.trim().to_string(), status: Status::NeedsYou, created: t, updated: t, kind: "suggestion".into(), title, summary: why.trim().chars().take(240).collect(), choices: vec!["Add".into(), "Not now".into()], ..Default::default() };
    upsert(&job);
    Ok(job)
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

/// Adds Loki's tasks that wait on the user's answer to the front of a Needs-you list (`GET /api/v1/needs-you`), so the
/// Needs you page, the nav badge and the home card count and show them, not only the vault's items. Kind "loki_task";
/// `task_id`, `choices` and the thread `link` let the page answer it. A local-only question isn't quoted (see `finish_task_turn`).
pub fn add_waiting_tasks(needs: &mut serde_json::Value, jobs: &[Job]) {
    let mut waiting: Vec<&Job> = jobs.iter().filter(|j| j.status == Status::NeedsYou && j.kind != "suggestion").collect();
    waiting.sort_by(|a, b| b.updated.cmp(&a.updated));
    let items: Vec<serde_json::Value> = waiting
        .into_iter()
        .map(|j| {
            let why = if j.question.trim().is_empty() { "Loki has a question in the task's thread.".to_string() } else { j.question.clone() };
            serde_json::json!({
                "id": format!("task:{}", j.id), "title": title_of(j), "why": why, "source": "Loki task", "source_path": "",
                "kind": "loki_task", "score": 100, "when": null, "next_action": null,
                "link": if j.thread.is_empty() { serde_json::Value::Null } else { serde_json::json!(format!("/chat/{}", j.thread)) },
                "task_id": j.id, "choices": j.choices,
            })
        })
        .collect();
    if items.is_empty() {
        return;
    }
    let list = needs.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    // Never twice, if a list already carries them.
    let rest: Vec<serde_json::Value> = list.into_iter().filter(|i| i["kind"] != "loki_task").collect();
    if let Some(obj) = needs.as_object_mut() {
        obj.insert("items".into(), serde_json::Value::Array(items.into_iter().chain(rest).collect()));
    }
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

    #[test]
    fn waiting_tasks_join_the_needs_you_list() {
        let ask = Job { id: "task-1".into(), status: Status::NeedsYou, kind: "worker".into(), title: "List the apps".into(), thread: "session-9".into(), question: "Which one?".into(), choices: vec!["Joplin".into(), "Logseq".into()], updated: 5, ..Default::default() };
        let local = Job { id: "task-2".into(), status: Status::NeedsYou, kind: "worker".into(), title: "Private one".into(), updated: 9, ..Default::default() };
        let busy = Job { id: "task-3".into(), status: Status::Working, kind: "worker".into(), ..Default::default() };
        let sugg = Job { id: "sug-1".into(), status: Status::NeedsYou, kind: "suggestion".into(), ..Default::default() };
        let mut needs = serde_json::json!({ "date": "2026-12-22", "items": [{ "id": "a", "title": "Book the dentist", "kind": "task" }] });
        add_waiting_tasks(&mut needs, &[ask, local, busy, sugg]);
        let items = needs["items"].as_array().unwrap();
        assert_eq!(items.len(), 3, "{items:?}");
        assert_eq!(items[0]["task_id"], "task-2"); // newest first
        assert_eq!(items[0]["why"], "Loki has a question in the task's thread.");
        assert_eq!(items[1]["kind"], "loki_task");
        assert_eq!(items[1]["choices"], serde_json::json!(["Joplin", "Logseq"]));
        assert_eq!(items[1]["link"], "/chat/session-9");
        assert_eq!(items[2]["title"], "Book the dentist");
        // Adding again doesn't duplicate; nothing waiting leaves the list alone.
        let again = needs.clone();
        let mut twice = again.clone();
        add_waiting_tasks(&mut twice, &[Job { id: "task-1".into(), status: Status::NeedsYou, kind: "worker".into(), ..Default::default() }]);
        assert_eq!(twice["items"].as_array().unwrap().iter().filter(|i| i["kind"] == "loki_task").count(), 1);
        let mut plain = serde_json::json!({ "items": [] });
        add_waiting_tasks(&mut plain, &[]);
        assert_eq!(plain, serde_json::json!({ "items": [] }));
    }


    #[test]
    fn a_task_title_comes_from_the_brief() {
        assert_eq!(title_from("Please compare Joplin, Logseq and Trilium from their websites. Cover sync."), "Compare Joplin, Logseq and Trilium from their websites");
        assert_eq!(title_from("\n# research the School reading list\nthen draft"), "Research the School reading list");
        assert_eq!(title_from(""), "Task");
        assert!(title_from(&"word ".repeat(40)).chars().count() <= 80);
    }

    #[test]
    fn titles_skip_polite_and_handoff_openers() {
        let t = title_from("Please do this in the background: a one-page summary comparing three open-source note apps (Joplin, Logseq and Trilium) from their public websites or docs, covering sync, plugins, mobile apps and licence.");
        assert!(t.starts_with("One-page summary comparing three open-source note apps"), "{t}");
        assert!(t.chars().count() <= 80 && !t.ends_with(' '), "{t}");
        assert_eq!(title_from("Hand this off as a task: list the open RFIs by owner"), "List the open RFIs by owner");
        assert_eq!(title_from("Could you, in the background, draft the week plan?"), "Draft the week plan");
        assert_eq!(title_from("Summarise the School readings in the background"), "Summarise the School readings");
        // A colon that is part of the job stays.
        assert_eq!(title_from("Compare two options: rent or sell"), "Compare two options: rent or sell");
    }

    #[test]
    fn a_turn_on_gpu_box_is_local() {
        assert!(via_is_local("ollama", "ollama", false));
        assert!(via_is_local("openai_compatible", "openai_compatible", false));
        assert!(!via_is_local("openai_compatible", "openai_compatible", true));
        for v in ["claude-inference", "claude", "anthropic", "agy", "gemini", "", "system"] {
            assert!(!via_is_local(v, "ollama", false), "{v}");
        }
    }

    #[test]
    fn gpu_box_engines_are_local() {
        for e in ["configured", "ollama:gemma4-26b:shared", "local"] {
            assert!(engine_is_local(e), "{e}");
        }
        for e in ["", "auto", "claude:sonnet", "claude-code", "agy:gemini-3.1-pro-high"] {
            assert!(!engine_is_local(e), "{e}");
        }
    }

    #[test]
    fn long_asks_are_recognised_without_the_word_task() {
        for m in [
            "Could you put together a one-page summary comparing three open-source note apps — Joplin, Logseq and Trilium — from their public websites or docs? Cover sync, plugins, mobile apps and licence.",
            "Please do this in the background so this chat stays free: a summary of the Zotero plugins I use.",
            "Research the five best GPS modules for an SDR backpack and write up a comparison from their datasheets and reviews.",
            "Go through my training notes from the last six weeks and give me an overview of how my squat has moved.",
        ] {
            assert!(looks_long(m), "not long: {m}");
        }
        for m in [
            "What's the weather in Springfield?",
            "Summarize this note for me please.",
            "/eod",
            "Compare 3 and 5.",
            "Add milk to the shopping list and remind me at six to call the plumber about the leak.",
        ] {
            assert!(!looks_long(m), "long: {m}");
        }
    }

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

    #[test]
    fn a_reply_ending_on_a_question_becomes_ready_for_you_with_taps() {
        assert_eq!(ending_question("I found two flights.\nWhich one should I hold?\nChoices: Morning | Evening"), Some(("Which one should I hold?".into(), vec!["Morning".into(), "Evening".into()])));
        assert_eq!(ending_question("Done. The memo is in the vault."), None);
        assert_eq!(ending_question("Should I send it?"), Some(("Should I send it?".into(), vec![])));
        // The test job's ending: options in brackets after the question mark.
        assert_eq!(
            ending_question("Joplin\nLogseq\nTrilium\n\nWhich one would you like a deeper look at? (Joplin, Logseq, or Trilium)"),
            Some(("Which one would you like a deeper look at?".into(), vec!["Joplin".into(), "Logseq".into(), "Trilium".into()]))
        );
        assert_eq!(ending_question("Want the longer version? [Yes / No]"), Some(("Want the longer version?".into(), vec!["Yes".into(), "No".into()])));
        assert_eq!(ending_question("**Shall I save it to the vault?**"), Some(("**Shall I save it to the vault?".into(), vec![])));
        // A "?" earlier in a line that goes on is not a question to the user.
        assert_eq!(ending_question("Why does Logseq lag? Its sync is still being rebuilt."), None);
        assert_eq!(ending_question("See the FAQ (what is sync?) for more."), None);
    }

    #[test]
    fn steps_name_the_tool_and_its_target() {
        assert_eq!(describe_call("mcp__obsidian__obsidian_get_file_contents", &serde_json::json!({"filepath": "10 - Daily/2026-12-22.md"})), "obsidian get file contents: 10 - Daily/2026-12-22.md");
        assert_eq!(describe_call("simple_search", &serde_json::json!({"query": "Bahrain"})), "simple search: Bahrain");
    }

    #[test]
    fn a_threads_tool_calls_become_steps_and_its_approvals_wait_on_the_task() {
        use crate::events::ChatEvent as E;
        let file = std::env::temp_dir().join(format!("loki-tasks-obs-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_file(&file);
        TEST_FILE.with(|f| *f.borrow_mut() = Some(file.clone()));
        let (id, thread) = (format!("w{}", now()), format!("thread-{}", now()));
        upsert(&Job { id: id.clone(), session_id: "origin".into(), role: "worker".into(), task: "Brief".into(), status: Status::Working, kind: "worker".into(), thread: thread.clone(), ..Default::default() });
        register_thread(&thread, &id);
        observe(&thread, &E::ToolStart { id: "c1".into(), name: "simple_search".into(), input: serde_json::json!({"query": "Bahrain"}) });
        observe(&thread, &E::ToolResult { id: "c1".into(), content: "error: index offline".into(), is_error: true });
        let j = get(&id).unwrap();
        assert_eq!(j.steps.len(), 1);
        assert!(j.steps[0].done);
        assert_eq!(j.steps[0].finding, "index offline");
        observe(&thread, &E::PermissionRequest { id: "req-9".into(), tool: "delete_file".into(), input: serde_json::json!({"path": "a.md"}) });
        let j = get(&id).unwrap();
        assert_eq!((j.status.clone(), j.approval.as_str(), j.choices.clone()), (Status::NeedsYou, "req-9", vec!["Allow".to_string(), "Deny".to_string()]));
        observe(&thread, &E::Resolved { id: "req-9".into() });
        let j = get(&id).unwrap();
        assert_eq!(j.status, Status::Working);
        assert!(j.approval.is_empty() && j.choices.is_empty());
        observe("some-other-chat", &E::ToolStart { id: "c2".into(), name: "simple_search".into(), input: serde_json::json!({}) });
        assert_eq!(get(&id).unwrap().steps.len(), 1, "other conversations don't touch the task");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn suggestions_are_capped_and_not_repeated() {
        let file = std::env::temp_dir().join(format!("loki-tasks-sug-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_file(&file);
        TEST_FILE.with(|f| *f.borrow_mut() = Some(file.clone()));
        let a = suggest("s", "Book the race hotel", "race is in 3 weeks").unwrap();
        assert_eq!(a.choices, ["Add", "Not now"]);
        assert_eq!(a.status, Status::NeedsYou);
        assert!(suggest("s", "book the race hotel", "").is_err(), "same title");
        suggest("s", "Two", "").unwrap();
        suggest("s", "Three", "").unwrap();
        assert!(suggest("s", "Four", "").is_err(), "three wait at most");
        remove(&a.id);
        assert!(get(&a.id).is_none());
        let _ = std::fs::remove_file(&file);
    }
}
