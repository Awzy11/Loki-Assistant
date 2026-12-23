//! Context across Main and the space chats (phase 7 of `Loki-Main-Chat-Plan.md`), so a long chat doesn't lose track of
//! its tasks once it is trimmed. Off unless `[main] shared_context = true` (with `[main] enabled`).
//!
//! - **Task record:** each task keeps a short record (brief, steps, findings, outputs, result). The worker adds findings
//!   as it goes with `task_note` (C12). The space chat and Main read the record, not the whole thread.
//! - **Space summary:** one running summary per space, in `<data>/loki/space_summaries/<space>.md`, written only by the
//!   local model (C10) when a task in the space finishes. Main is handed the latest ones when they change.
//! - **Recall with a scope:** `recall_conversation` can search this chat (the default, C11), this space, or everything
//!   under Main (from Main only).
//! - **Money and Mail stay local:** their records and summaries are written on the local model only, and a cloud model
//!   only ever gets their names and counts. Private turns are never filed, so recall can't reach them either.

use std::collections::{HashMap, HashSet};

static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set once at start-up from `[main] shared_context`.
pub fn set_on(on: bool) {
    ON.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(std::sync::atomic::Ordering::Relaxed) && crate::main_chat::enabled()
}

/// The worker tool that adds a finding to its task's record. Offered only in a task's thread while this is on.
pub const TASK_NOTE: &str = "task_note";
const MAX_FINDINGS: usize = 20;
const MAX_FINDING: usize = 300;

/// Adds `finding` to `findings` (trimmed, capped). Returns false when it was empty or a repeat.
pub fn add_finding(findings: &mut Vec<String>, finding: &str) -> bool {
    let f: String = finding.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_FINDING).collect();
    if f.is_empty() || findings.iter().any(|x| *x == f) {
        return false;
    }
    findings.push(f);
    if findings.len() > MAX_FINDINGS {
        findings.remove(0);
    }
    true
}

/// A task is kept local when its space is Money or Mail, or it ran on the local model.
pub fn task_local(job: &crate::jobs::Job) -> bool {
    job.space.as_deref().and_then(crate::spaces::local_only).unwrap_or(false) || job.role == "local"
}

/// The task's record as text. For a cloud reader, a task kept local shows only its title and status.
pub fn render_record(job: &crate::jobs::Job, cloud: bool) -> String {
    let title = crate::jobs::title_of(job);
    let status = format!("{:?}", job.status).to_lowercase();
    if cloud && task_local(job) {
        return format!("Task \"{title}\" ({status}). It was kept on the local model, so its record isn't shown here.");
    }
    let mut out = vec![format!("Task \"{title}\" ({status})")];
    out.push(format!("Brief: {}", job.task.chars().take(600).collect::<String>()));
    let done: Vec<&str> = job.steps.iter().filter(|s| s.done).map(|s| s.text.as_str()).collect();
    if !done.is_empty() {
        out.push(format!("Steps: {}", done.iter().rev().take(8).rev().cloned().collect::<Vec<_>>().join("; ")));
    }
    if !job.findings.is_empty() {
        out.push("Findings:".into());
        out.extend(job.findings.iter().map(|f| format!("- {f}")));
    }
    if !job.outputs.is_empty() {
        out.push(format!("Outputs: {}", job.outputs.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if !job.summary.is_empty() {
        out.push(format!("Result: {}", job.summary));
    }
    if !job.question.is_empty() {
        out.push(format!("Open question: {}", job.question));
    }
    out.join("\n")
}

#[cfg(test)]
thread_local! {
    static TEST_DIR: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn dir() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_DIR.with(|f| f.borrow().clone()) {
        return Some(p);
    }
    crate::paths::data_dir().map(|d| d.join("loki").join("space_summaries"))
}

/// The space's running summary, if one was written.
pub fn read(space: &str) -> Option<String> {
    crate::spaces::local_only(space)?;
    std::fs::read_to_string(dir()?.join(format!("{space}.md"))).ok().filter(|s| !s.trim().is_empty())
}

/// Saves the space's summary (mode 600).
pub fn write(space: &str, text: &str) -> std::io::Result<()> {
    crate::spaces::local_only(space).ok_or_else(|| std::io::Error::other("unknown space"))?;
    let d = dir().ok_or_else(|| std::io::Error::other("no data dir"))?;
    std::fs::create_dir_all(&d)?;
    let p = d.join(format!("{space}.md"));
    let tmp = p.with_extension("md.tmp");
    std::fs::write(&tmp, text.trim())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(tmp, p)
}

pub const SUMMARY_PROMPT: &str = "You keep a running summary of one area of the user's life (a \"space\"). Rewrite the summary to take in the new task records. Keep what still matters, drop what is finished and no longer useful, and keep it under 150 words. Plain sentences, no headings. Write only the summary.";

/// What the local model is given to refresh a space's summary.
pub fn summary_input(label: &str, existing: Option<&str>, chat_summary: &str, records: &[String]) -> String {
    let mut s = format!("Space: {label}\n\n");
    if let Some(e) = existing.filter(|e| !e.trim().is_empty()) {
        s.push_str(&format!("Current summary:\n{}\n\n", e.trim()));
    }
    if !chat_summary.trim().is_empty() {
        s.push_str(&format!("The space chat so far, in brief:\n{}\n\n", chat_summary.trim()));
    }
    s.push_str("New task records:\n");
    for r in records {
        s.push_str(r);
        s.push_str("\n\n");
    }
    s
}

/// What Main is handed about its spaces: each space's summary, or for a cloud model, only the names and counts of the
/// spaces kept local. `waiting` is how many tasks in each space wait on the user.
pub fn brief_for_main(spaces: &[(String, Option<String>)], waiting: &HashMap<String, usize>, cloud: bool) -> String {
    let mut lines = Vec::new();
    for (k, sum) in spaces {
        let label = crate::spaces::label(k);
        let w = waiting.get(k).copied().unwrap_or(0);
        let wait = if w > 0 { format!(" ({w} waiting on the user)") } else { String::new() };
        if sum.is_none() && w == 0 {
            continue;
        }
        if cloud && crate::spaces::local_only(k) == Some(true) {
            lines.push(format!("- {label}{wait}: kept on the local model, so its summary isn't shown here."));
        } else if let Some(s) = sum {
            lines.push(format!("- {label}{wait}: {}", s.trim().replace('\n', " ")));
        } else if w > 0 {
            lines.push(format!("- {label}{wait}."));
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    format!("[Context: your spaces, in brief (from Loki, not typed by the user)\n{}\n]\n\n", lines.join("\n"))
}

/// Which recall reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scope {
    Chat,
    Space,
    Main,
}

impl Scope {
    pub fn parse(s: Option<&str>) -> Result<Scope, String> {
        match s.unwrap_or("chat") {
            "chat" | "" => Ok(Scope::Chat),
            "space" => Ok(Scope::Space),
            "main" | "all" => Ok(Scope::Main),
            other => Err(format!("unknown scope '{other}': use chat, space or main")),
        }
    }
}

/// The chats a recall from `me` may search. `space_root` is the space chat `me` is or sits under; `keep_local` the chats
/// a cloud model may not read. Recall across Main only works from Main.
pub fn recall_sessions(scope: Scope, me: &str, main: Option<&str>, space_root: Option<&str>, parents: &HashMap<String, String>, keep_local: &HashSet<String>, cloud: bool) -> Result<Vec<String>, String> {
    let mut ids: Vec<String> = match scope {
        Scope::Chat => return Ok(vec![me.to_string()]),
        Scope::Space => {
            let root = space_root.ok_or("this chat isn't in a space; use scope \"chat\"")?;
            std::iter::once(root.to_string()).chain(crate::main_chat::descendants(root, parents)).collect()
        }
        Scope::Main => {
            let m = main.filter(|m| *m == me).ok_or("only the main chat can recall across every chat")?;
            std::iter::once(m.to_string()).chain(crate::main_chat::descendants(m, parents)).collect()
        }
    };
    if cloud {
        ids.retain(|id| id == me || !keep_local.contains(id));
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// The space chat `me` is, or sits under (walking up the parent links).
pub fn space_root_of(me: &str, parents: &HashMap<String, String>, space_chats: &HashSet<String>) -> Option<String> {
    let mut cur = me.to_string();
    for _ in 0..8 {
        if space_chats.contains(&cur) {
            return Some(cur);
        }
        cur = parents.get(&cur)?.clone();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{Job, Status};

    #[test]
    fn off_by_default() {
        assert!(!on());
    }

    #[test]
    fn findings_are_capped_and_deduplicated() {
        let mut f = Vec::new();
        assert!(add_finding(&mut f, "  the  10K on 4 April  "));
        assert!(!add_finding(&mut f, "the 10K on 4 April"));
        assert!(!add_finding(&mut f, "   "));
        for i in 0..30 {
            add_finding(&mut f, &format!("note {i}"));
        }
        assert_eq!(f.len(), MAX_FINDINGS);
        assert_eq!(f.last().unwrap(), "note 29");
        assert!(add_finding(&mut f, &"x".repeat(1000)) && f.last().unwrap().len() == MAX_FINDING);
    }

    #[test]
    fn a_cloud_model_never_reads_a_money_or_mail_record() {
        let job = Job { id: "t".into(), title: "Sort spending".into(), task: "sort the card charges".into(), status: Status::Done, space: Some("money".into()), findings: vec!["Groceries were $412".into()], summary: "Spending is up 8%".into(), ..Default::default() };
        let cloud = render_record(&job, true);
        assert!(!cloud.contains("412") && !cloud.contains("8%") && !cloud.contains("card") && cloud.contains("kept on the local model"));
        let local = render_record(&job, false);
        assert!(local.contains("$412") && local.contains("Result: Spending is up 8%"));
        let fit = Job { space: Some("fitness".into()), role: "worker".into(), ..job.clone() };
        assert!(render_record(&fit, true).contains("$412"), "other spaces read in full");
        let ran_local = Job { space: None, role: "local".into(), ..job };
        assert!(render_record(&ran_local, true).contains("kept on the local model"));
    }

    #[test]
    fn main_gets_names_only_for_local_spaces_on_a_cloud_model() {
        let spaces = vec![("money".to_string(), Some("Balance is 1,234".to_string())), ("fitness".to_string(), Some("Training for a 10K".to_string())), ("news".to_string(), None)];
        let waiting = HashMap::from([("money".to_string(), 1)]);
        let cloud = brief_for_main(&spaces, &waiting, true);
        assert!(!cloud.contains("1,234") && cloud.contains("Money (1 waiting on the user): kept on the local model") && cloud.contains("10K"));
        assert!(!cloud.contains("News"), "a space with nothing to say is left out");
        let quiet_mail = brief_for_main(&[("mail".to_string(), None)], &HashMap::new(), true);
        assert_eq!(quiet_mail, "", "a local space with nothing to say is left out too");
        assert!(crate::conversation_log::strip_preamble(&format!("{cloud}hello")) == "hello", "hidden from the chat view");
        let local = brief_for_main(&spaces, &waiting, false);
        assert!(local.contains("1,234"));
        assert_eq!(brief_for_main(&[], &HashMap::new(), true), "");
    }

    #[test]
    fn recall_reaches_only_what_the_chat_may_read() {
        let p = HashMap::from([
            ("money".to_string(), "main".to_string()),
            ("fit".to_string(), "main".to_string()),
            ("task-m".to_string(), "money".to_string()),
            ("task-f".to_string(), "fit".to_string()),
            ("other".to_string(), "elsewhere".to_string()),
        ]);
        let local = HashSet::from(["money".to_string(), "task-m".to_string()]);
        let spaces = HashSet::from(["money".to_string(), "fit".to_string()]);
        assert_eq!(recall_sessions(Scope::Chat, "task-f", Some("main"), None, &p, &local, true).unwrap(), vec!["task-f"]);
        let root = space_root_of("task-f", &p, &spaces);
        assert_eq!(root.as_deref(), Some("fit"));
        assert_eq!(recall_sessions(Scope::Space, "task-f", Some("main"), root.as_deref(), &p, &local, true).unwrap(), vec!["fit", "task-f"]);
        assert_eq!(recall_sessions(Scope::Main, "main", Some("main"), None, &p, &local, true).unwrap(), vec!["fit", "main", "task-f"], "cloud: Money left out");
        assert_eq!(recall_sessions(Scope::Main, "main", Some("main"), None, &p, &local, false).unwrap().len(), 5);
        assert!(recall_sessions(Scope::Main, "fit", Some("main"), None, &p, &local, false).is_err(), "only Main reaches everything");
        assert!(recall_sessions(Scope::Space, "other", Some("main"), None, &p, &local, false).is_err());
        assert_eq!(recall_sessions(Scope::Space, "task-m", Some("main"), Some("money"), &p, &local, true).unwrap(), vec!["task-m"], "a cloud model in a Money task sees only itself");
        assert_eq!(Scope::parse(None).unwrap(), Scope::Chat, "C11: this chat by default");
        assert!(Scope::parse(Some("everything")).is_err());
    }

    #[test]
    fn summaries_are_stored_per_known_space() {
        let d = std::env::temp_dir().join(format!("loki-sc-{:x}", rand::random::<u64>()));
        TEST_DIR.with(|t| *t.borrow_mut() = Some(d.clone()));
        assert_eq!(read("fitness"), None);
        write("fitness", "Training for a 10K.\n").unwrap();
        assert_eq!(read("fitness").as_deref(), Some("Training for a 10K."));
        assert!(write("bank", "x").is_err());
        TEST_DIR.with(|t| *t.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(d);
    }
}
