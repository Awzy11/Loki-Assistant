//! Three levels, like Duet (phase 6 of `Loki-Main-Chat-Plan.md`): Main on top, one chat per space under it, and the
//! space's tasks under that chat.
//!
//! Off unless `[main] levels = true` (and `[main] enabled`). While off, nothing here changes how chats or tasks are
//! linked. The server owns which chat is each space's chat, in `<data>/loki/spaces.json` (space key → chat id), so every
//! device opens the same one; before this the browser kept it in `localStorage`.
//!
//! Plan picks used: C7 – a task lives in the space of the chat that started it; C8 – a task started with no space stays
//! under Main as "General"; C9 – on a computer, Threads is a tab in the right panel with a thin rail when it's closed.

use std::collections::{BTreeMap, HashMap};

static LEVELS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set once at start-up from `[main] levels`.
pub fn set_on(on: bool) {
    LEVELS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Three levels are on: `[main] levels` and `[main] enabled` are both set.
pub fn on() -> bool {
    LEVELS.load(std::sync::atomic::Ordering::Relaxed) && crate::main_chat::enabled()
}

#[cfg(test)]
thread_local! {
    static TEST_FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn path() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_FILE.with(|f| f.borrow().clone()) {
        return Some(p);
    }
    crate::paths::data_dir().map(|d| d.join("loki").join("spaces.json"))
}

/// Every space's chat, as the server records it. Unknown space keys in the file are ignored.
pub fn all() -> BTreeMap<String, String> {
    let Some(raw) = path().and_then(|p| std::fs::read_to_string(p).ok()) else { return BTreeMap::new() };
    let map: BTreeMap<String, String> = serde_json::from_str(&raw).unwrap_or_default();
    map.into_iter().filter(|(k, v)| crate::spaces::local_only(k).is_some() && !v.is_empty()).collect()
}

/// The chat recorded for `space`, if any.
pub fn chat_of(space: &str) -> Option<String> {
    all().remove(space)
}

/// The space whose chat `session_id` is, if it is one.
pub fn space_of_chat(session_id: &str) -> Option<String> {
    all().into_iter().find(|(_, v)| v == session_id).map(|(k, _)| k)
}

/// Records `session_id` as the chat of `space`. Refuses an unknown space. The file is written whole (mode 600).
pub fn set(space: &str, session_id: &str) -> std::io::Result<()> {
    if crate::spaces::local_only(space).is_none() {
        return Err(std::io::Error::other(format!("unknown space '{space}'")));
    }
    let mut map = all();
    map.insert(space.to_string(), session_id.to_string());
    write(&map)
}

fn write(map: &BTreeMap<String, String>) -> std::io::Result<()> {
    let p = path().ok_or_else(|| std::io::Error::other("no data dir"))?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(map)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(tmp, p)
}

/// Which space a new task belongs to (C7): the space of the chat that started it, or of the space chat it was started
/// from. `None` means "General", under Main (C8).
pub fn task_space(starter_space: Option<&str>, starter_is_space_chat_of: Option<&str>) -> Option<String> {
    starter_space.or(starter_is_space_chat_of).filter(|k| crate::spaces::local_only(k).is_some()).map(str::to_string)
}

/// The chat a task's thread reports to: its space's chat when three levels are on and the space has one, else the chat
/// that started it (today's behaviour).
pub fn task_parent(on: bool, space_chat: Option<&str>, starter: &str) -> String {
    match space_chat {
        Some(c) if on => c.to_string(),
        _ => starter.to_string(),
    }
}

/// The chats a space chat's or Main's Threads list shows: those whose parent is `root` (one level down).
pub fn children_of(root: &str, parents: &HashMap<String, String>) -> Vec<String> {
    let mut v: Vec<String> = parents.iter().filter(|(c, p)| *p == root && *c != root).map(|(c, _)| c.clone()).collect();
    v.sort();
    v
}

/// What the migration knows about a saved chat.
#[derive(Debug, Clone, Default)]
pub struct Chat {
    pub session_id: String,
    pub updated: u64,
    pub space: Option<String>,
    pub parent: Option<String>,
}

/// What it knows about a task.
#[derive(Debug, Clone, Default)]
pub struct Task {
    pub id: String,
    pub starter: String,
    pub thread: String,
    pub updated: u64,
    pub open: bool,
    pub space: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SpaceChat {
    pub space: String,
    pub session_id: String,
    /// "kept" (already the server's), "from_browser" (newest of what the browsers sent) or "from_chats" (a chat recorded in that space).
    pub how: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Relink {
    pub session_id: String,
    pub parent: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TaskMove {
    pub task_id: String,
    /// `None` = General, under Main.
    pub space: Option<String>,
    pub thread_parent: String,
}

/// Everything the migration would do. It never deletes or rewrites a chat's turns; it only sets links and fields.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Migration {
    pub space_chats: Vec<SpaceChat>,
    /// Space chats → Main, and other chats of a space → that space's chat.
    pub chats: Vec<Relink>,
    pub tasks: Vec<TaskMove>,
}

/// The migration plan (dry run first). Steps, as the plan says:
/// 1. Each space keeps the chat the server already has; else the newest chat the browsers sent for it; else the newest
///    chat recorded in that space. A space with none gets nothing (a chat is made when it is first opened).
/// 2. Space chats are linked to Main; the space's other chats go under its space chat.
/// 3. Tasks updated in the last `days`, or still open, take their starter chat's space (C7), else General (C8). Their
///    thread goes under the space chat, or stays under the starter.
pub fn plan_migration(chats: &[Chat], tasks: &[Task], current: &BTreeMap<String, String>, browser: &[(String, String)], main: &str, now: u64, days: u64) -> Migration {
    let by_id: HashMap<&str, &Chat> = chats.iter().map(|c| (c.session_id.as_str(), c)).collect();
    let mut space_chats = Vec::new();
    for (key, _) in crate::spaces::SPACES {
        let key = key.to_string();
        let kept = current.get(&key).filter(|id| by_id.contains_key(id.as_str()));
        let from_browser = browser.iter().filter(|(k, id)| *k == key && by_id.contains_key(id.as_str())).max_by_key(|(_, id)| by_id[id.as_str()].updated).map(|(_, id)| id.clone());
        let from_chats = chats.iter().filter(|c| c.space.as_deref() == Some(&key) && c.session_id != main).max_by_key(|c| c.updated).map(|c| c.session_id.clone());
        let pick = kept.map(|id| (id.clone(), "kept")).or(from_browser.map(|id| (id, "from_browser"))).or(from_chats.map(|id| (id, "from_chats")));
        if let Some((id, how)) = pick {
            space_chats.push(SpaceChat { space: key, session_id: id, how: how.into() });
        }
    }
    let chat_of: HashMap<&str, &str> = space_chats.iter().map(|s| (s.space.as_str(), s.session_id.as_str())).collect();
    let is_space_chat = |id: &str| space_chats.iter().find(|s| s.session_id == id).map(|s| s.space.clone());
    let browser_space: HashMap<&str, &str> = browser.iter().map(|(k, id)| (id.as_str(), k.as_str())).collect();
    let space_of = |c: &Chat| c.space.clone().or_else(|| browser_space.get(c.session_id.as_str()).map(|k| k.to_string()));
    let threads: std::collections::HashSet<&str> = tasks.iter().map(|t| t.thread.as_str()).collect();

    let mut relinks = Vec::new();
    for c in chats.iter().filter(|c| c.session_id != main && !threads.contains(c.session_id.as_str())) {
        if is_space_chat(&c.session_id).is_some() {
            if c.parent.as_deref() != Some(main) {
                relinks.push(Relink { session_id: c.session_id.clone(), parent: main.to_string(), why: "space chat → Main".into() });
            }
        } else if let Some(sc) = space_of(c).and_then(|k| chat_of.get(k.as_str()).copied()) {
            if c.parent.as_deref() != Some(sc) {
                relinks.push(Relink { session_id: c.session_id.clone(), parent: sc.to_string(), why: "another chat of that space → its space chat".into() });
            }
        }
    }
    let since = now.saturating_sub(days * 86_400);
    let mut moves = Vec::new();
    for t in tasks.iter().filter(|t| t.space.is_none() && (t.open || t.updated >= since)) {
        let starter = by_id.get(t.starter.as_str());
        let space = task_space(starter.and_then(|c| space_of(c)).as_deref(), is_space_chat(&t.starter).as_deref());
        let parent = task_parent(true, space.as_deref().and_then(|k| chat_of.get(k).copied()), &t.starter);
        moves.push(TaskMove { task_id: t.id.clone(), space, thread_parent: parent });
    }
    relinks.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    moves.sort_by(|a, b| a.task_id.cmp(&b.task_id));
    Migration { space_chats, chats: relinks, tasks: moves }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_file<T>(f: impl FnOnce() -> T) -> T {
        let d = std::env::temp_dir().join(format!("loki-levels-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&d).unwrap();
        TEST_FILE.with(|t| *t.borrow_mut() = Some(d.join("spaces.json")));
        let r = f();
        TEST_FILE.with(|t| *t.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(d);
        r
    }

    #[test]
    fn off_by_default() {
        assert!(!on());
    }

    #[test]
    fn one_chat_per_space_and_only_known_spaces() {
        with_file(|| {
            assert!(all().is_empty());
            set("money", "m1").unwrap();
            set("money", "m2").unwrap();
            assert_eq!(chat_of("money").as_deref(), Some("m2"), "one chat per space: the newest replaces it");
            assert!(set("bank", "x").is_err());
            assert_eq!(space_of_chat("m2").as_deref(), Some("money"));
            assert_eq!(space_of_chat("m1"), None);
        });
    }

    #[test]
    fn tasks_follow_their_starter_space_or_stay_general() {
        assert_eq!(task_space(Some("money"), None).as_deref(), Some("money"));
        assert_eq!(task_space(None, Some("mail")).as_deref(), Some("mail"));
        assert_eq!(task_space(None, None), None, "C8: General, under Main");
        assert_eq!(task_space(Some("bank"), None), None);
        assert_eq!(task_parent(true, Some("money-chat"), "starter"), "money-chat");
        assert_eq!(task_parent(false, Some("money-chat"), "starter"), "starter", "off: today's link");
        assert_eq!(task_parent(true, None, "starter"), "starter");
    }

    #[test]
    fn migration_plan() {
        let now = 100 * 86_400;
        let c = |id: &str, age: u64, space: Option<&str>, parent: Option<&str>| Chat { session_id: id.into(), updated: now - age * 86_400, space: space.map(Into::into), parent: parent.map(Into::into) };
        let chats = vec![
            c("main", 0, None, None),
            c("money-old", 9, Some("money"), Some("main")),
            c("money-new", 1, Some("money"), Some("main")),
            c("mail-1", 2, Some("mail"), None),
            c("fit-browser", 3, None, Some("main")),
            c("plain", 1, None, Some("main")),
            c("thread-a", 1, None, Some("money-old")),
            c("thread-b", 1, None, Some("plain")),
        ];
        let tasks = vec![
            Task { id: "task-a".into(), starter: "money-old".into(), thread: "thread-a".into(), updated: now - 86_400, open: false, space: None },
            Task { id: "task-b".into(), starter: "plain".into(), thread: "thread-b".into(), updated: now - 86_400, open: false, space: None },
            Task { id: "task-old".into(), starter: "plain".into(), thread: "thread-c".into(), updated: now - 60 * 86_400, open: false, space: None },
            Task { id: "task-open".into(), starter: "fit-browser".into(), thread: "thread-d".into(), updated: now - 60 * 86_400, open: true, space: None },
        ];
        let browser = vec![("fitness".to_string(), "fit-browser".to_string()), ("money".to_string(), "money-old".to_string())];
        let m = plan_migration(&chats, &tasks, &BTreeMap::new(), &browser, "main", now, 30);
        assert_eq!(
            m.space_chats,
            vec![
                SpaceChat { space: "money".into(), session_id: "money-old".into(), how: "from_browser".into() },
                SpaceChat { space: "fitness".into(), session_id: "fit-browser".into(), how: "from_browser".into() },
                SpaceChat { space: "mail".into(), session_id: "mail-1".into(), how: "from_chats".into() },
            ]
        );
        assert_eq!(
            m.chats,
            vec![
                Relink { session_id: "mail-1".into(), parent: "main".into(), why: "space chat → Main".into() },
                Relink { session_id: "money-new".into(), parent: "money-old".into(), why: "another chat of that space → its space chat".into() },
            ]
        );
        assert_eq!(
            m.tasks,
            vec![
                TaskMove { task_id: "task-a".into(), space: Some("money".into()), thread_parent: "money-old".into() },
                TaskMove { task_id: "task-b".into(), space: None, thread_parent: "plain".into() },
                TaskMove { task_id: "task-open".into(), space: Some("fitness".into()), thread_parent: "fit-browser".into() },
            ],
            "old finished tasks are left alone; open ones move whatever their age"
        );
        let kept = plan_migration(&chats, &tasks, &BTreeMap::from([("money".to_string(), "money-new".to_string())]), &browser, "main", now, 30);
        assert_eq!(kept.space_chats[0], SpaceChat { space: "money".into(), session_id: "money-new".into(), how: "kept".into() });
    }

    #[test]
    fn old_jobs_load_without_a_space() {
        let j: crate::jobs::Job = serde_json::from_str(r#"{"id":"task-1","session_id":"s","role":"worker","task":"x","status":"done","created":1,"updated":1}"#).unwrap();
        assert_eq!(j.space, None);
        assert!(j.started_from.is_empty());
        let out = serde_json::to_string(&j).unwrap();
        assert!(!out.contains("space") && !out.contains("started_from"), "old jobs are saved as before");
    }
}
