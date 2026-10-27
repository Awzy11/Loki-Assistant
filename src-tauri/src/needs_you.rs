//! "Needs you": a short, ranked list of what deserves the owner's attention now, built from the
//! vault (today's note, the week's Active items, Upcoming Events, backlog next actions) and Loki's
//! own queue (fixes waiting for review). Ranking is plain rules, computed on this server, and uses
//! his own Starting state to show fewer items on harder days (Low-Capacity Protocol). Decisions
//! (done / defer / not now, with an optional reason and a thumbs rating) are stored in
//! `~/.local/share/loki/needs_you.json` and appended to the vault's `needs-you-findings.md`.

use crate::obsidian::ObsidianClient;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// Why it is on the list — the source and how fresh it is, in calm words.
    pub why: String,
    pub source: String,
    pub source_path: String,
    pub kind: String,
    pub score: i32,
    pub when: Option<String>,
    pub next_action: Option<String>,
    /// One calm sentence from the local model on why this is worth attention today (filled in later).
    pub blurb: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Clock {
    pub date: String,
    pub weekday: String,
    pub iso_week: String,
    pub minutes: u32,
}

pub fn clock() -> Clock {
    let f = crate::conversation_log::date_format("%Y-%m-%d|%a|%G-W%V|%H%M").unwrap_or_default();
    let p: Vec<&str> = f.split('|').collect();
    let hm: u32 = p.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
    Clock {
        date: p.first().unwrap_or(&"1970-01-01").to_string(),
        weekday: p.get(1).unwrap_or(&"").to_string(),
        iso_week: p.get(2).unwrap_or(&"").to_string(),
        minutes: hm / 100 * 60 + hm % 100,
    }
}

// ---------- small date helpers ----------

fn ymd(date: &str) -> Option<(i64, i64, i64)> {
    let mut it = date.split('-').map(|v| v.parse::<i64>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Whole days from `from` to `to` (both `YYYY-MM-DD`); `None` if either doesn't parse.
pub fn days_between(from: &str, to: &str) -> Option<i64> {
    let (a, b) = (ymd(from)?, ymd(to)?);
    Some(days_from_civil(b.0, b.1, b.2) - days_from_civil(a.0, a.1, a.2))
}

// ---------- parsing the notes ----------

/// `key: value` lines of the leading `---` block, values as raw text (empty = unset).
pub fn frontmatter(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let t = text.trim_start_matches('\n');
    let Some(rest) = t.strip_prefix("---\n") else { return out };
    let Some(end) = rest.find("\n---") else { return out };
    for line in rest[..end].lines() {
        if let Some((k, v)) = line.split_once(':') {
            out.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let Some(start) = text.find(heading) else { return "" };
    let rest = &text[start + heading.len()..];
    let end = rest.find("\n## ").or_else(|| rest.find("\n---")).unwrap_or(rest.len());
    &rest[..end]
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub section: String,
    pub text: String,
    pub mit: bool,
}

/// Unchecked top-level tasks under `## Tasks`, with their `### Section` and whether they're tagged MIT.
pub fn open_tasks(text: &str) -> Vec<Task> {
    let body = section(text, "\n## Tasks");
    let mut sec = String::new();
    let mut out = Vec::new();
    for line in body.lines() {
        if let Some(h) = line.strip_prefix("### ") {
            sec = h.trim().to_string();
        } else if let Some(t) = line.strip_prefix("- [ ] ") {
            let clean = clean_md(t);
            if clean.to_lowercase().starts_with("heads-up") {
                continue;
            }
            out.push(Task { section: sec.clone(), mit: t.contains("MIT"), text: clean });
        }
    }
    out
}

/// Today's 3 as plain text (empty slots dropped).
pub fn todays_three(text: &str) -> Vec<String> {
    section(text, "## Today's 3")
        .lines()
        .filter_map(|l| {
            let (n, rest) = l.split_once(". ")?;
            n.trim().chars().all(|c| c.is_ascii_digit()).then(|| clean_md(rest))
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Items of the week note's "Active this sprint" list.
pub fn active_items(text: &str) -> Vec<String> {
    let Some(start) = text.find("**Active this sprint:**") else { return Vec::new() };
    let rest = &text[start..];
    let end = rest.find("\n###").unwrap_or(rest.len());
    rest[..end]
        .lines()
        .skip(1)
        .filter_map(|l| {
            let (n, r) = l.split_once(". ")?;
            n.trim().chars().all(|c| c.is_ascii_digit()).then(|| r.trim().to_string())
        })
        .filter(|s| !s.starts_with("*(left open"))
        .collect()
}

/// `(date, bullet text)` for the `### YYYY-MM-DD — Day` blocks of Upcoming Events.
pub fn upcoming_events(text: &str) -> Vec<(String, String)> {
    let head = Regex::new(r"^### (\d{4}-\d{2}-\d{2})").unwrap();
    let mut date: Option<String> = None;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(c) = head.captures(line) {
            date = Some(c[1].to_string());
        } else if line.starts_with('#') {
            date = None;
        } else if let (Some(d), Some(b)) = (&date, line.strip_prefix("- ")) {
            out.push((d.clone(), clean_md(b)));
        }
    }
    out
}

/// `(start_min, end_min, type, assigned)` rows of today's Focus Windows table.
pub fn focus_windows(text: &str) -> Vec<(u32, u32, String, String)> {
    let range = Regex::new(r"(\d{4})\s*[–-]\s*(\d{4})").unwrap();
    section(text, "## Focus Windows")
        .lines()
        .filter(|l| l.starts_with('|'))
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            let c = range.captures(cells.get(1)?)?;
            let m = |s: &str| s.parse::<u32>().ok().map(|v| v / 100 * 60 + v % 100);
            Some((m(&c[1])?, m(&c[2])?, clean_md(cells.get(2)?), clean_md(cells.get(3)?)))
        })
        .collect()
}

/// Wikilinks, bold/italic marks and extra spaces removed; the text a person reads.
pub fn clean_md(s: &str) -> String {
    let link = Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").unwrap();
    let s = link.replace_all(s, |c: &regex::Captures| c.get(2).map(|m| m.as_str()).unwrap_or(&c[1]).to_string());
    let s = s.replace(['*', '`'], "");
    let s = Regex::new(r"\(MIT[^)]*\)").unwrap().replace_all(&s, "").to_string();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn wikilinks(s: &str) -> Vec<String> {
    Regex::new(r"\[\[([^\]|]+)").unwrap().captures_iter(s).map(|c| c[1].trim().to_string()).collect()
}

fn words(s: &str) -> std::collections::HashSet<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3).map(str::to_string).collect()
}

/// Two titles about the same thing (half of the shorter one's words are shared).
pub fn similar(a: &str, b: &str) -> bool {
    let (wa, wb) = (words(a), words(b));
    let n = wa.len().min(wb.len());
    n > 0 && wa.intersection(&wb).count() * 2 >= n
}

fn fnv(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Titles stay one readable line: cut at a word boundary near 110 characters.
fn shorten(title: &str) -> String {
    if title.chars().count() <= 110 {
        return title.to_string();
    }
    let cut: String = title.chars().take(110).collect();
    let cut = cut.rsplit_once(' ').map(|(a, _)| a.to_string()).unwrap_or(cut);
    format!("{}…", cut.trim_end_matches([':', ',', ' ', '·', '—', '-']))
}

fn item(kind: &str, title: &str, why: String, source: &str, path: &str, score: i32) -> Item {
    let title = &shorten(title);
    Item {
        id: fnv(&format!("{path}|{title}")),
        title: title.to_string(),
        why,
        source: source.to_string(),
        source_path: path.to_string(),
        kind: kind.to_string(),
        score,
        when: None,
        next_action: None,
        blurb: None,
    }
}

// ---------- learning from past decisions ----------

/// Nudges scores from what the owner did with the same (or a similar) item before: set aside three or
/// more times in three weeks → lower, with a gentle note; a recent 👎 → lower; a recent 👍 → higher.
pub fn adjust(items: &mut [Item], decisions: &[Decision], today: &str) {
    for it in items.iter_mut() {
        let related: Vec<&Decision> = decisions.iter().filter(|d| d.id == it.id || similar(&d.title, &it.title)).collect();
        let mut days_set_aside: Vec<&str> = related
            .iter()
            .filter(|d| matches!(d.action.as_str(), "defer" | "not_now") && days_between(&d.on, today).map(|n| (0..=21).contains(&n)).unwrap_or(false))
            .map(|d| d.on.as_str())
            .collect();
        days_set_aside.sort();
        days_set_aside.dedup();
        if days_set_aside.len() >= 3 {
            it.score -= 15;
            it.why = format!("{} — set aside {} times in the last three weeks, so still worth wanting?", it.why, days_set_aside.len());
        }
        let latest = related.iter().filter(|d| !d.rating.is_empty() && days_between(&d.on, today).map(|n| (0..=14).contains(&n)).unwrap_or(false)).max_by_key(|d| d.on.clone());
        match latest.map(|d| d.rating.as_str()) {
            Some("down") => it.score -= 25,
            Some("up") => it.score += 10,
            _ => {}
        }
    }
}

// ---------- briefings: passive cards (today's shape, the week, news, signals, leads) ----------

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub head: String,
    pub text: String,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Briefing {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub blurb: String,
    pub pill: String,
    pub link: Option<String>,
    pub source_path: String,
    pub rows: Vec<Row>,
}

fn row(head: &str, text: &str, link: Option<String>) -> Row {
    Row { head: head.to_string(), text: text.to_string(), link }
}

fn briefing(kind: &str, title: &str, blurb: &str, pill: &str, link: Option<&str>, path: &str, rows: Vec<Row>) -> Briefing {
    Briefing { id: fnv(&format!("brief|{kind}|{path}")), kind: kind.into(), title: title.into(), blurb: blurb.into(), pill: pill.into(), link: link.map(String::from), source_path: path.into(), rows }
}

/// First sentence (up to ~`max` characters) of a paragraph, markdown removed.
pub fn first_sentence(text: &str, max: usize) -> String {
    let t = clean_md(text);
    let cut = t.find(". ").map(|i| i + 1).unwrap_or(t.len());
    let s: String = t.chars().take(cut.min(max)).collect();
    if s.chars().count() < t.chars().count() && cut > max { format!("{}…", s.trim_end()) } else { s }
}

/// Today's Focus Windows as a timeline, with the current block marked.
pub fn shape_briefing(day: &str, now_min: u32, path: &str) -> Option<Briefing> {
    let w = focus_windows(day);
    if w.is_empty() {
        return None;
    }
    let cur = w.iter().position(|(a, b, ..)| now_min >= *a && now_min < *b);
    let nxt = w.iter().position(|(a, ..)| *a > now_min);
    let blurb = match (cur, nxt) {
        (Some(i), _) => format!("Now: {}", w[i].3),
        (None, Some(i)) => format!("Next at {}: {}", fmt_min(w[i].0), w[i].3),
        _ => "Today's blocks are done".to_string(),
    };
    let rows = w
        .iter()
        .enumerate()
        .map(|(i, (a, b, t, who))| row(&format!("{}–{}{}", fmt_min(*a), fmt_min(*b), if Some(i) == cur { "  ◀ now" } else { "" }), &format!("{t}: {who}"), None))
        .collect();
    Some(briefing("shape", "Today's shape", &blurb, &format!("{} blocks", w.len()), None, path, rows))
}

/// The week note's goal, top 3, capacity and Active items.
pub fn week_briefing(week: &str, today: &str, iso_week: &str, path: &str) -> Option<Briefing> {
    if week.trim().is_empty() {
        return None;
    }
    let cell = |label: &str| -> String {
        week.lines().find(|l| l.starts_with('|') && l.contains(label)).and_then(|l| l.split('|').nth(2)).map(|c| clean_md(c)).unwrap_or_default()
    };
    let (avail, committed, buffer) = (cell("Available"), cell("Committed"), cell("Buffer"));
    let active_line = week.lines().find(|l| l.contains("Active:") && l.contains("Done:")).map(clean_md).unwrap_or_default();
    let active = Regex::new(r"Active:\s*(\d+/\d+)").unwrap().captures(&active_line).map(|c| c[1].to_string()).unwrap_or_default();
    let left = frontmatter(week).get("dates").and_then(|d| d.split('/').nth(1).map(|e| e.trim().to_string())).and_then(|end| days_between(today, &end));
    let mut bits: Vec<String> = Vec::new();
    if !active.is_empty() {
        bits.push(format!("{active} active"));
    }
    if !buffer.is_empty() {
        bits.push(format!("buffer {buffer}"));
    }
    if let Some(d) = left {
        bits.push(format!("{} day{} left", d + 1, if d == 0 { "" } else { "s" }));
    }
    let mut rows = Vec::new();
    let goal = section(week, "## Sprint Goal");
    if let Some(g) = goal.lines().map(clean_md).find(|l| !l.is_empty()) {
        rows.push(row("Goal", &first_sentence(&g, 200), None));
    }
    for l in goal.lines().filter(|l| l.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit()) && l.contains(". ")) {
        if let Some((n, t)) = l.trim_start().split_once(". ") {
            rows.push(row(&format!("Priority {n}"), &first_sentence(t, 160), None));
        }
    }
    if !avail.is_empty() {
        rows.push(row("Capacity", &format!("{avail} available · {committed} committed · {buffer} buffer"), None));
    }
    for (i, a) in active_items(week).iter().enumerate() {
        rows.push(row(&format!("Active {}", i + 1), &first_sentence(a, 140), None));
    }
    Some(briefing("week", &format!("Week {}", iso_week.split('-').nth(1).unwrap_or(iso_week)), &bits.join(" · "), "This week", None, path, rows))
}

/// The news digest's per-category summaries (BLUF), one row each.
pub fn news_briefing(text: &str, date: &str, path: &str) -> Option<Briefing> {
    let bluf = section(text, "## BLUF");
    let head = Regex::new(r"^\*\*([^*:]+):\*\*\s*(.+)$").unwrap();
    let rows: Vec<Row> = bluf.split("\n\n").filter_map(|p| head.captures(p.trim()).map(|c| row(c[1].trim(), &first_sentence(&c[2], 230), None))).collect();
    if rows.is_empty() {
        return None;
    }
    let blurb = rows[0].text.clone();
    let n = rows.len();
    Some(briefing("news", "News digest", &blurb, &format!("{n} categories · {date}"), Some("https://news.lan/"), path, rows))
}

/// The digest's "Signals" (data-backed watch items), one row each with its source link.
pub fn signals_briefing(text: &str, path: &str) -> Option<Briefing> {
    let sig = section(text, "## Signals");
    let src = Regex::new(r"^[^·]+·\s*\d{4}-\d{2}-\d{2}\s*·\s*(https?://\S+)").unwrap();
    let mut rows = Vec::new();
    for block in sig.split("\n### ").skip(1) {
        let mut lines = block.lines();
        let title = clean_md(lines.next().unwrap_or(""));
        let rest: Vec<&str> = lines.collect();
        let link = rest.iter().find_map(|l| src.captures(l).map(|c| c[1].to_string()));
        let body = rest.iter().filter(|l| !src.is_match(l)).copied().collect::<Vec<_>>().join(" ");
        if !title.is_empty() {
            rows.push(row(&title, &first_sentence(&body, 220), link));
        }
    }
    if rows.is_empty() {
        return None;
    }
    let blurb = rows[0].head.clone();
    let n = rows.len();
    Some(briefing("signals", "Signals to watch", &blurb, &format!("{n} signals"), None, path, rows))
}

/// Today's lead scan: the ranked hire-me posts, plus the pipeline counts when the dashboard answered.
pub fn leads_briefing(text: &str, path: &str, stats: Option<&Value>) -> Option<Briefing> {
    let counts = Regex::new(r"Hire-me:\s*(\d+)\s*·\s*Fix-it:\s*(\d+)").unwrap().captures(text);
    let (hire, fix) = counts.map(|c| (c[1].to_string(), c[2].to_string())).unwrap_or(("0".into(), "0".into()));
    let url = Regex::new(r"(https?://\S+)").unwrap();
    let mut rows = Vec::new();
    for block in section(text, "## Hire-me (ranked)").split("\n### ").skip(1) {
        let mut lines = block.lines();
        let title = clean_md(lines.next().unwrap_or(""));
        let title = title.split_once(". ").map(|(_, t)| t.to_string()).unwrap_or(title);
        let meta = lines.next().unwrap_or("");
        let link = url.captures(meta).map(|c| c[1].to_string());
        let detail = meta.split(" · ").skip(1).collect::<Vec<_>>().join(" · ");
        rows.push(row(&title, &clean_md(&detail), link));
    }
    if let Some(st) = stats {
        let by = &st["by_status"];
        let g = |k: &str| by[k].as_u64().unwrap_or(0);
        rows.push(row("Pipeline", &format!("{} interested · {} replied · {} new", g("interested"), g("replied"), g("new")), Some("https://leads.lan/".into())));
    }
    if rows.is_empty() && hire == "0" {
        return None;
    }
    let blurb = rows.first().filter(|r| r.head != "Pipeline").map(|r| r.head.clone()).unwrap_or_else(|| format!("{fix} fix-it posts today"));
    Some(briefing("leads", &format!("Leads — {hire} hire-me, {fix} fix-it"), &blurb, "Today's scan", Some("https://leads.lan/"), path, rows))
}

/// Newest `YYYY-MM-DD<suffix>.md` file in a vault folder.
async fn latest_dated(obs: &ObsidianClient, folder: &str, suffix: &str) -> Option<String> {
    let re = Regex::new(&format!(r"^(\d{{4}}-\d{{2}}-\d{{2}}){}\.md$", regex::escape(suffix))).ok()?;
    let mut names: Vec<String> = obs.list_files(Some(folder)).await.ok()?.into_iter().filter(|f| re.is_match(f)).collect();
    names.sort();
    names.pop().map(|n| format!("{folder}/{n}"))
}

fn leads_url() -> String {
    std::env::var("LOKI_LEADS_URL").unwrap_or_else(|_| "http://100.64.0.12:8030".to_string())
}

async fn leads_stats() -> Option<Value> {
    let c = reqwest::Client::builder().timeout(std::time::Duration::from_secs(4)).build().ok()?;
    c.get(format!("{}/api/stats", leads_url())).send().await.ok()?.json().await.ok()
}

/// All briefing cards that have data today, in display order.
pub async fn build_briefings(obs: &ObsidianClient, now: &Clock, day: &str, week: &str, day_path: &str, week_path: &str) -> Vec<Briefing> {
    let mut out = Vec::new();
    out.extend(shape_briefing(day, now.minutes, day_path));
    out.extend(week_briefing(week, &now.date, &now.iso_week, week_path));
    if let Some(path) = latest_dated(obs, "10 - Daily/News", "").await {
        if let Ok(text) = obs.read_file(&path).await {
            let date = path.rsplit('/').next().unwrap_or("").trim_end_matches(".md").to_string();
            out.extend(news_briefing(&text, &date, &path));
            out.extend(signals_briefing(&text, &path));
        }
    }
    if let Some(path) = latest_dated(obs, "30 - Backlog/Tech/Scout Leads", " Leads").await {
        if let Ok(text) = obs.read_file(&path).await {
            out.extend(leads_briefing(&text, &path, leads_stats().await.as_ref()));
        }
    }
    out
}

// ---------- ranking ----------

/// How many items to show and the lowest score worth showing, from Starting state.
pub fn capacity(starting: &str) -> (&'static str, usize, i32) {
    match starting.to_lowercase().as_str() {
        "depleted" => ("low", 3, 70),
        "partial" => ("gentle", 5, 40),
        _ => ("normal", 8, 0),
    }
}

/// Drops near-duplicates (keeps the higher score), sorts, and applies the capacity limit.
pub fn rank(mut items: Vec<Item>, starting: &str) -> (Vec<Item>, usize, &'static str) {
    items.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.cmp(&b.title)));
    let mut kept: Vec<Item> = Vec::new();
    for it in items {
        if !kept.iter().any(|k| similar(&k.title, &it.title)) {
            kept.push(it);
        }
    }
    let (mode, max, floor) = capacity(starting);
    let total = kept.len();
    kept.retain(|i| i.score >= floor);
    kept.truncate(max);
    let hidden = total - kept.len();
    (kept, hidden, mode)
}

// ---------- decisions ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    pub id: String,
    pub title: String,
    pub action: String, // done | defer | not_now
    pub until: Option<String>,
    pub reason: String,
    pub rating: String, // up | down | ""
    pub on: String,     // date it was recorded
}

fn store_path() -> Option<std::path::PathBuf> {
    dirs::data_dir().map(|d| d.join("loki").join("needs_you.json"))
}

pub fn load_decisions() -> Vec<Decision> {
    store_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_decisions(list: &[Decision]) -> Result<(), String> {
    let p = store_path().ok_or("no data dir")?;
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(p, serde_json::to_vec_pretty(list).unwrap_or_default()).map_err(|e| e.to_string())
}

/// An item is hidden if it was marked done or not-now today, or deferred to a later day.
pub fn hidden_by(decisions: &[Decision], id: &str, today: &str) -> bool {
    decisions.iter().filter(|d| d.id == id).any(|d| match d.action.as_str() {
        "done" | "not_now" => d.on == today,
        "defer" => d.until.as_deref().map(|u| u > today).unwrap_or(false),
        _ => false,
    })
}

/// Records a decision and returns the line for the findings file.
pub fn record(id: &str, title: &str, action: &str, days: Option<i64>, reason: &str, rating: &str, today: &str) -> Result<String, String> {
    if !matches!(action, "done" | "defer" | "not_now" | "rate") {
        return Err("action must be done, defer, not_now or rate".into());
    }
    let until = (action == "defer").then(|| add_days(today, days.unwrap_or(1).clamp(1, 60)));
    let mut list = load_decisions();
    list.retain(|d| !(d.id == id && d.on == today && d.action == action));
    list.push(Decision { id: id.to_string(), title: title.to_string(), action: action.to_string(), until: until.clone(), reason: reason.to_string(), rating: rating.to_string(), on: today.to_string() });
    let cutoff = add_days(today, -60);
    list.retain(|d| d.on >= cutoff);
    save_decisions(&list)?;
    let mut line = format!("- {today} — {title} — {action}");
    if let Some(u) = until {
        line.push_str(&format!(" until {u}"));
    }
    if !rating.is_empty() {
        line.push_str(&format!(" — rated {rating}"));
    }
    if !reason.trim().is_empty() {
        line.push_str(&format!(" — reason: {}", reason.trim()));
    }
    Ok(line)
}

pub fn add_days(date: &str, n: i64) -> String {
    let Some((y, m, d)) = ymd(date) else { return date.to_string() };
    let z = days_from_civil(y, m, d) + n + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d2 = doy - (153 * mp + 2) / 5 + 1;
    let m2 = if mp < 10 { mp + 3 } else { mp - 9 };
    let y2 = yoe + era * 400 + if m2 <= 2 { 1 } else { 0 };
    format!("{y2:04}-{m2:02}-{d2:02}")
}

// ---------- building the list ----------

fn fmt_min(m: u32) -> String {
    format!("{:02}{:02}", m / 60, m % 60)
}

/// Everything the dashboard shows, assembled from the vault and Loki's own queue.
pub async fn build(obs: &ObsidianClient) -> Value {
    let now = clock();
    let day_path = format!("10 - Daily/{}.md", now.date);
    let week_path = format!("20 - Weeks/{}.md", now.iso_week);
    let events_path = "60 - MOCs/Upcoming Events.md";
    let day = obs.read_file(&day_path).await.unwrap_or_default();
    let week = obs.read_file(&week_path).await.unwrap_or_default();
    let events = obs.read_file(events_path).await.unwrap_or_default();

    let fm = frontmatter(&day);
    let starting = fm.get("starting_state").cloned().unwrap_or_default();
    let mut items: Vec<Item> = Vec::new();

    // Today's MITs (unchecked, tagged), then the rest of today's open tasks.
    let tasks = open_tasks(&day);
    let mit_count = tasks.iter().filter(|t| t.mit).count();
    for (i, t) in tasks.iter().filter(|t| t.mit).enumerate() {
        items.push(item("task", &t.text, format!("One of today's 3, still open (today's note, {})", t.section), "Today's note", &day_path, 90 - i as i32));
    }
    if mit_count == 0 {
        for (i, t) in todays_three(&day).iter().enumerate() {
            items.push(item("task", t, "From today's 3 (the note doesn't mark which are done)".into(), "Today's note", &day_path, 85 - i as i32));
        }
    }
    for t in tasks.iter().filter(|t| !t.mit).take(6) {
        items.push(item("task", &t.text, format!("Open in today's note ({})", t.section), "Today's note", &day_path, 35));
    }

    // Dated events from Upcoming Events: today (with times), then the next week.
    let range = Regex::new(r"(\d{4})\s*[–-]\s*(\d{4})").unwrap();
    for (date, text) in upcoming_events(&events) {
        let Some(delta) = days_between(&now.date, &date) else { continue };
        if !(0..=7).contains(&delta) {
            continue;
        }
        let mut score = match delta {
            0 => 75,
            1 => 58,
            2 | 3 => 45,
            _ => 30,
        };
        let mut when = None;
        if let Some(c) = range.captures(&text) {
            let m = |s: &str| s.parse::<u32>().unwrap_or(0) / 100 * 60 + s.parse::<u32>().unwrap_or(0) % 100;
            let (a, b) = (m(&c[1]), m(&c[2]));
            if delta == 0 {
                if now.minutes >= b {
                    continue; // already over
                }
                score += if now.minutes >= a { 25 } else if a - now.minutes <= 90 { 20 } else { 0 };
                when = Some(format!("{}–{}", fmt_min(a), fmt_min(b)));
            }
        }
        let label = match delta {
            0 => "Today".to_string(),
            1 => "Tomorrow".to_string(),
            n => format!("In {n} days ({date})"),
        };
        let mut it = item("event", &text, format!("{label}, from Upcoming Events"), "Upcoming Events", events_path, score);
        it.when = when.or(Some(date.clone()));
        items.push(it);
    }

    // Active sprint items, with the backlog note's next action when it is linked.
    for a in active_items(&week) {
        let title = clean_md(&a);
        let mut it = item("sprint", &title, format!("Active in this week's sprint ({})", now.iso_week), "Week note", &week_path, 50);
        for link in wikilinks(&a) {
            for folder in ["Home", "School", "Self", "Tech"] {
                if let Ok(note) = obs.read_file(&format!("30 - Backlog/{folder}/{link}.md")).await {
                    if let Some(n) = frontmatter(&note).get("next_action").filter(|v| !v.is_empty()) {
                        it.next_action = Some(n.clone());
                    }
                    break;
                }
            }
        }
        items.push(it);
    }

    // Loki's own queue: fixes Claude prepared that wait for review.
    for r in crate::troubleshoot::list_reports(30) {
        if r["fix"]["state"] == "staged" {
            let id = r["id"].as_str().unwrap_or("");
            let mut it = item("loki", "Review a fix Claude prepared for Loki", format!("Report {id} has changes staged for your review (Reports → Fix)"), "Loki", id, 48);
            it.when = None;
            items.push(it);
        }
    }

    let decisions = load_decisions();
    let before = items.len();
    items.retain(|i| !hidden_by(&decisions, &i.id, &now.date));
    let snoozed = before - items.len();
    adjust(&mut items, &decisions, &now.date);
    let (ranked, hidden_by_capacity, mode) = rank(items, &starting);

    let windows = focus_windows(&day);
    let current = windows.iter().find(|(a, b, ..)| now.minutes >= *a && now.minutes < *b);
    let next = windows.iter().find(|(a, ..)| *a > now.minutes);
    let block = |w: Option<&(u32, u32, String, String)>| w.map(|(a, b, t, who)| json!({ "start": fmt_min(*a), "end": fmt_min(*b), "type": t, "what": who }));

    // Passive cards are hidden on a Depleted day, to keep only what matters.
    let briefings = if mode == "low" { Vec::new() } else { build_briefings(obs, &now, &day, &week, &day_path, &week_path).await };

    json!({
        "date": now.date,
        "weekday": now.weekday,
        "state": { "starting_state": starting, "mode": mode,
                   "note": match mode { "low" => "Starting state Depleted — only what matters most today.", "gentle" => "Starting state Partial — a shorter list today.", _ => "" } },
        "items": ranked,
        "briefings": briefings,
        "hidden_by_capacity": hidden_by_capacity,
        "snoozed": snoozed,
        "focus": { "current": block(current), "next": block(next) },
    })
}

/// Plain-text form for `/needsyou` in any UI.
pub fn render(r: &Value) -> String {
    let items = r["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        return "Nothing needs you right now.".to_string();
    }
    let mut out = format!("**Needs you — {}** ({} item{})\n", r["weekday"].as_str().unwrap_or(""), items.len(), if items.len() == 1 { "" } else { "s" });
    if let Some(n) = r["state"]["note"].as_str().filter(|n| !n.is_empty()) {
        out.push_str(&format!("_{n}_\n"));
    }
    for (i, it) in items.iter().enumerate() {
        out.push_str(&format!("\n{}. **{}**", i + 1, it["title"].as_str().unwrap_or("")));
        if let Some(w) = it["when"].as_str() {
            out.push_str(&format!(" ({w})"));
        }
        out.push_str(&format!("\n   {}", it["why"].as_str().unwrap_or("")));
        if let Some(n) = it["next_action"].as_str() {
            out.push_str(&format!("\n   Next: {n}"));
        }
    }
    out.push_str("\n\nOpen the Needs you page to mark items done, defer them or add a reason.");
    out
}

/// Findings-file header for the first write.
pub const FINDINGS_HEADER: &str = "---\ntags: [system, findings]\n---\n\n# Needs-you findings\n\nDecisions and ratings from the Loki \"Needs you\" page, appended by Loki. Read by BOD to learn what the owner defers or skips.\n\n";

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "---\nstarting_state: Partial\n---\n\n# 2026-10-27\n\n## Today's 3\n1. research project ask\n2. \n3. Loki dashboard\n\n---\n\n## Focus Windows\n| Time | Type | Assigned To |\n|---|---|---|\n| ~0900–1015 | School | School lecture |\n| ~1345–1630 | School | research project ask |\n\n---\n\n## Tasks\n\n### School\n- [ ] research project: finish the one-page ask *(MIT 1)*\n- [x] School\n- [ ] Fix the quote\n\n### Projects\n- [ ] Heads-up for tomorrow (not a task today): x\n- [ ] [[Fix Broken Voicemail]] later\n\n## Captures\n- [ ] not a task\n";

    #[test]
    fn parses_the_daily_note() {
        assert_eq!(frontmatter(DAY).get("starting_state").map(String::as_str), Some("Partial"));
        assert_eq!(todays_three(DAY), vec!["research project ask", "Loki dashboard"]);
        let t = open_tasks(DAY);
        assert_eq!(t.len(), 3, "{t:?}");
        assert!(t[0].mit && t[0].section == "School" && t[0].text == "research project: finish the one-page ask");
        assert_eq!(t[2].text, "Fix Broken Voicemail later");
        let w = focus_windows(DAY);
        assert_eq!((w[0].0, w[0].1, w[1].0), (540, 615, 825));
    }

    #[test]
    fn parses_events_and_active_items() {
        let ev = "## 2026-10\n### 2026-10-27 — Tuesday\n- research project ask due ~1345–1630\n  - sub\n### 2026-10-29 — Thursday\n- Call with Maj Morgan\n";
        assert_eq!(upcoming_events(ev), vec![("2026-10-27".to_string(), "research project ask due ~1345–1630".to_string()), ("2026-10-29".to_string(), "Call with Maj Morgan".to_string())]);
        let wk = "**Active this sprint:** *(set)*\n1. research project timeline, ~4h\n2. [[Fix Broken Voicemail]], 30m\n5. *(left open on purpose)*\n\n### Standing\n1. no\n";
        assert_eq!(active_items(wk), vec!["research project timeline, ~4h", "[[Fix Broken Voicemail]], 30m"]);
    }

    #[test]
    fn date_math() {
        assert_eq!(days_between("2026-10-27", "2026-11-02"), Some(6));
        assert_eq!(add_days("2026-10-30", 3), "2026-11-02");
        assert_eq!(add_days("2026-03-01", -1), "2026-02-28");
    }

    fn it(title: &str, score: i32) -> Item {
        item("task", title, String::new(), "t", "p", score)
    }

    #[test]
    fn rank_dedupes_and_limits_by_capacity() {
        let items = vec![it("research project one-page ask to Col Lee", 90), it("research project ask for Col Lee draft", 50), it("Fix voicemail", 30), it("Call Maj Morgan", 75), it("Run", 60), it("Laundry", 45), it("Review fix", 48)];
        let (normal, _, mode) = rank(items.clone(), "Fresh");
        assert_eq!(mode, "normal");
        assert_eq!(normal.len(), 6, "duplicate dropped");
        let (gentle, hidden, mode) = rank(items.clone(), "Partial");
        assert_eq!((mode, gentle.len(), hidden), ("gentle", 5, 1));
        let (low, _, mode) = rank(items, "Depleted");
        assert_eq!(mode, "low");
        assert_eq!(low.iter().map(|i| i.score).collect::<Vec<_>>(), vec![90, 75]);
    }

    const WEEK: &str = "---\nweek: 2026-W44\ndates: 2026-10-26 / 2026-11-01\n---\n\n# Week\n\n## Sprint Goal\n**Keep a good rhythm coming out of Exercise A, and take care of myself.** A cold is coming on.\n\n**Top 3 priorities (per the owner):**\n1. Keep a good rhythm.\n2. Take care of myself.\n\n---\n## Capacity\n\n| | Hours |\n|---|---|\n| Available (effective) | 10h |\n| Committed (Active + Queue) | 5.5h |\n| Buffer | **4.5h (45%)** |\n\n---\n> **Active: 4/5** | **Done: 0**\n\n**Active this sprint:** *(set)*\n1. research project 6100A/B timeline, ~4h\n2. [[Fix Broken Voicemail]], 30m\n\n### Standing\n";

    #[test]
    fn builds_the_week_and_shape_cards() {
        let b = week_briefing(WEEK, "2026-10-27", "2026-W44", "20 - Weeks/2026-W44.md").unwrap();
        assert_eq!(b.title, "Week W44");
        assert_eq!(b.blurb, "4/5 active · buffer 4.5h (45%) · 6 days left");
        assert!(b.rows.iter().any(|r| r.head == "Goal" && r.text.starts_with("Keep a good rhythm")), "{:?}", b.rows);
        assert!(b.rows.iter().any(|r| r.head == "Capacity" && r.text.contains("10h available")));
        assert_eq!(b.rows.iter().filter(|r| r.head.starts_with("Active ")).count(), 2);
        let s = shape_briefing(DAY, 600, "p").unwrap();
        assert_eq!(s.blurb, "Now: School lecture");
        assert!(s.rows[0].head.ends_with("now"));
        assert_eq!(shape_briefing(DAY, 1200, "p").unwrap().blurb, "Today's blocks are done");
    }

    #[test]
    fn builds_news_signals_and_leads_cards() {
        let news = "# News Digest\n\n## BLUF\n\n**Technology:** Tesla stretched its geofence. Elsewhere VW won a permit.\n\n**Defense Tech:** AUSA 2026 set the tone, with industry arguing over scale. More here.\n\n---\n\n## Signals\n\n### Oil and rates moved sharply\nWTI rose 13%. The yield fell.\nFRED · 2026-10-23 · https://fred.stlouisfed.org/series/DCOILWTICO\n\n### Red cyclone\nGDACS lists a Red cyclone.\nGDACS · 2026-10-26 · https://www.gdacs.org/x\n\n## Technology\n";
        let n = news_briefing(news, "2026-10-26", "p").unwrap();
        assert_eq!(n.rows.len(), 2);
        assert_eq!(n.rows[0].text, "Tesla stretched its geofence.");
        assert_eq!(n.pill, "2 categories · 2026-10-26");
        let sg = signals_briefing(news, "p").unwrap();
        assert_eq!(sg.rows.len(), 2);
        assert_eq!(sg.rows[0].link.as_deref(), Some("https://fred.stlouisfed.org/series/DCOILWTICO"));
        assert_eq!(sg.rows[0].text, "WTI rose 13%.");
        let leads = "---\ntags: [leads]\n---\n\n*Scanned 134 entries. Hire-me: 3 · Fix-it: 7 · Skipped: 84.*\n\n## Hire-me (ranked)\n### 1. AI agent for WhatsApp — n8n Community\nhttps://community.n8n.io/t/x/1 · Effort: L · Budget: unstated\nText.\n\n### 2. Developers for chatbots\nhttps://community.n8n.io/t/x/2 · Effort: ongoing · Budget: unstated\n\n## Fix-it\n";
        let stats = json!({"by_status": {"interested": 5, "replied": 1, "new": 316}});
        let l = leads_briefing(leads, "p", Some(&stats)).unwrap();
        assert_eq!(l.title, "Leads — 3 hire-me, 7 fix-it");
        assert_eq!(l.blurb, "AI agent for WhatsApp — n8n Community");
        assert_eq!(l.rows.len(), 3);
        assert_eq!(l.rows[0].link.as_deref(), Some("https://community.n8n.io/t/x/1"));
        assert_eq!(l.rows[2].text, "5 interested · 1 replied · 316 new");
    }

    #[test]
    fn past_decisions_adjust_scores() {
        let mk = |action: &str, rating: &str, on: &str| Decision { id: "p".into(), title: "Fix the quote".into(), action: action.into(), until: None, reason: String::new(), rating: rating.into(), on: on.into() };
        let mut items = vec![item("task", "Fix the quote", "why".into(), "t", "p", 50)];
        items[0].id = "p".into();
        let set_aside = vec![mk("not_now", "", "2026-10-20"), mk("defer", "", "2026-10-22"), mk("not_now", "", "2026-10-25")];
        adjust(&mut items, &set_aside, "2026-10-27");
        assert_eq!(items[0].score, 35);
        assert!(items[0].why.contains("set aside 3 times"));
        let mut one = vec![item("task", "Fix the quote", "why".into(), "t", "p", 50)];
        adjust(&mut one, &[mk("rate", "down", "2026-10-26")], "2026-10-27");
        assert_eq!(one[0].score, 25);
        let mut up = vec![item("task", "Fix the quote", "why".into(), "t", "p", 50)];
        adjust(&mut up, &[mk("rate", "up", "2026-10-26"), mk("rate", "down", "2026-09-01")], "2026-10-27");
        assert_eq!(up[0].score, 60);
        let mut old = vec![item("task", "Fix the quote", "why".into(), "t", "p", 50)];
        adjust(&mut old, &[mk("rate", "down", "2026-09-01")], "2026-10-27");
        assert_eq!(old[0].score, 50, "old ratings don't count");
    }

    #[test]
    fn decisions_hide_for_the_right_time() {
        let d = |action: &str, until: Option<&str>, on: &str| Decision { id: "x".into(), title: "t".into(), action: action.into(), until: until.map(String::from), reason: String::new(), rating: String::new(), on: on.into() };
        assert!(hidden_by(&[d("done", None, "2026-10-27")], "x", "2026-10-27"));
        assert!(!hidden_by(&[d("done", None, "2026-10-27")], "x", "2026-10-28"));
        assert!(hidden_by(&[d("defer", Some("2026-10-30"), "2026-10-27")], "x", "2026-10-29"));
        assert!(!hidden_by(&[d("defer", Some("2026-10-30"), "2026-10-27")], "x", "2026-10-30"));
        assert!(!hidden_by(&[d("done", None, "2026-10-27")], "y", "2026-10-27"));
    }
}
