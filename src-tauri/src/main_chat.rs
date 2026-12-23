//! The main chat (Duet-style "one spot"): which chat it is, and how other chats link to it.
//!
//! Phase 1 of `Loki-Main-Chat-Plan.md`. Every chat can carry a `parent` and an `origin`
//! (`Core::note_origin`). New chats get the main chat as parent only once a main chat has been
//! chosen; with none chosen (the default) nothing is linked, so Loki behaves as before. Task
//! threads always get the chat that started them as parent. The backfill (`plan_backfill`) links
//! recent chats to the main chat; it is meant to be run as a dry run first.

use std::collections::HashMap;

/// How far back the backfill links chats (plan choice C5: 30 days).
pub const BACKFILL_DAYS: u64 = 30;

#[cfg(test)]
thread_local! {
    static TEST_FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn path() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_FILE.with(|f| f.borrow().clone()) {
        return Some(p);
    }
    crate::paths::data_dir().map(|d| d.join("loki").join("main.json"))
}

/// The main chat's id, if one has been chosen.
pub fn get() -> Option<String> {
    let raw = std::fs::read_to_string(path()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v["session_id"].as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Chooses (or with `None`, clears) the main chat. There is only ever one.
pub fn set(session_id: Option<&str>) -> std::io::Result<()> {
    let p = path().ok_or_else(|| std::io::Error::other("no data dir"))?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&serde_json::json!({ "session_id": session_id }))?)?;
    std::fs::rename(tmp, p)
}

/// Where a new chat came from, from the request: its space, else the kind of client (web, desktop, sidebar, cli…).
pub fn origin_of(space: Option<&str>, hint: Option<&str>, client_kind: &str) -> String {
    if let Some(k) = space.filter(|k| !k.is_empty()) {
        return format!("space:{k}");
    }
    let pick = hint.filter(|h| matches!(*h, "home" | "voice" | "sidebar" | "cli" | "manual")).unwrap_or(client_kind);
    if pick.is_empty() { "api".to_string() } else { pick.to_string() }
}

/// The parent a brand-new chat gets: none unless a main chat is chosen (plan choice C4: every front door attaches),
/// and never itself.
pub fn parent_for_new(main: Option<&str>, session_id: &str) -> Option<String> {
    main.filter(|m| *m != session_id).map(str::to_string)
}

/// What the backfill knows about one saved chat.
#[derive(Debug, Clone, Default)]
pub struct ChatFacts {
    pub session_id: String,
    pub updated: u64,
    pub parent: Option<String>,
    pub origin: Option<String>,
    pub space: Option<String>,
}

/// One change the backfill would make: only the new fields, nothing else in the chat.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Link {
    pub session_id: String,
    pub parent: String,
    pub origin: String,
}

/// The backfill: chats updated in the last `days` that have no parent yet get one. Task threads get the chat that
/// started them (from `jobs.json`); every other chat gets the main chat, with its origin guessed from its recorded space,
/// the space list the browser sent, or "manual". The main chat itself and older chats are left alone.
pub fn plan_backfill(chats: &[ChatFacts], task_threads: &HashMap<String, String>, browser_spaces: &HashMap<String, String>, main: &str, now: u64, days: u64) -> Vec<Link> {
    let since = now.saturating_sub(days * 86_400);
    let mut out: Vec<Link> = chats
        .iter()
        .filter(|c| c.parent.is_none() && c.session_id != main && c.updated >= since)
        .map(|c| {
            if let Some(starter) = task_threads.get(&c.session_id) {
                return Link { session_id: c.session_id.clone(), parent: starter.clone(), origin: "task".into() };
            }
            let origin = c.origin.clone().unwrap_or_else(|| match c.space.as_ref().or(browser_spaces.get(&c.session_id)) {
                Some(k) => format!("space:{k}"),
                None => "manual".into(),
            });
            Link { session_id: c.session_id.clone(), parent: main.to_string(), origin }
        })
        .collect();
    out.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_file<T>(f: impl FnOnce() -> T) -> T {
        let d = std::env::temp_dir().join(format!("loki-main-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&d).unwrap();
        TEST_FILE.with(|t| *t.borrow_mut() = Some(d.join("main.json")));
        let r = f();
        TEST_FILE.with(|t| *t.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(d);
        r
    }

    #[test]
    fn no_main_chat_by_default_and_one_at_a_time() {
        with_file(|| {
            assert_eq!(get(), None);
            set(Some("a")).unwrap();
            assert_eq!(get().as_deref(), Some("a"));
            set(Some("b")).unwrap();
            assert_eq!(get().as_deref(), Some("b"));
            set(None).unwrap();
            assert_eq!(get(), None);
        });
    }

    #[test]
    fn new_chats_link_only_when_a_main_chat_is_chosen() {
        assert_eq!(parent_for_new(None, "x"), None, "default: nothing changes");
        assert_eq!(parent_for_new(Some("main"), "x").as_deref(), Some("main"));
        assert_eq!(parent_for_new(Some("main"), "main"), None, "the main chat has no parent");
    }

    #[test]
    fn origins() {
        assert_eq!(origin_of(Some("money"), Some("home"), "web"), "space:money");
        assert_eq!(origin_of(None, Some("home"), "web"), "home");
        assert_eq!(origin_of(None, Some("evil"), "sidebar"), "sidebar", "unknown hints are ignored");
        assert_eq!(origin_of(None, None, ""), "api");
    }

    #[test]
    fn backfill_links_recent_chats_and_leaves_the_rest() {
        let now = 100 * 86_400;
        let c = |id: &str, age_days: u64| ChatFacts { session_id: id.into(), updated: now - age_days * 86_400, ..Default::default() };
        let mut money = c("money-chat", 2);
        money.space = Some("money".into());
        let mut linked = c("linked", 1);
        linked.parent = Some("other".into());
        let chats = vec![c("main", 0), c("recent", 3), c("old", 45), c("task-thread", 1), money, linked, c("news-chat", 5)];
        let threads = HashMap::from([("task-thread".to_string(), "recent".to_string())]);
        let browser = HashMap::from([("news-chat".to_string(), "news".to_string())]);
        let plan = plan_backfill(&chats, &threads, &browser, "main", now, BACKFILL_DAYS);
        let want = vec![
            Link { session_id: "money-chat".into(), parent: "main".into(), origin: "space:money".into() },
            Link { session_id: "news-chat".into(), parent: "main".into(), origin: "space:news".into() },
            Link { session_id: "recent".into(), parent: "main".into(), origin: "manual".into() },
            Link { session_id: "task-thread".into(), parent: "recent".into(), origin: "task".into() },
        ];
        assert_eq!(plan, want);
    }
}

// --- Phase 2: what the main chat can read ---

/// `[main]` in config.toml. Off by default: the main chat's tools aren't offered anywhere until it is turned on.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct MainConfig {
    pub enabled: bool,
    /// Phase 6: Main → one chat per space → the space's tasks (`levels`). Needs `enabled` too.
    pub levels: bool,
    /// Phase 7: task records, space summaries and recall across chats (`shared_context`). Needs `enabled` too.
    pub shared_context: bool,
}

static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set once at start-up from `[main] enabled`.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The main chat's tools are offered in this chat: the feature is on and this is the main chat (never a task's thread).
pub fn tools_on(session_id: &str) -> bool {
    enabled() && get().as_deref() == Some(session_id) && crate::jobs::task_of_thread(session_id).is_none()
}

/// The names of the main chat's own tools, so they can be left out everywhere else.
pub const TOOLS: &[&str] = &["chats_list", "chat_summary", "chat_read", "chat_post", "chat_close"];

/// Every chat under `main`, at any depth (main → chat → task thread). The main chat itself isn't in it.
pub fn descendants(main: &str, parents: &HashMap<String, String>) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let mut grew = true;
    while grew {
        grew = false;
        for (child, parent) in parents {
            if child != main && !out.contains(child) && (parent == main || out.contains(parent)) {
                out.insert(child.clone());
                grew = true;
            }
        }
    }
    out
}

/// One chat as the main chat sees it in `chats_list`.
#[derive(Debug, Clone, Default)]
pub struct ChildView {
    pub session_id: String,
    pub title: String,
    pub origin: String,
    pub space: Option<String>,
    pub updated: u64,
    pub turns: usize,
    pub closed: bool,
    pub keep_local: bool,
    pub waiting: bool,
    pub open_tasks: usize,
}

pub fn render_list(children: &[ChildView]) -> String {
    if children.is_empty() {
        return "No chats report to the main chat yet.".to_string();
    }
    let mut lines = vec![format!("{} chat(s) report to the main chat, newest first:", children.len())];
    for c in children {
        let mut tags = vec![c.origin.clone()];
        if c.keep_local {
            tags.push("kept local".into());
        }
        if c.waiting {
            tags.push("waiting on the user".into());
        }
        if c.open_tasks > 0 {
            tags.push(format!("{} open task(s)", c.open_tasks));
        }
        tags.push(if c.closed { "closed".into() } else { "open".into() });
        let when = if c.updated > 0 { crate::conversation_log::date_format_at(c.updated as i64, "%a %d %b %H:%M") } else { "earlier".into() };
        lines.push(format!("- {} — \"{}\" · {} turns · last {} · {}", c.session_id, c.title, c.turns, when, tags.join(" · ")));
    }
    lines.join("\n")
}

/// What a read tool returns for a chat. A chat kept local (Money, Mail, or `/exit`) shows only its title and status to a cloud
/// model, and private turns are always left out for one (plan choice C1: metadata only). A local model reads it in full.
pub fn render_read(title: &str, turns: &[(String, String)], private: &[usize], summary: &str, cloud: bool, keep_local: bool, last: usize) -> String {
    if cloud && keep_local {
        return format!("\"{title}\": {} turns. This chat is kept on the local model, so its text isn't shown here.", turns.len());
    }
    let from = turns.len().saturating_sub(last);
    let mut out = vec![format!("\"{title}\" ({} turns{}):", turns.len(), if from > 0 { format!(", last {}", turns.len() - from) } else { String::new() })];
    if from > 0 && !summary.trim().is_empty() {
        out.push(format!("Earlier, in brief: {}", summary.trim()));
    }
    for (i, (role, text)) in turns.iter().enumerate().skip(from) {
        let who = if role == "user" { "User" } else { "Loki" };
        if cloud && private.contains(&i) {
            out.push(format!("{who}: (a private exchange that stayed on this machine is not shown)"));
        } else {
            out.push(format!("{who}: {}", text.trim()));
        }
    }
    out.join("\n")
}

/// Where a one-line report about `from` goes: the main chat, if the feature is on, one is chosen, and `from` is under it.
pub fn report_target(enabled: bool, main: Option<&str>, from: &str, from_is_child: bool) -> Option<String> {
    main.filter(|m| enabled && *m != from && from_is_child).map(str::to_string)
}

#[cfg(test)]
mod read_tests {
    use super::*;

    #[test]
    fn descendants_follow_the_tree_and_nothing_else() {
        let p = HashMap::from([
            ("a".to_string(), "main".to_string()),
            ("t".to_string(), "a".to_string()),
            ("x".to_string(), "other".to_string()),
            ("main".to_string(), "main".to_string()),
        ]);
        let d = descendants("main", &p);
        assert!(d.contains("a") && d.contains("t"));
        assert!(!d.contains("x") && !d.contains("main"));
    }

    #[test]
    fn tools_are_off_by_default() {
        assert!(!enabled());
        assert!(!tools_on("anything"));
    }

    #[test]
    fn a_cloud_model_never_reads_a_local_chat_or_private_turns() {
        let turns = vec![("user".to_string(), "Balance on checking?".to_string()), ("assistant".to_string(), "$1,234".to_string())];
        let money = render_read("Money", &turns, &[], "", true, true, 20);
        assert!(!money.contains("1,234") && !money.contains("checking") && money.contains("kept on the local model"));
        let local_reads = render_read("Money", &turns, &[], "", false, true, 20);
        assert!(local_reads.contains("$1,234"), "the local model reads it in full");
        let mixed = render_read("Chat", &turns, &[1], "", true, false, 20);
        assert!(!mixed.contains("1,234") && mixed.contains("Balance on checking?") && mixed.contains("private exchange"));
        let short = render_read("Chat", &turns, &[], "they talked about money", false, false, 1);
        assert!(short.contains("in brief") && !short.contains("Balance"));
    }

    #[test]
    fn reports_go_up_only_when_on_and_from_a_child() {
        assert_eq!(report_target(true, Some("m"), "c", true).as_deref(), Some("m"));
        assert_eq!(report_target(false, Some("m"), "c", true), None, "off by default: nothing is posted");
        assert_eq!(report_target(true, None, "c", true), None);
        assert_eq!(report_target(true, Some("m"), "m", true), None, "the main chat doesn't report to itself");
        assert_eq!(report_target(true, Some("m"), "other", false), None);
    }

    #[test]
    fn list_shows_status() {
        let s = render_list(&[ChildView { session_id: "c1".into(), title: "Shed".into(), origin: "home".into(), turns: 4, keep_local: true, waiting: true, open_tasks: 1, ..Default::default() }]);
        assert!(s.contains("c1") && s.contains("kept local") && s.contains("waiting on the user") && s.contains("1 open task"));
    }
}
