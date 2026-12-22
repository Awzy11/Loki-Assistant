//! The Start page (`/start`): a browser home page with an "Up next" row of links chosen by plain
//! rules, pinned link groups, and the Needs-you count.
//!
//! Everything here is local and rule-based, no model. The links and the rules that pick them live
//! in one editable file, `<config>/loki/start-links.toml`: groups of links, `[[rule]]`s that say
//! "when a signal mentions one of these words (or comes from this source), suggest these links",
//! and a `most_visited` list for when nothing matches. Signals come from the vault (Upcoming Events,
//! the week note, today's note), Needs-you, and Breach/Patch Watch.

use serde::{Deserialize, Serialize};

/// The links file. A missing or unreadable file gives the small built-in default.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct LinksFile {
    #[serde(default, rename = "group")]
    pub groups: Vec<Group>,
    #[serde(default, rename = "rule")]
    pub rules: Vec<Rule>,
    /// Link ids to show when no rule matches (or to fill the row up to four).
    #[serde(default)]
    pub most_visited: Vec<String>,
    /// The link to suggest beside an account named in a breach report (e.g. a password manager).
    #[serde(default)]
    pub password_manager: Option<String>,
    /// Your own machines: only these count as "offline" home lab alerts (phones and laptops come and go).
    #[serde(default)]
    pub servers: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Group {
    pub name: String,
    #[serde(default)]
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct Link {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Names a breach report would use for your account here ("Amazon", "Google"). Empty: breach news never brings it up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Rule {
    /// Short reason shown under the link, e.g. "School lecture".
    pub reason: String,
    /// Any of these words (case ignored, matched on word starts) in a signal's text.
    #[serde(default)]
    pub words: Vec<String>,
    /// Or any signal from one of these sources: "event", "week", "today", "task", "needs_you", "patch" (Patch Watch),
    /// "homelab" (home lab alerts). Breach Watch news never matches a rule: see `breach_links`.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Only for signals at most this many hours away (signals without a time always pass).
    #[serde(default)]
    pub within_hours: Option<f64>,
    /// Link ids to suggest, best first.
    pub links: Vec<String>,
}

/// One thing that might make a link worth opening now.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub text: String,
    pub source: &'static str,
    /// Hours from now until it happens; `None` for things with no time (tasks, alerts).
    pub hours_away: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UpNext {
    pub id: String,
    pub name: String,
    pub url: String,
    pub reason: String,
    pub score: i32,
    /// The link's place in its rule (0 = the rule's main link). Each rule's main link is shown
    /// before any rule's second one, so one busy event can't fill the whole row.
    #[serde(skip)]
    pub slot: usize,
}

pub const MAX_UP_NEXT: usize = 6;
pub const MIN_UP_NEXT: usize = 4;

/// How much a signal's source counts before timing: things waiting on you and alerts first.
fn source_weight(source: &str) -> i32 {
    match source {
        "homelab" => 75,
        "breach" | "patch" => 70,
        "needs_you" => 60,
        "today" => 55,
        "event" => 50,
        "week" => 40,
        "task" => 35,
        _ => 20,
    }
}

/// Sooner is higher: +40 within 3 h, +30 within 24 h, +10 within 3 days, nothing after.
fn time_bonus(hours: Option<f64>) -> i32 {
    match hours {
        None => 0,
        Some(h) if h <= 3.0 => 40,
        Some(h) if h <= 24.0 => 30,
        Some(h) if h <= 72.0 => 10,
        Some(_) => 0,
    }
}

/// True when `word` starts a word in `text` (so "pc-a" matches "Exercise A brief", "print" matches
/// "3D print", but "mol" does not match "molecule"... unless the rule says "mol" and the text has
/// "MOL"). Case is ignored.
pub fn mentions(text: &str, word: &str) -> bool {
    let (t, w) = (text.to_lowercase(), word.trim().to_lowercase());
    if w.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(i) = t[from..].find(&w) {
        let at = from + i;
        let before_ok = at == 0 || !t[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric());
        let end = at + w.len();
        let after_ok = end >= t.len() || !t[end..].chars().next().is_some_and(|c| c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        from = at + w.len().max(1);
        if from >= t.len() {
            break;
        }
    }
    false
}

fn rule_matches(rule: &Rule, s: &Signal) -> bool {
    // News about other companies' breaches says nothing about your own systems.
    if s.source == "breach" {
        return false;
    }
    if s.hours_away.is_some_and(|h| h < -1.0) {
        return false; // already over
    }
    if let (Some(limit), Some(h)) = (rule.within_hours, s.hours_away) {
        if h > limit {
            return false;
        }
    }
    rule.sources.iter().any(|src| src == s.source) || rule.words.iter().any(|w| mentions(&s.text, w))
}

fn find_link<'a>(file: &'a LinksFile, id: &str) -> Option<&'a Link> {
    file.groups.iter().flat_map(|g| g.links.iter()).find(|l| l.id == id)
}

fn short(text: &str, max: usize) -> String {
    let t = text.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    format!("{}…", t.chars().take(max - 1).collect::<String>().trim_end())
}

fn when_words(h: Option<f64>) -> String {
    match h {
        Some(h) if h <= 0.5 => " now".into(),
        Some(h) if h < 1.5 => " in 1 h".into(),
        Some(h) if h <= 24.0 => format!(" in {} h", h.round() as i64),
        Some(h) => format!(" in {} days", (h / 24.0).round() as i64),
        None => String::new(),
    }
}

/// The Up next row: every link a rule points at, scored by its best signal; then most-visited
/// links to fill up to four (or alone, when nothing matched). Ties keep the links file's order.
pub fn rank(signals: &[Signal], file: &LinksFile) -> Vec<UpNext> {
    let mut picked: Vec<UpNext> = Vec::new();
    let mut offer = |picked: &mut Vec<UpNext>, link: &Link, score: i32, slot: usize, reason: String| match picked.iter_mut().find(|p| p.id == link.id) {
        Some(p) if p.score >= score => {}
        Some(p) => {
            p.score = score;
            p.reason = reason;
            p.slot = p.slot.min(slot);
        }
        None => picked.push(UpNext { id: link.id.clone(), name: link.name.clone(), url: link.url.clone(), reason, score, slot }),
    };
    for s in signals {
        // A breach report counts only when it names an account you listed: that service, then your password manager.
        if s.source == "breach" {
            for (link, account) in breach_accounts(&s.text, file) {
                let reason = format!("Breach Watch names your {account} account: {}", short(&s.text, 50));
                offer(&mut picked, link, source_weight("breach"), 0, reason.clone());
                if let Some(pm) = file.password_manager.as_deref().and_then(|id| find_link(file, id)) {
                    offer(&mut picked, pm, source_weight("breach") - 2, 1, format!("Change the {account} password (Breach Watch)"));
                }
            }
            continue;
        }
        // A Patch Watch update for an app you link to brings up that app first.
        if s.source == "patch" {
            if let Some(link) = file.groups.iter().flat_map(|g| g.links.iter()).find(|l| mentions(&s.text, &l.name)) {
                offer(&mut picked, link, source_weight("patch"), 0, format!("Patch Watch: {}", short(&s.text, 60)));
            }
        }
        for rule in file.rules.iter().filter(|r| rule_matches(r, s)) {
            for (i, id) in rule.links.iter().enumerate() {
                let Some(link) = find_link(file, id) else { continue };
                // The rule's first link is its main one; later ones count slightly less.
                let score = source_weight(s.source) + time_bonus(s.hours_away) - i as i32 * 2;
                let reason = format!("{}{}: {}", rule.reason, when_words(s.hours_away), short(&s.text, 60));
                offer(&mut picked, link, score, i, reason);
            }
        }
    }
    // Main links first (by score), then second links, and so on; stable, so ties keep first-seen order.
    picked.sort_by(|a, b| a.slot.cmp(&b.slot).then(b.score.cmp(&a.score)));
    picked.truncate(MAX_UP_NEXT);
    // Nothing matched: a full row of most-visited links. Otherwise only enough to reach four.
    let want = if picked.is_empty() { MAX_UP_NEXT } else { MIN_UP_NEXT };
    for id in &file.most_visited {
        if picked.len() >= want {
            break;
        }
        if picked.iter().any(|p| &p.id == id) {
            continue;
        }
        if let Some(link) = find_link(file, id) {
            picked.push(UpNext { id: link.id.clone(), name: link.name.clone(), url: link.url.clone(), reason: "One you open often".into(), score: 0, slot: usize::MAX });
        }
    }
    picked
}

/// Links whose listed account names appear in a breach report, with the name that matched.
pub fn breach_accounts<'a>(text: &str, file: &'a LinksFile) -> Vec<(&'a Link, String)> {
    file.groups.iter().flat_map(|g| g.links.iter()).filter_map(|l| l.accounts.iter().find(|a| mentions(text, a)).map(|a| (l, a.clone()))).collect()
}

/// Home lab alerts from the network card's data: checks in a warning state, and your own servers that are offline.
pub fn homelab_signals(network: &serde_json::Value, servers: &[String]) -> Vec<Signal> {
    let mut out = Vec::new();
    for t in network["tiles"].as_array().into_iter().flatten().filter(|t| t["state"] == "warn") {
        let (label, value, sub) = (t["label"].as_str().unwrap_or(""), t["value"].as_str().unwrap_or(""), t["sub"].as_str().unwrap_or(""));
        let text = [label, value, sub].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(": ");
        out.push(Signal { text, source: "homelab", hours_away: None });
    }
    for d in network["devices"].as_array().into_iter().flatten().filter(|d| d["online"] == false) {
        let name = d["name"].as_str().unwrap_or("");
        if servers.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            out.push(Signal { text: format!("{name} is offline"), source: "homelab", hours_away: None });
        }
    }
    out
}

/// A Patch Watch note's title as the update it names: "Update — Home Assistant 2026.12.4" -> "Home Assistant 2026.12.4".
pub fn patch_title(file_name: &str) -> String {
    let t = file_name.trim_end_matches(".md");
    t.split_once(" — ").or_else(|| t.split_once(" - ")).map(|(_, r)| r).unwrap_or(t).trim().to_string()
}

// ---------- signals from the vault and Loki ----------

/// Minutes into the day from a leading or embedded 24-hour time like "0900", "09:00" or "1600–1700".
pub fn time_in(text: &str) -> Option<u32> {
    let re = regex::Regex::new(r"\b([01]\d|2[0-3]):?([0-5]\d)\b").ok()?;
    let c = re.captures(text)?;
    Some(c[1].parse::<u32>().ok()? * 60 + c[2].parse::<u32>().ok()?)
}

/// Hours from (`today`, `now_min`) to an event on `date` (its time from the text, else the start
/// of that day, so an all-day item today counts as now).
pub fn hours_until(today: &str, now_min: u32, date: &str, text: &str) -> Option<f64> {
    let days = crate::needs_you::days_between(today, date)?;
    let at = match time_in(text) {
        Some(m) => m as i64,
        None if days == 0 => now_min as i64,
        None => 0,
    };
    Some(((days * 24 * 60) + at - now_min as i64) as f64 / 60.0)
}

/// Dated events from a note with `### YYYY-MM-DD` headers (Upcoming Events; a week note that uses them).
pub fn dated_signals(text: &str, source: &'static str, today: &str, now_min: u32) -> Vec<Signal> {
    crate::needs_you::upcoming_events(text)
        .into_iter()
        .filter_map(|(date, line)| {
            let h = hours_until(today, now_min, &date, &line)?;
            (h >= -1.0 && h <= 24.0 * 7.0).then(|| Signal { text: crate::needs_you::clean_md(&line), source, hours_away: Some(h) })
        })
        .collect()
}

/// Today's note: open tasks (Today's 3 included) and the day's schedule lines with a time.
pub fn today_signals(day: &str, now_min: u32) -> Vec<Signal> {
    let mut out: Vec<Signal> = crate::needs_you::open_tasks(day).into_iter().map(|t| Signal { text: t.text, source: "today", hours_away: None }).collect();
    for (start, _end, kind, what) in crate::needs_you::focus_windows(day) {
        let h = (start as f64 - now_min as f64) / 60.0;
        if h >= -1.0 {
            out.push(Signal { text: format!("{kind} {what}").trim().to_string(), source: "today", hours_away: Some(h) });
        }
    }
    out
}

/// The links file: `<config>/loki/start-links.toml`, or the built-in default.
pub fn links_path() -> Option<std::path::PathBuf> {
    crate::paths::config_dir().map(|d| d.join("loki").join("start-links.toml"))
}

pub fn load_links() -> (LinksFile, bool) {
    let text = links_path().and_then(|p| std::fs::read_to_string(p).ok());
    match text.as_deref().map(toml::from_str::<LinksFile>) {
        Some(Ok(f)) => (f, true),
        Some(Err(e)) => {
            eprintln!("[loki-debug] start-links.toml didn't parse, using the default: {e}");
            (default_links(), false)
        }
        None => (default_links(), false),
    }
}

/// A plain starting point; copy `docs/start-links.example.toml` to the config folder to make it yours.
pub fn default_links() -> LinksFile {
    toml::from_str(DEFAULT_LINKS).unwrap_or_default()
}

const DEFAULT_LINKS: &str = include_str!("../../docs/start-links.example.toml");

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> LinksFile {
        toml::from_str(
            r#"
most_visited = ["mail", "maps", "tube", "news", "gh"]
[[group]]
name = "School"
links = [{ id = "sp", name = "SharePoint", url = "https://sp.example/" }, { id = "moodle", name = "Moodle", url = "https://moodle.example/" }]
[[group]]
name = "Work"
links = [{ id = "planner", name = "Planner", url = "https://planner.example/" }, { id = "teams", name = "Teams", url = "https://teams.example/" }, { id = "earth", name = "Earth", url = "https://earth.example/" }]
[[group]]
name = "Lab"
links = [{ id = "pihole", name = "Pi-hole", url = "https://dns.example/" }, { id = "netalert", name = "NetAlertX", url = "https://na.example/" }, { id = "beszel", name = "Beszel", url = "https://mon.example/" }, { id = "thm", name = "TryHackMe", url = "https://thm.example/" }, { id = "maker", name = "MakerWorld", url = "https://mw.example/" }, { id = "ha", name = "Home Assistant", url = "https://ha.example/" }]
[[group]]
name = "Everyday"
links = [{ id = "mail", name = "Mail", url = "https://mail.example/" }, { id = "maps", name = "Maps", url = "https://maps.example/" }, { id = "tube", name = "Video", url = "https://tube.example/" }, { id = "gh", name = "Code", url = "https://code.example/" }]
[[rule]]
reason = "Lecture"
words = ["lecture", "seminar"]
within_hours = 24
links = ["sp", "moodle"]
[[rule]]
reason = "Planning"
words = ["opt", "pc-a", "pc-b"]
links = ["planner", "teams", "earth"]
[[rule]]
reason = "Network"
words = ["patch", "breach"]
sources = ["breach"]
links = ["pihole", "netalert", "beszel"]
[[rule]]
reason = "Hacking practice"
words = ["tryhackme", "hackbot"]
links = ["thm"]
[[rule]]
reason = "3D print"
words = ["3d print", "print"]
links = ["maker", "ha"]
"#,
        )
        .unwrap()
    }

    fn sig(text: &str, source: &'static str, h: Option<f64>) -> Signal {
        Signal { text: text.into(), source, hours_away: h }
    }

    fn ids(v: &[UpNext]) -> Vec<&str> {
        v.iter().map(|u| u.id.as_str()).collect()
    }

    fn lab_file() -> LinksFile {
        let mut f = file();
        f.rules.retain(|r| r.reason != "Network");
        f.rules.push(Rule { reason: "Home lab".into(), sources: vec!["homelab".into()], links: vec!["pihole".into(), "netalert".into(), "beszel".into()], ..Default::default() });
        f.rules.push(Rule { reason: "Patch Watch".into(), sources: vec!["patch".into()], links: vec!["beszel".into()], ..Default::default() });
        f.groups.push(Group { name: "Accounts".into(), links: vec![
            Link { id: "amazon".into(), name: "Amazon".into(), url: "https://shop.example/".into(), accounts: vec!["Amazon".into()] },
            Link { id: "vault".into(), name: "Vaultwarden".into(), url: "https://vault.example/".into(), accounts: vec![] },
        ] });
        f.password_manager = Some("vault".into());
        f
    }

    #[test]
    fn breach_news_about_another_company_brings_up_nothing() {
        let f = lab_file();
        let up = rank(&[sig("Guitar Center: customer data breach exposes payment cards", "breach", None)], &f);
        assert!(up.iter().all(|u| u.score == 0), "only most-visited fill: {:?}", ids(&up));
        assert!(!ids(&up).iter().any(|i| ["pihole", "netalert", "beszel", "ha"].contains(i)));
    }

    #[test]
    fn breach_news_never_matches_rule_words_or_sources() {
        let mut f = lab_file();
        f.rules.push(Rule { reason: "Old breach rule".into(), words: vec!["breach".into(), "patch".into()], sources: vec!["breach".into()], links: vec!["pihole".into()], ..Default::default() });
        let up = rank(&[sig("Router maker breach: patch now", "breach", None)], &f);
        assert!(!ids(&up).contains(&"pihole"));
    }

    #[test]
    fn breach_naming_your_account_brings_up_that_site_and_the_password_manager() {
        let up = rank(&[sig("Amazon: seller accounts exposed", "breach", None)], &lab_file());
        assert_eq!(&ids(&up)[..2], ["amazon", "vault"]);
        assert!(up[0].reason.starts_with("Breach Watch names your Amazon account"), "{}", up[0].reason);
        assert_eq!(up[1].reason, "Change the Amazon password (Breach Watch)");
    }

    #[test]
    fn patch_watch_names_the_update_and_brings_up_the_app_it_is_for() {
        let up = rank(&[sig("Home Assistant 2026.12.4", "patch", None)], &lab_file());
        assert_eq!(ids(&up)[0], "ha");
        assert_eq!(up[0].reason, "Patch Watch: Home Assistant 2026.12.4");
        assert!(ids(&up).contains(&"beszel"));
        assert!(up.iter().filter(|u| u.score > 0).all(|u| u.reason.starts_with("Patch Watch: ")));
    }

    #[test]
    fn home_lab_alerts_bring_up_the_lab_tools_with_the_alert_as_reason() {
        let net = serde_json::json!({ "tiles": [
            { "label": "New-device watch", "value": "stopped", "sub": "NetAlertX", "state": "warn" },
            { "label": "Disk used", "value": "40%", "sub": "", "state": "info" } ],
            "devices": [ { "name": "homeserver", "online": false }, { "name": "my-phone", "online": false }, { "name": "loki-host", "online": true } ] });
        let s = homelab_signals(&net, &["homeserver".into(), "loki-host".into()]);
        assert_eq!(s.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["New-device watch: stopped: NetAlertX", "homeserver is offline"]);
        let up = rank(&s, &lab_file());
        assert_eq!(&ids(&up)[..3], ["pihole", "netalert", "beszel"]);
        assert_eq!(up[0].reason, "Home lab: New-device watch: stopped: NetAlertX");
    }

    #[test]
    fn patch_titles_drop_the_prefix() {
        assert_eq!(patch_title("Update — Home Assistant 2026.12.4.md"), "Home Assistant 2026.12.4");
        assert_eq!(patch_title("Patch — OpenSSH CVE-2026-1.md"), "OpenSSH CVE-2026-1");
    }

    #[test]
    fn every_reason_names_its_source_rule() {
        let f = lab_file();
        let up = rank(&[sig("Seminar 2", "event", Some(3.0)), sig("Home Assistant 2026.12.4", "patch", None), sig("Amazon: data exposed", "breach", None)], &f);
        for u in up.iter().filter(|u| u.score > 0) {
            assert!(["Lecture", "Patch Watch", "Breach Watch", "Change the"].iter().any(|p| u.reason.starts_with(p)), "{}", u.reason);
        }
    }

    #[test]
    fn lecture_in_the_next_day_brings_up_the_school_links() {
        let up = rank(&[sig("0900 Seminar 3: joint fires", "event", Some(14.0))], &file());
        assert_eq!(&ids(&up)[..2], ["sp", "moodle"]);
        assert!(up[0].reason.starts_with("Lecture in 14 h: 0900 Seminar 3"), "{}", up[0].reason);
    }

    #[test]
    fn lecture_more_than_a_day_out_does_not_count() {
        let up = rank(&[sig("Lecture: logistics", "event", Some(40.0))], &file());
        assert!(!ids(&up).contains(&"sp"));
    }

    #[test]
    fn planning_words_bring_up_planner_teams_and_earth_in_that_order() {
        let up = rank(&[sig("PC-B COA brief", "week", None)], &file());
        assert_eq!(&ids(&up)[..3], ["planner", "teams", "earth"]);
    }

    #[test]
    fn a_home_lab_alert_counts_by_its_source_even_without_the_words() {
        let up = rank(&[sig("Backup (restic): Check", "homelab", None)], &lab_file());
        assert_eq!(&ids(&up)[..3], ["pihole", "netalert", "beszel"]);
    }

    #[test]
    fn alerts_outrank_a_planning_item_and_sooner_outranks_later() {
        let up = rank(
            &[sig("OPT planning session", "event", Some(50.0)), sig("NetAlertX stopped", "homelab", None), sig("Seminar 4", "event", Some(2.0))],
            &lab_file(),
        );
        // Seminar in 2 h: 50 + 40 = 90. Home lab alert: 75. OPT in 50 h: 50 + 10 = 60.
        assert_eq!(&ids(&up)[..3], ["sp", "pihole", "planner"]);
    }

    #[test]
    fn each_matched_rule_gets_its_main_link_in_before_second_links() {
        let up = rank(&[sig("Seminar 7", "event", Some(2.0)), sig("PC-B brief", "event", Some(20.0)), sig("Hackbot task", "task", None)], &file());
        // Main links: sp 90, planner 80, thm 35; then second links: moodle 88, teams 78; then earth 76.
        assert_eq!(ids(&up), ["sp", "planner", "thm", "moodle", "teams", "earth"]);
    }

    #[test]
    fn row_holds_at_most_six() {
        let up = rank(&[sig("Seminar", "event", Some(1.0)), sig("Exercise A", "today", None), sig("NetAlertX stopped", "homelab", None), sig("3D print a bracket", "task", None)], &lab_file());
        assert_eq!(up.len(), MAX_UP_NEXT);
    }

    #[test]
    fn nothing_matched_shows_most_visited() {
        let up = rank(&[sig("Buy milk", "today", None)], &file());
        assert_eq!(ids(&up), ["mail", "maps", "tube", "gh"]); // "news" isn't a link, so it's skipped; up to six
        assert!(up.iter().all(|u| u.reason == "One you open often"));
    }

    #[test]
    fn a_short_row_is_filled_to_four_from_most_visited() {
        let up = rank(&[sig("TryHackMe: finish the Nmap room", "task", None)], &file());
        assert_eq!(ids(&up), ["thm", "mail", "maps", "tube"]);
    }

    #[test]
    fn a_link_appears_once_with_its_best_reason() {
        let up = rank(&[sig("OPT sync", "week", None), sig("OPT brief to the CG", "event", Some(2.0))], &file());
        assert_eq!(ids(&up).iter().filter(|i| **i == "planner").count(), 1);
        assert!(up[0].reason.contains("CG"), "{}", up[0].reason);
    }

    #[test]
    fn words_match_on_word_starts_only() {
        assert!(mentions("Print the bracket", "print"));
        assert!(mentions("Phase-A step 3", "phase-a"));
        assert!(mentions("Hackbot task", "hackbot"));
        assert!(!mentions("Blueprint review", "print"));
        assert!(!mentions("adopt a cat", "opt"));
        assert!(!mentions("anything", ""));
    }

    #[test]
    fn past_events_are_ignored() {
        let up = rank(&[sig("Seminar 1", "event", Some(-3.0))], &file());
        assert!(!ids(&up).contains(&"sp"));
    }

    #[test]
    fn unknown_link_ids_in_rules_are_skipped() {
        let mut f = file();
        f.rules[0].links.insert(0, "nope".into());
        let up = rank(&[sig("Seminar", "event", Some(1.0))], &f);
        assert_eq!(ids(&up)[0], "sp");
    }

    #[test]
    fn times_and_hours_from_vault_lines() {
        assert_eq!(time_in("0900 Car inspection"), Some(540));
        assert_eq!(time_in("Brief at 13:30"), Some(810));
        assert_eq!(time_in("Room 2500"), None);
        assert_eq!(hours_until("2026-12-22", 600, "2026-12-23", "0900 Seminar"), Some(23.0));
        assert_eq!(hours_until("2026-12-22", 600, "2026-12-22", "All-day item"), Some(0.0));
    }

    #[test]
    fn dated_signals_keep_the_coming_week_only() {
        let note = "## 2026-12\n\n### 2026-12-22 — Tuesday\n- 1600 Seminar\n\n### 2026-12-23 — Wednesday\n- 0900 OPT\n\n### 2027-01-20 — Wednesday\n- Far away\n";
        let s = dated_signals(note, "event", "2026-12-22", 600);
        assert_eq!(s.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["1600 Seminar", "0900 OPT"]);
        assert_eq!(s[0].hours_away, Some(6.0));
    }

    #[test]
    fn the_private_links_file_parses_when_present() {
        // ops/start-links.toml is private and absent from the public repo; check it only where it exists.
        let Ok(text) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ops/start-links.toml")) else { return };
        let f: LinksFile = toml::from_str(&text).expect("ops/start-links.toml parses");
        for r in &f.rules {
            for id in &r.links {
                assert!(find_link(&f, id).is_some(), "rule {} points at missing link {id}", r.reason);
            }
        }
        for id in &f.most_visited {
            assert!(find_link(&f, id).is_some(), "most_visited has missing link {id}");
        }
    }

    #[test]
    fn the_default_links_file_parses_and_its_rules_point_at_real_links() {
        let f = default_links();
        assert!(!f.groups.is_empty());
        for r in &f.rules {
            for id in &r.links {
                assert!(find_link(&f, id).is_some(), "rule {} points at missing link {id}", r.reason);
            }
        }
    }
}

/// Everything the page shows, from signals already gathered.
pub fn page(signals: &[Signal], needs_you: usize, file: &LinksFile, custom: bool) -> serde_json::Value {
    serde_json::json!({
        "up_next": rank(signals, file),
        "groups": file.groups,
        "needs_you": needs_you,
        "search": "https://search.brave.com/search?q=",
        "custom_links": custom,
    })
}
