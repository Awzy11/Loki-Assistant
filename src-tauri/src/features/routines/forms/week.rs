//! Planning and closing the week as forms. Code reads the sprint and daily notes, does the capacity and estimation math, builds
//! next week's note and files what you approve. The only model call is an optional retrospective draft.

use super::*;
use crate::routine_forms::{self as rf, checkbox, content_end, join, one_line, plain, section, set_block, set_field, Block};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

const GOAL: &str = "## Sprint Goal";
const CAPACITY: &str = "## Capacity";
const REVIEW: &str = "## Sprint Review";
const RETRO: &str = "## Sprint Retrospective";
const QUEUE: &str = "Queue";
pub const WIP: usize = 5;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// The task as written after its checkbox.
    pub text: String,
    /// The `###` group it sits in.
    pub group: String,
    pub done: bool,
    /// "active" | "queue" | "keep" | "cut"
    pub state: String,
    pub estimate: String,
    pub actual: String,
    /// The backlog note it links to, when there is one.
    pub file: String,
    /// BOW: when it happens.
    pub day: String,
    pub time: String,
    /// EOW: why it carries over, and when it's next scheduled.
    pub note: String,
    /// EOW: file the finished backlog note in the archive.
    pub archive: bool,
    /// BOW: added in the form.
    pub new: bool,
    /// Its entry in the numbered Active list, as written.
    pub entry: String,
}

/// Hours in "1h", "~1h", "15m", "4h45m", "~20 min", "0.5h". `None` when there is no clear figure.
pub fn hours(s: &str) -> Option<f64> {
    let t = s.to_lowercase();
    let re = Regex::new(r"(\d+(?:\.\d+)?)\s*(h|hr|hrs|hours?|m|min|mins|minutes?)(?:\s*(\d{1,2})\s*m)?").unwrap();
    let c = re.captures(&t)?;
    let n: f64 = c[1].parse().ok()?;
    if c[2].starts_with('h') {
        Some(n + c.get(3).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0) / 60.0)
    } else {
        Some(n / 60.0)
    }
}

pub fn fmt_hours(h: f64) -> String {
    let r = (h * 100.0).round() / 100.0;
    format!("{r}h")
}

pub fn link_of(s: &str) -> Option<String> {
    Regex::new(r"\[\[([^\]|#]+)").unwrap().captures(s).map(|c| c[1].trim().to_string())
}

fn words(s: &str) -> Vec<String> {
    plain(s).to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(String::from).collect()
}

/// Do two lines talk about the same task? Same wikilink, or most of the shorter one's words.
pub fn same_task(a: &str, b: &str) -> bool {
    if let (Some(x), Some(y)) = (link_of(a), link_of(b)) {
        return x.eq_ignore_ascii_case(&y);
    }
    let (wa, wb) = (words(a), words(b));
    let (short, long) = if wa.len() <= wb.len() { (wa, wb) } else { (wb, wa) };
    let hit = short.iter().filter(|w| long.contains(w)).count();
    short.len() >= 1 && hit * 3 >= short.len() * 2 && (hit >= 2 || short.len() == 1)
}

/// Names of the sprint groups that are not task lists.
fn is_task_group(g: &str, skip: &[String]) -> bool {
    !g.is_empty() && !skip.iter().any(|s| g.contains(s.as_str()))
}

pub struct Names {
    pub backlog: String,
    pub skip: Vec<String>,
    pub routines: String,
}

impl Names {
    pub fn from_profile() -> Self {
        let w = &crate::profile::get().week.sections;
        let mut skip = w.skip_groups.clone();
        skip.extend([w.routines.clone(), "Done".to_string(), "Events".to_string()]);
        Names { backlog: format!("## {}", w.backlog), skip, routines: w.routines.clone() }
    }
}

/// The group heading without its leading symbols (`⏳ Queue` → `Queue`).
fn group_name(h: &str) -> String {
    h.trim_start_matches(|c: char| !c.is_alphanumeric()).trim().to_string()
}

/// The task lines of the sprint's groups, with the lines indented under each.
fn task_lines(lines: &[String], n: &Names) -> Vec<(usize, usize, String, bool, String)> {
    let Some((a, b)) = section(lines, &n.backlog) else { return Vec::new() };
    let mut group = String::new();
    let mut out = Vec::new();
    let mut i = a;
    while i < b {
        let l = &lines[i];
        if let Some(h) = l.strip_prefix("### ") {
            group = group_name(h);
        } else if !l.starts_with(char::is_whitespace) && is_task_group(&group, &n.skip) {
            if let Some((done, rest)) = checkbox(l) {
                if !rest.trim().is_empty() {
                    let mut j = i + 1;
                    while j < b && lines[j].starts_with(char::is_whitespace) && !lines[j].trim().is_empty() {
                        j += 1;
                    }
                    out.push((i, j, group.clone(), done, rest.trim().to_string()));
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

fn active_list(lines: &[String], label: &str) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.starts_with(&format!("**{label}:**")))?;
    let re = Regex::new(r"^\d+\.(\s|$)").unwrap();
    let mut end = start + 1;
    while end < lines.len() && (re.is_match(&lines[end]) || (lines[end].starts_with(char::is_whitespace) && !lines[end].trim().is_empty())) {
        end += 1;
    }
    Some((start, end))
}

/// The sprint's tasks as the planning form shows them.
pub fn sprint_items(note: &str, n: &Names, active_label: &str) -> Vec<Item> {
    let lines: Vec<String> = note.lines().map(String::from).collect();
    let active: Vec<String> = active_list(&lines, active_label)
        .map(|(a, b)| lines[a + 1..b].iter().filter_map(|l| l.split_once(". ").map(|(_, t)| t.trim().to_string())).filter(|t| !t.is_empty()).collect())
        .unwrap_or_default();
    let mut used = vec![false; active.len()];
    let mut items: Vec<Item> = task_lines(&lines, n)
        .into_iter()
        .map(|(_, _, group, done, text)| {
            let hit = active.iter().position(|a| same_task(a, &text));
            if let Some(k) = hit {
                used[k] = true;
            }
            let state = if group == QUEUE { "queue" } else if hit.is_some() { "active" } else { "keep" };
            let est = hit.map(|k| active[k].clone()).filter(|a| a.contains('~')).and_then(|a| a.split('~').nth(1).and_then(|x| hours(x)).map(fmt_hours)).or_else(|| text.split('~').nth(1).and_then(|x| hours(x)).map(fmt_hours)).unwrap_or_default();
            let entry = hit.map(|k| active[k].clone()).unwrap_or_default();
            Item { text, group, done, state: state.into(), estimate: est, entry, ..Default::default() }
        })
        .collect();
    // Active entries that have no checkbox of their own are shown too.
    for (k, a) in active.iter().enumerate() {
        if !used[k] && !items.iter().any(|i| same_task(&i.text, a)) {
            let est = a.split('~').nth(1).and_then(|x| hours(x)).map(fmt_hours).unwrap_or_default();
            items.push(Item { text: a.clone(), group: String::new(), state: "active".into(), estimate: est, entry: a.clone(), ..Default::default() });
        }
    }
    items
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub week: String,
    pub items: Vec<Item>,
    pub available: String,
    pub retro_answer: String,
    pub change: String,
    /// The sprint goal, the top three priorities and the Slow Productivity Check. Blank answers leave the note as it is.
    pub goal: String,
    pub priorities: Vec<String>,
    pub check: Vec<String>,
    /// Create the week's missing daily notes.
    pub stubs: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Capacity {
    pub available: f64,
    pub committed: f64,
    pub buffer: f64,
    pub percent: i64,
    pub unestimated: usize,
    pub active: usize,
}

pub fn capacity(items: &[Item], available: &str) -> Capacity {
    let av = available.trim().parse::<f64>().ok().or_else(|| hours(available)).unwrap_or(0.0);
    let counted: Vec<&Item> = items.iter().filter(|i| !i.done && (i.state == "active" || i.state == "queue")).collect();
    let committed: f64 = counted.iter().filter_map(|i| hours(&i.estimate)).sum();
    let buffer = av - committed;
    Capacity { available: av, committed, buffer, percent: if av > 0.0 { (buffer / av * 100.0).round() as i64 } else { 0 }, unestimated: counted.iter().filter(|i| hours(&i.estimate).is_none()).count(), active: items.iter().filter(|i| !i.done && i.state == "active").count() }
}

fn group_heading(lines: &[String], n: &Names, group: &str) -> Option<(usize, usize)> {
    let (a, b) = section(lines, &n.backlog)?;
    let h = (a..b).find(|&i| lines[i].strip_prefix("### ").is_some_and(|x| group_name(x) == group))?;
    let end = (h + 1..b).find(|&i| lines[i].starts_with('#') || lines[i].trim() == "---").unwrap_or(b);
    Some((h, end))
}

/// Puts task lines at the end of a group, using up an empty checkbox first; creates the group before the queue if missing.
pub fn add_to_group(lines: &mut Vec<String>, n: &Names, group: &str, new: Vec<String>) {
    if new.is_empty() {
        return;
    }
    if group_heading(lines, n, group).is_none() {
        let before = group_heading(lines, n, QUEUE).map(|(h, _)| h).or_else(|| section(lines, &n.backlog).map(|(a, b)| content_end(lines, a, b))).unwrap_or(lines.len());
        let title = if group == QUEUE { "⏳ Queue".to_string() } else { group.to_string() };
        lines.splice(before..before, [format!("### {title}"), String::new()]);
        lines.splice(before + 1..before + 1, new);
        return;
    }
    let (h, end) = group_heading(lines, n, group).unwrap();
    if let Some(i) = (h + 1..end).find(|&i| lines[i].trim() == "- [ ]") {
        lines.splice(i..=i, new);
        return;
    }
    let at = content_end(lines, h + 1, end);
    lines.splice(at..at, new);
}

/// The planned sprint written back: the Active list, the groups, capacity and the retro answer.
const TOP: &str = "**Top 3 sprint priorities**";
const SLOW: &str = "## Slow Productivity Check";
/// The check's questions, by the label each has in the note.
pub const CHECK: [&str; 5] = ["Cut", "Pace", "Quality", "Mission", "Permanent notes"];

/// The goal's own lines: after the heading, before the priorities or any other labelled line.
fn goal_lines(l: &[String]) -> Option<(usize, usize)> {
    let (a, b) = section(l, GOAL)?;
    let start = (a..b).find(|&i| !l[i].trim().is_empty()).filter(|&i| !l[i].starts_with("**") && l[i].trim() != "---");
    Some(start.map_or((a, a), |s| (s, (s..b).find(|&i| l[i].trim().is_empty() || l[i].starts_with("**") || l[i].trim() == "---").unwrap_or(b))))
}

/// The goal written in the note; the template's hint reads as blank.
pub fn goal_text(note: &str) -> String {
    let l: Vec<String> = note.lines().map(String::from).collect();
    let t = goal_lines(&l).map(|(a, b)| one_line(&l[a..b].join(" "))).unwrap_or_default();
    if t.starts_with("*One sentence") { String::new() } else { t }
}

/// The priorities under the goal (all of them, so a fourth is never lost).
pub fn priorities(note: &str) -> Vec<String> {
    rf::numbered(note, GOAL).into_iter().filter(|s| !s.is_empty()).collect()
}

/// The answers of the Slow Productivity Check, in `CHECK` order. The template's questions read as blank.
pub fn check_answers(note: &str) -> Vec<String> {
    let l: Vec<String> = note.lines().map(String::from).collect();
    let body = section(&l, SLOW).map(|(a, b)| l[a..b].to_vec()).unwrap_or_default();
    CHECK
        .iter()
        .map(|k| body.iter().find_map(|x| x.strip_prefix(&format!("- **{k}:**"))).unwrap_or_default().trim().to_string())
        .map(|v| if v.ends_with('?') || rf::placeholder(&v) { String::new() } else { v })
        .collect()
}

/// Writes the goal, priorities and check where the form changed them.
fn set_intent(l: &mut Vec<String>, note: &str, p: &Plan) -> Result<(), String> {
    let goal = one_line(&p.goal);
    if !goal.is_empty() && goal != goal_text(note) {
        let (a, b) = goal_lines(l).ok_or_else(|| format!("the note has no \"{GOAL}\" section"))?;
        let mut new = vec![goal];
        if a == b && l.get(a).is_some_and(|x| !x.trim().is_empty()) {
            new.push(String::new());
        }
        l.splice(a..b, new);
    }
    let was = priorities(note);
    let mut top: Vec<String> = p.priorities.iter().map(|x| one_line(x)).filter(|x| !x.is_empty()).collect();
    if !top.is_empty() {
        top.extend(was.iter().skip(p.priorities.len().max(3)).cloned());
        if top != was {
            if was.is_empty() && !l.iter().any(|x| x.trim() == TOP) {
                let (_, b) = goal_lines(l).ok_or_else(|| format!("the note has no \"{GOAL}\" section"))?;
                l.splice(b..b, [String::new(), TOP.to_string(), "1. ".to_string()]);
            }
            rf::set_numbered(l, GOAL, &top)?;
        }
    }
    let was = check_answers(note);
    for (k, (label, answer)) in CHECK.iter().zip(&p.check).enumerate() {
        let answer = one_line(answer);
        if answer.is_empty() || answer == was[k] {
            continue;
        }
        let line = format!("- **{label}:** {answer}");
        let (a, b) = section(l, SLOW).ok_or_else(|| format!("the note has no \"{SLOW}\" section"))?;
        match (a..b).find(|&i| l[i].starts_with(&format!("- **{label}:**"))) {
            Some(i) => l[i] = line,
            None => {
                let at = rf::content_end(l, a, b);
                l.insert(at, line);
            }
        }
    }
    Ok(())
}

pub fn apply_plan(note: &str, p: &Plan, n: &Names, active_label: &str, loaded: &[Item]) -> Result<String, String> {
    let cap = capacity(&p.items, &p.available);
    // What the note says now, so parts you didn't change are left exactly as written.
    let before: Vec<Item> = if loaded.is_empty() { sprint_items(note, n, active_label) } else { loaded.to_vec() };
    let written = note.lines().find(|l| l.starts_with("| Available")).and_then(|l| l.split('|').nth(2)).and_then(hours).unwrap_or(0.0);
    let counted = |v: &[Item]| {
        let mut x: Vec<(String, String, String)> = v.iter().filter(|i| !i.done && (i.state == "active" || i.state == "queue")).map(|i| (i.text.clone(), i.state.clone(), hours(&i.estimate).map(fmt_hours).unwrap_or_default())).collect();
        x.sort();
        x
    };
    let same_plan = counted(&before) == counted(&p.items);
    if cap.active > WIP {
        return Err(format!("{} items are Active; the limit is {WIP}. Move some to the queue.", cap.active));
    }
    let mut l: Vec<String> = note.lines().map(String::from).collect();
    // 1. take out lines that are cut or change place, keeping their sub-lines
    let mut moving: Vec<(String, Vec<String>)> = Vec::new();
    for (a, b, group, _, text) in task_lines(&l, n).into_iter().rev() {
        let Some(item) = p.items.iter().find(|i| !i.new && i.text == text && i.group == group) else { continue };
        if item.state == "cut" {
            l.drain(a..b);
        } else if item.state == "queue" && group != QUEUE {
            moving.push((QUEUE.to_string(), l.drain(a..b).collect()));
        } else if item.state != "queue" && group == QUEUE {
            moving.push(("Personal / Admin".to_string(), l.drain(a..b).collect()));
        }
    }
    for (g, lines) in moving.into_iter().rev() {
        add_to_group(&mut l, n, &g, lines);
    }
    // 2. new items
    for i in p.items.iter().filter(|i| i.new && i.state != "cut" && !one_line(&i.text).is_empty()) {
        let group = if i.state == "queue" { QUEUE } else if i.group.is_empty() { "Personal / Admin" } else { i.group.as_str() };
        if !task_lines(&l, n).iter().any(|t| t.4 == one_line(&i.text)) {
            add_to_group(&mut l, n, group, vec![format!("- [ ] {}", one_line(&i.text))]);
        }
    }
    // 3. the numbered Active list
    let mut active: Vec<&Item> = p.items.iter().filter(|i| !i.done && i.state == "active").collect();
    // Entries already in the list keep their order and wording; new ones follow.
    let order: Vec<String> = before.iter().filter(|i| !i.entry.is_empty()).map(|i| i.entry.clone()).collect();
    let listed = active_list(&l, active_label).map(|(a, b)| l[a + 1..b].to_vec()).unwrap_or_default();
    let position = |i: &Item| listed.iter().position(|x| !i.entry.is_empty() && x.ends_with(i.entry.as_str())).unwrap_or(usize::MAX);
    active.sort_by_key(|i| position(i));
    let mut list: Vec<String> = active
        .iter()
        .enumerate()
        .map(|(k, i)| {
            let kept = !i.entry.is_empty() && order.contains(&i.entry);
            let mut t = if kept { i.entry.clone() } else { one_line(&i.text) };
            let estimate = one_line(&i.estimate).trim_start_matches('~').to_string();
            let said = t.split('~').nth(1).and_then(hours);
            if !estimate.is_empty() && hours(&estimate) != said {
                let was = before.iter().find(|b| b.text == i.text).map(|b| b.estimate.clone()).unwrap_or_default();
                // A figure is only added or replaced when you gave or changed one.
                if !kept || hours(&estimate) != hours(&was) {
                    t = match said {
                        Some(_) => Regex::new(r"~\s*\d+(?:\.\d+)?\s*(?:h|m|min)\w*").unwrap().replace(&t, format!("~{estimate}").as_str()).to_string(),
                        None => format!("{t}, ~{estimate}"),
                    };
                }
            }
            format!("{}. {t}", k + 1)
        })
        .collect();
    if list.is_empty() {
        list.push("1. ".into());
    }
    if let Some((a, b)) = active_list(&l, active_label) {
        let entries = |v: &[String]| v.iter().filter(|x| !x.starts_with(char::is_whitespace)).map(|x| x.split_once(". ").map_or("", |s| s.1).trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>();
        if entries(&listed) != entries(&list) {
            l.splice(a + 1..b, list);
        }
    } else if let Some((a, _)) = section(&l, &n.backlog) {
        let mut block = vec![String::new(), format!("**{active_label}:**")];
        block.extend(list);
        l.splice(a..a, block);
    }
    let done = p.items.iter().filter(|i| i.done).count();
    let wip = Regex::new(r"\*\*Active: [^*]*\*\*(\s*\|\s*\*\*Done: [^*]*\*\*)?").unwrap();
    if let Some(line) = l.iter_mut().find(|x| wip.is_match(x)) {
        *line = wip.replace(line, format!("**Active: {}/{WIP}** | **Done: {done}**", active.len()).as_str()).to_string();
    }
    // 4. capacity table, only when hours were given
    if cap.available > 0.0 && !(same_plan && (cap.available - written).abs() < 1e-9) {
        let note_unest = if cap.unestimated > 0 { format!(" ({} not estimated)", cap.unestimated) } else { String::new() };
        let rows = [("Available", format!("| Available (effective) | {} |", fmt_hours(cap.available))), ("Committed", format!("| Committed (Active + Queue) | {}{note_unest} |", fmt_hours(cap.committed))), ("Buffer", format!("| Buffer | **{} ({}%)** |", fmt_hours(cap.buffer), cap.percent))];
        let (a, b) = section(&l, CAPACITY).ok_or("the sprint note has no Capacity section")?;
        for (label, row) in rows {
            if let Some(i) = (a..b).find(|&i| l[i].starts_with(&format!("| {label}"))) {
                l[i] = row;
            }
        }
    }
    // 5. goal, priorities and check, retro answer, the reminder, the routine tick
    set_intent(&mut l, note, p)?;
    if !one_line(&p.retro_answer).is_empty() {
        set_block(&mut l, GOAL, "Last week's change", &format!("{}{}", if p.change.trim().is_empty() { String::new() } else { format!("{} → ", one_line(&p.change)) }, one_line(&p.retro_answer)), &[])?;
    }
    l.retain(|x| !(x.contains("Open Monday with /bow") || x.contains("Open Monday with `/bow`")));
    tick(&mut l, "/bow");
    Ok(join(l))
}

pub fn tick(lines: &mut [String], cmd: &str) {
    for l in lines.iter_mut() {
        if checkbox(l).is_some_and(|(done, r)| !done && r.split_whitespace().next() == Some(cmd)) {
            *l = l.replacen("- [ ] ", "- [x] ", 1);
        }
    }
}

/// The sprint-group a backlog area's items belong in.
pub fn group_for_area(area: &str) -> &'static str {
    match area {
        "School" => "School",
        "Home" => "Home",
        "Tech" => "Projects / Research",
        _ => "Personal / Admin",
    }
}

// ---------- closing the week ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Domain {
    pub name: String,
    pub status: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Close {
    pub week: String,
    pub items: Vec<Item>,
    pub extra_done: Vec<String>,
    pub worked: String,
    pub didnt: String,
    pub change: String,
    pub quality: String,
    pub domains: Vec<Domain>,
    pub next_goal: String,
    pub priorities: Vec<String>,
    /// Calendar days to remove (approved).
    pub remove_events: Vec<String>,
    /// Move this week's notes to the archive (approved).
    pub archive_week: bool,
}

/// Average actual ÷ estimate over finished items that have both.
pub fn ratio(items: &[Item]) -> Option<f64> {
    let r: Vec<f64> = items.iter().filter(|i| i.done).filter_map(|i| Some(hours(&i.actual)? / hours(&i.estimate).filter(|h| *h > 0.0)?)).collect();
    (!r.is_empty()).then(|| r.iter().sum::<f64>() / r.len() as f64)
}

/// The sprint note with its review and retrospective filled in. The backlog section is the record and only changes its ticks.
pub fn apply_review(note: &str, c: &Close, n: &Names) -> Result<String, String> {
    let mut l: Vec<String> = note.lines().map(String::from).collect();
    for (a, _, group, done, text) in task_lines(&l, n) {
        if let Some(i) = c.items.iter().find(|i| i.text == text && i.group == group) {
            if i.done != done {
                l[a] = if i.done { l[a].replacen("- [ ] ", "- [x] ", 1) } else { l[a].replacen("- [x] ", "- [ ] ", 1) };
            }
        }
    }
    let est = |i: &Item| match (i.estimate.trim().is_empty(), i.actual.trim().is_empty()) {
        (true, true) => String::new(),
        _ => format!(" — est: {} / actual: {}", if i.estimate.is_empty() { "—" } else { &i.estimate }, if i.actual.is_empty() { "—" } else { &i.actual }),
    };
    let mut completed: Vec<String> = c.items.iter().filter(|i| i.done).map(|i| format!("- {}{}", plain(&i.text), est(i))).collect();
    completed.extend(c.extra_done.iter().map(|s| one_line(s)).filter(|s| !s.is_empty()).map(|s| format!("- {s} *(not in sprint)*")));
    let returned: Vec<String> = c
        .items
        .iter()
        .filter(|i| !i.done && i.state != "cut")
        .map(|i| format!("- {}{}", plain(&i.text), if one_line(&i.note).is_empty() { String::new() } else { format!(" — {}", one_line(&i.note)) }))
        .collect();
    section(&l, REVIEW).ok_or("the sprint note has no Sprint Review section")?;
    set_block(&mut l, REVIEW, "Completed", "", &completed)?;
    set_block(&mut l, REVIEW, "Returned to backlog", if returned.is_empty() { "nothing" } else { "" }, &returned)?;
    let domains: Vec<String> = c.domains.iter().filter(|d| !d.status.is_empty() || !d.note.trim().is_empty()).map(|d| format!("- {}: {}{}", one_line(&d.name), one_line(&d.status), if d.note.trim().is_empty() { String::new() } else { format!(" — {}", one_line(&d.note)) })).collect();
    if !domains.is_empty() {
        set_block(&mut l, REVIEW, "By domain", "", &domains)?;
    }
    let cap = ratio(&c.items).map(|r| format!("{r:.2}x average actual ÷ estimate this sprint")).unwrap_or_default();
    for (label, value) in [("What worked", c.worked.as_str()), ("What didn't", c.didnt.as_str()), ("One thing to change next sprint", c.change.as_str()), ("Estimation accuracy", cap.as_str()), ("Quality", c.quality.as_str())] {
        set_field(&mut l, RETRO, label, value)?;
    }
    let done = c.items.iter().filter(|i| i.done).count();
    let wip = Regex::new(r"\*\*Done: [^*]*\*\*").unwrap();
    if let Some(line) = l.iter_mut().find(|x| wip.is_match(x)) {
        *line = wip.replace(line, format!("**Done: {done}**").as_str()).to_string();
    }
    tick(&mut l, "/eow");
    Ok(join(l))
}

/// Adds finished items to the estimation log and updates both coefficients from the log's own running figures.
pub fn add_to_log(log: &str, week: &str, items: &[Item]) -> Result<(String, usize), String> {
    let mut lines: Vec<String> = log.lines().map(String::from).collect();
    let rows: Vec<(&Item, f64, f64)> = items
        .iter()
        .filter(|i| i.done)
        .filter_map(|i| Some((i, hours(&i.estimate).filter(|h| *h > 0.0)?, hours(&i.actual)?)))
        .filter(|(i, _, _)| {
            let name = link_of(&i.text).map(|t| format!("[[{t}]]")).unwrap_or_else(|| plain(&i.text));
            !log.lines().any(|l| l.starts_with(&format!("| {name} |")) && l.contains(&format!("| {week}")))
        })
        .collect();
    if rows.is_empty() {
        return Ok((log.to_string(), 0));
    }
    let last = lines.iter().rposition(|l| l.starts_with("| ") && Regex::new(r"\| \d{4}-W\d{2}").unwrap().is_match(l)).ok_or("the estimation log's table wasn't found")?;
    let new_rows: Vec<String> = rows
        .iter()
        .map(|(i, e, a)| {
            let name = link_of(&i.text).map(|t| format!("[[{t}]]")).unwrap_or_else(|| plain(&i.text).replace('|', "/"));
            format!("| {name} | {week} | {} | {} | {:.2}x |", one_line(&i.estimate), one_line(&i.actual), a / e)
        })
        .collect();
    lines.splice(last + 1..last + 1, new_rows);
    let number = |l: &str, label: &str| Regex::new(&format!(r"\*\*{label}:\*\*\s*~?(\d+(?:\.\d+)?)")).unwrap().captures(l).and_then(|c| c[1].parse::<f64>().ok());
    let find = |label: &str| lines.iter().find_map(|l| number(l, label));
    let (n0, e0, a0) = (find("Data points"), find("Total estimated"), find("Total actual"));
    let avg_row = lines.iter().position(|l| l.starts_with("| Average of individual ratios"));
    let avg0 = avg_row.and_then(|i| Regex::new(r"\*\*~?(\d+(?:\.\d+)?)x\*\*").unwrap().captures(&lines[i]).and_then(|c| c[1].parse::<f64>().ok()));
    let (Some(n0), Some(e0), Some(a0), Some(avg0)) = (n0, e0, a0, avg0) else { return Err("the estimation log's coefficient block wasn't found".into()) };
    let n1 = n0 + rows.len() as f64;
    let e1 = e0 + rows.iter().map(|r| r.1).sum::<f64>();
    let a1 = a0 + rows.iter().map(|r| r.2).sum::<f64>();
    let avg1 = (avg0 * n0 + rows.iter().map(|r| r.2 / r.1).sum::<f64>()) / n1;
    let bold = Regex::new(r"\*\*~?\d+(?:\.\d+)?x\*\*").unwrap();
    for l in lines.iter_mut() {
        if l.starts_with("**Data points:**") {
            *l = format!("**Data points:** {}", n1 as i64);
        } else if l.starts_with("**Total estimated:**") {
            *l = format!("**Total estimated:** {} | **Total actual:** ~{}", fmt_hours(e1), fmt_hours(a1));
        } else if l.starts_with("**Last updated:**") {
            *l = format!("**Last updated:** {week}");
        } else if l.starts_with("| Total actual ÷ total estimate") {
            *l = bold.replace(l, format!("**{:.2}x**", a1 / e1).as_str()).to_string();
        } else if l.starts_with("| Average of individual ratios") {
            *l = bold.replace(l, format!("**~{avg1:.2}x**").as_str()).to_string();
        }
    }
    Ok((join(lines), rows.len()))
}

/// The events file without the approved day blocks. Only whole days that were ticked are removed.
pub fn remove_days(events: &str, days: &[String]) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut skip = false;
    for l in events.lines() {
        if l.starts_with('#') {
            skip = l.strip_prefix("### ").and_then(|r| r.get(..10)).is_some_and(|d| days.iter().any(|x| x == d));
        }
        if !skip {
            out.push(l);
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// Next week's sprint note from the template (or an existing one with blank parts filled).
#[allow(clippy::too_many_arguments)]
pub fn next_week(note: &str, week: &str, monday: &str, sunday: &str, c: &Close, events: &[String], linked: &[(String, String)], n: &Names) -> Result<String, String> {
    let number = week.rsplit('W').next().unwrap_or_default();
    let mut text = note.replace("YYYY-MM-DD", monday).replace("(Sprint WW)", &format!("(Sprint W{number})"));
    if !text.starts_with("---\n") {
        text = format!("---\ntags: [weekly, sprint]\nweek: {week}\ndates: {monday} / {sunday}\n---\n\n{text}");
    }
    let mut l: Vec<String> = text.lines().map(String::from).collect();
    let current = section_text(&text, GOAL);
    let unfilled = current.is_empty() || current.starts_with("*One sentence");
    if unfilled && !one_line(&c.next_goal).is_empty() {
        let mut body = vec![one_line(&c.next_goal)];
        let top: Vec<String> = c.priorities.iter().map(|p| one_line(p)).filter(|p| !p.is_empty()).enumerate().map(|(i, p)| format!("{}. {p}", i + 1)).collect();
        if !top.is_empty() {
            body.push(String::new());
            body.push("**Top 3 sprint priorities**".into());
            body.extend(top);
        }
        rf::set_body(&mut l, GOAL, &body)?;
    }
    if !events.is_empty() && group_heading(&l, n, "Events this week").is_none() {
        let at = ["School", "Physical Fitness", "Home"].iter().find_map(|g| group_heading(&l, n, g).map(|(h, _)| h)).or_else(|| group_heading(&l, n, QUEUE).map(|(h, _)| h));
        if let Some(at) = at {
            let mut block = vec!["### Events this week".to_string(), "*(from [[Upcoming Events]])*".to_string()];
            block.extend(events.iter().cloned());
            block.push(String::new());
            l.splice(at..at, block);
        }
    }
    for (group, line) in linked {
        let have = l.iter().any(|x| link_of(x).is_some_and(|t| Some(t) == link_of(line)));
        if !have {
            add_to_group(&mut l, n, group, vec![format!("- [ ] {line}")]);
        }
    }
    if !l.iter().any(|x| x.contains("Open Monday with /bow")) {
        if let Some((a, _)) = section(&l, &n.backlog) {
            l.splice(a..a, ["> Open Monday with /bow to finalize the backlog, set capacity and confirm the week.".to_string(), String::new()]);
        }
    }
    Ok(join(l))
}

/// The review to schedule when next Monday starts a new month or quarter: (title, estimate).
pub fn boundary(today: &str, next_monday: &str) -> Option<(String, String)> {
    let month = |d: &str| d.get(5..7).and_then(|m| m.parse::<u32>().ok()).unwrap_or(0);
    if today.get(..7) == next_monday.get(..7) {
        return None;
    }
    let q = |d: &str| (month(d) - 1) / 3 + 1;
    let year = next_monday.get(..4).unwrap_or_default();
    if today.get(..4) != next_monday.get(..4) || q(today) != q(next_monday) {
        Some((format!("Quarterly Review (boq) — {year}-Q{}", q(next_monday)), "1h".into()))
    } else {
        Some((format!("Monthly Check-In (bom) — {}", next_monday.get(..7).unwrap_or_default()), "15m".into()))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RetroRequest {
    week: String,
    items: Vec<Item>,
    extra_done: Vec<String>,
}

impl Core {
    /// Every open backlog note: (title, area, path).
    pub(crate) async fn backlog_index(&self) -> Result<Vec<(String, String, String)>, String> {
        let p = crate::profile::get();
        let mut out = Vec::new();
        for area in &p.backlog.areas {
            let dir = format!("{}/{area}", p.vault.backlog);
            for f in self.list_notes(&dir).await? {
                out.push((f.trim_end_matches(".md").to_string(), area.clone(), format!("{dir}/{f}")));
            }
        }
        Ok(out)
    }

    /// Links items to their backlog notes and fills estimates and actuals those notes already have.
    async fn attach_files(&self, items: &mut [Item]) -> Result<(), String> {
        let index = self.backlog_index().await?;
        for i in items.iter_mut() {
            let Some(link) = link_of(&i.text) else { continue };
            let Some((_, _, path)) = index.iter().find(|(t, _, _)| t.eq_ignore_ascii_case(&link)) else { continue };
            i.file = path.clone();
            let note = self.read_if_there(path).await?.unwrap_or_default();
            let est = rf::property(&note, "estimate");
            if i.estimate.is_empty() {
                i.estimate = est;
            }
            if i.actual.is_empty() {
                i.actual = rf::property(&note, "actual");
            }
        }
        Ok(())
    }

    fn week_param(q: &str) -> Result<(String, String, String), String> {
        let t = today();
        let week = if q.is_empty() { week_of(&t) } else { q.to_string() };
        let c = Regex::new(r"^(\d{4})-W(\d{2})$").unwrap().captures(&week).ok_or("the week must look like 2026-W49")?;
        let (y, w): (i64, i64) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
        // 4 January is always in week 1.
        let monday = shift(&monday_of(&format!("{y}-01-04")), &format!("+{} week", w - 1));
        let sunday = shift(&monday, "+6 day");
        Ok((week, monday, sunday))
    }

    async fn week_note(&self, week: &str) -> Result<(String, String), String> {
        let path = crate::profile::get().week_path(week);
        let note = self.read_required(&path).await.map_err(|_| format!("there is no sprint note at {path}; close last week first, or create it from the template"))?;
        Ok((path, note))
    }

    /// The week's sprint note, or a new one from the template when there isn't one yet (not yet written).
    async fn week_note_or_template(&self, week: &str, monday: &str, sunday: &str) -> Result<(String, String, bool), String> {
        let p = crate::profile::get();
        let path = p.week_path(week);
        if let Some(t) = self.read_if_there(&path).await? {
            return Ok((path, t, true));
        }
        if sunday < today().as_str() {
            return Err(format!("there is no sprint note at {path}; a closed week is in the archive"));
        }
        let template = self.read_required(&p.week_template_path()).await?;
        let events = self.read_if_there(&crate::extract::events_path()).await?.unwrap_or_default();
        let note = next_week(&template, week, monday, sunday, &Close::default(), &week_events(&events, monday), &[], &Names::from_profile())?;
        Ok((path, note, false))
    }

    pub(crate) async fn bow_form(&self, q: &std::collections::HashMap<String, String>) -> Result<Value, String> {
        let (week, monday, sunday) = Self::week_param(q.get("week").map(String::as_str).unwrap_or_default())?;
        let n = Names::from_profile();
        let p = crate::profile::get();
        let (path, note, exists) = self.week_note_or_template(&week, &monday, &sunday).await?;
        let mut items = sprint_items(&note, &n, &p.week.labels.active_list);
        self.attach_files(&mut items).await?;
        let last = week_of(&shift(&monday, "-1 week"));
        let mut previous = self.read_if_there(&format!("{}/Weekly/{last}/{last}.md", p.vault.archive)).await?;
        if previous.is_none() {
            previous = self.read_if_there(&p.week_path(&last)).await?;
        }
        let change = previous.map(|t| rf::field(&t, RETRO, "One thing to change next sprint")).filter(|v| !rf::placeholder(v)).unwrap_or_default();
        let events = self.read_if_there(&crate::extract::events_path()).await?.unwrap_or_default();
        let days: Vec<Value> = (0..7)
            .map(|k| {
                let d = shift(&monday, &format!("+{k} day"));
                json!({ "date": d, "name": fmt_date(&d, "%a %-m/%-d"), "events": rf::event_blocks(&events, &d) })
            })
            .collect();
        let inbox = self.list_notes(&p.vault.inbox).await?;
        let backlog: Vec<Value> = self.backlog_index().await?.into_iter().map(|(title, area, _)| json!({ "title": title, "area": area, "group": group_for_area(&area) })).collect();
        let available = rf::section(&note.lines().map(String::from).collect::<Vec<_>>(), CAPACITY)
            .and_then(|_| note.lines().find(|l| l.starts_with("| Available")).and_then(|l| l.split('|').nth(2)).and_then(hours))
            .map(|h| format!("{h}"))
            .unwrap_or_default();
        Ok(json!({ "week": week, "monday": monday, "sunday": sunday, "path": path, "items": items, "change": change, "days": days, "inbox": inbox.len(), "backlog": backlog, "available": available, "goal": goal_text(&note), "priorities": priorities(&note), "check": check_answers(&note), "exists": exists, "wip": WIP,
            "reviewed": !rf::field(&note, REVIEW, "Completed").is_empty() }))
    }

    pub(crate) async fn bow_post(&self, action: &str, body: Value) -> Result<Value, String> {
        if action != "apply" {
            return Err("unknown action".into());
        }
        let plan: Plan = serde_json::from_value(body).map_err(|e| e.to_string())?;
        let (week, monday, sunday) = Self::week_param(&plan.week)?;
        let n = Names::from_profile();
        let p = crate::profile::get();
        let (path, note, exists) = self.week_note_or_template(&week, &monday, &sunday).await?;
        let mut loaded = sprint_items(&note, &n, &p.week.labels.active_list);
        self.attach_files(&mut loaded).await?;
        let new = apply_plan(&note, &plan, &n, &p.week.labels.active_list, &loaded)?;
        self.write_checked(&path, &new).await?;
        let mut done = vec![format!("{} {path}", if exists { "Updated" } else { "Created" })];
        // estimates entered here are kept on the backlog notes that lacked one
        for i in plan.items.iter().filter(|i| !i.file.is_empty() && hours(&i.estimate).is_some()) {
            if !crate::backlog_edit::allowed_path(&i.file) {
                continue;
            }
            if let Some(t) = self.read_if_there(&i.file).await? {
                if rf::property(&t, "estimate").is_empty() {
                    let new = crate::backlog_edit::set_field(&t, "estimate", &one_line(&i.estimate));
                    self.write_checked(&i.file, &new).await?;
                    done.push(format!("Estimate saved on {}", i.file));
                }
            }
        }
        // daily notes: time blocks for what has a day, and stubs if asked
        let events = self.read_if_there(&crate::extract::events_path()).await?.unwrap_or_default();
        let dn = rf::Names::from_profile();
        for k in 0..7 {
            let date = shift(&monday, &format!("+{k} day"));
            if date > sunday {
                break;
            }
            let placed: Vec<&Item> = plan.items.iter().filter(|i| i.day == date && i.state != "cut" && !i.done).collect();
            let stub = plan.stubs && k < 5 && date >= today();
            if placed.is_empty() && !stub {
                continue;
            }
            let (t, exists) = self.note_or_template(&date).await?;
            let mut rows = rf::table(&t, &dn.focus);
            if !exists {
                rows = rf::event_blocks(&events, &date);
            }
            for i in &placed {
                let what = plain(&i.text);
                if !rows.iter().any(|r| same_task(&r.what, &what)) {
                    rows.push(Block { time: if i.time.trim().is_empty() { "—".into() } else { one_line(&i.time) }, kind: "Planned (suggested)".into(), what });
                }
            }
            let mut l: Vec<String> = t.lines().map(String::from).collect();
            rf::set_table(&mut l, &dn.focus, &rows)?;
            let tasks: Vec<(String, String)> = placed.iter().map(|i| (if i.group == QUEUE { "Personal / Admin".to_string() } else { i.group.clone() }, one_line(&i.text))).collect();
            rf::add_tasks_for_week(&mut l, &dn.tasks, &tasks);
            let new = join(l);
            if !exists || new.trim_end() != t.trim_end() {
                let day = self.day_note_path(&date).await;
                self.write_checked(&day, &new).await?;
                done.push(format!("{} {day}", if exists { "Updated" } else { "Created" }));
            }
        }
        Ok(json!({ "done": done }))
    }

    pub(crate) async fn eow_form(&self, q: &std::collections::HashMap<String, String>) -> Result<Value, String> {
        let (week, monday, sunday) = Self::week_param(q.get("week").map(String::as_str).unwrap_or_default())?;
        let n = Names::from_profile();
        let p = crate::profile::get();
        let (path, note) = self.week_note(&week).await?;
        let mut items = sprint_items(&note, &n, &p.week.labels.active_list);
        items.retain(|i| !i.group.is_empty());
        self.attach_files(&mut items).await?;
        for i in items.iter_mut() {
            i.archive = i.done && !i.file.is_empty();
        }
        let dn = rf::Names::from_profile();
        let mut extra: Vec<String> = Vec::new();
        let mut days = Vec::new();
        for k in 0..7 {
            let d = shift(&monday, &format!("+{k} day"));
            let t = self.earlier_note(&d).await;
            if t.is_empty() {
                continue;
            }
            for x in rf::bullets(&t, &dn.end_of_day, "Done") {
                let x = x.replace(" *(not on the list)*", "");
                if !items.iter().any(|i| same_task(&i.text, &x)) && !extra.iter().any(|e| same_task(e, &x)) {
                    extra.push(x);
                }
            }
            let brief = rf::field(&t, &dn.reflection, "Day in brief");
            let vs = |l: &str| rf::field(&t, "### Forecast vs actual", l);
            days.push(json!({ "date": d, "brief": if rf::placeholder(&brief) { String::new() } else { brief }, "watch": vs("Watch for → what happened"), "strive": vs("Strive for → what happened"),
                "captures": section_text(&t, &dn.captures).lines().filter(|l| l.trim_start().starts_with("- ")).map(String::from).collect::<Vec<_>>() }));
        }
        let events = self.read_if_there(&crate::extract::events_path()).await?.unwrap_or_default();
        let now = today();
        let past: Vec<Value> = (0..7)
            .map(|k| shift(&monday, &format!("+{k} day")))
            .filter(|d| *d <= now)
            .filter_map(|d| {
                let b = crate::extract::events_between(&events, &d, &d);
                (!b.is_empty()).then(|| json!({ "date": d, "text": b }))
            })
            .collect();
        let next_mon = shift(&monday, "+7 day");
        let next = week_of(&next_mon);
        let next_events: Vec<String> = week_events(&events, &next_mon);
        let linked: Vec<String> = self.linked_for(&next_mon).await?.into_iter().map(|(_, t)| t).collect();
        let inbox = self.list_notes(&p.vault.inbox).await?;
        Ok(json!({ "week": week, "monday": monday, "sunday": sunday, "path": path, "items": items, "extra_done": extra, "days": days, "past_events": past,
            "next": { "week": next, "monday": next_mon, "events": next_events, "linked": linked, "boundary": boundary(&now, &next_mon).map(|b| b.0) },
            "domains": ["School", "Home", "Physical Fitness", "Projects"], "inbox": inbox.len(),
            "worked": filled(&note, "What worked"), "didnt": filled(&note, "What didn't"), "change": filled(&note, "One thing to change next sprint"), "quality": filled(&note, "Quality") }))
    }

    /// Backlog notes whose `Linked:` line names a date in the week starting `monday`: (group, link).
    async fn linked_for(&self, monday: &str) -> Result<Vec<(String, String)>, String> {
        let days: Vec<String> = (0..7).map(|k| format!("[[{}]]", shift(monday, &format!("+{k} day")))).collect();
        let mut out = Vec::new();
        for (title, area, path) in self.backlog_index().await? {
            let t = self.read_if_there(&path).await?.unwrap_or_default();
            if t.lines().filter(|l| l.starts_with("Linked:")).any(|l| days.iter().any(|d| l.contains(d))) {
                out.push((group_for_area(&area).to_string(), format!("[[{title}]]")));
            }
        }
        Ok(out)
    }

    pub(crate) async fn eow_post(&self, action: &str, body: Value) -> Result<Value, String> {
        let p = crate::profile::get();
        match action {
            "draft" => {
                let r: RetroRequest = serde_json::from_value(body).map_err(|e| e.to_string())?;
                let (_, monday, _) = Self::week_param(&r.week)?;
                let dn = rf::Names::from_profile();
                let mut input = String::new();
                input.push_str(&format!("Completed: {}\n", r.items.iter().filter(|i| i.done).map(|i| plain(&i.text)).chain(r.extra_done.iter().cloned()).collect::<Vec<_>>().join("; ")));
                input.push_str(&format!("Not completed: {}\n", r.items.iter().filter(|i| !i.done).map(|i| format!("{} {}", plain(&i.text), i.note)).collect::<Vec<_>>().join("; ")));
                for k in 0..7 {
                    let d = shift(&monday, &format!("+{k} day"));
                    let t = self.earlier_note(&d).await;
                    let get = |h: &str, l: &str| rf::field(&t, h, l);
                    let line = format!("{d}: {} | watch-for: {} | strive-for: {}", get(&dn.reflection, "Day in brief"), get("### Forecast vs actual", "Watch for → what happened"), get("### Forecast vs actual", "Strive for → what happened"));
                    if !t.is_empty() {
                        input.push_str(&line);
                        input.push('\n');
                    }
                }
                let reply = self.ask_local("week_retro", &input.chars().take(9000).collect::<String>(), 150).await?;
                json_reply(&reply).ok_or_else(|| "the model didn't answer in the expected shape; try again".to_string())
            }
            "apply" => {
                let c: Close = serde_json::from_value(body).map_err(|e| e.to_string())?;
                let (week, monday, sunday) = Self::week_param(&c.week)?;
                let n = Names::from_profile();
                let (path, note) = self.week_note(&week).await?;
                let reviewed = apply_review(&note, &c, &n)?;
                self.write_checked(&path, &reviewed).await?;
                let mut done = vec![format!("Wrote the review in {path}")];
                // Each later step is reported on its own, so a failure says exactly what did and didn't happen.
                match self.eow_rest(&c, &week, &monday, &sunday, &n, &p, &mut done).await {
                    Ok(()) => {}
                    Err(e) => done.push(format!("STOPPED: {e}. Steps after this one did not run.")),
                }
                Ok(json!({ "done": done }))
            }
            _ => Err("unknown action".into()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn eow_rest(&self, c: &Close, week: &str, monday: &str, sunday: &str, n: &Names, p: &crate::profile::Profile, done: &mut Vec<String>) -> Result<(), String> {
        let now = today();
        // actual hours on the backlog notes, then the estimation log
        for i in c.items.iter().filter(|i| i.done && !i.file.is_empty() && !i.actual.trim().is_empty()) {
            if crate::backlog_edit::allowed_path(&i.file) {
                if let Some(t) = self.read_if_there(&i.file).await? {
                    if rf::property(&t, "actual").is_empty() {
                        self.write_checked(&i.file, &crate::backlog_edit::set_field(&t, "actual", &one_line(&i.actual))).await?;
                    }
                }
            }
        }
        let log_path = p.estimation_log_path();
        if let Some(log) = self.read_if_there(&log_path).await? {
            let (new, added) = add_to_log(&log, week, &c.items)?;
            if added > 0 {
                self.write_checked(&log_path, &new).await?;
                done.push(format!("Added {added} row(s) to the estimation log"));
            }
        } else if c.items.iter().any(|i| i.done && !i.actual.trim().is_empty()) {
            done.push(format!("Not logged: there is no estimation log at {log_path}"));
        }
        // archive approved backlog notes
        for i in c.items.iter().filter(|i| i.done && i.archive && !i.file.is_empty()) {
            if !crate::backlog_edit::allowed_path(&i.file) {
                continue;
            }
            let Some(target) = p.archive_target(&i.file) else { continue };
            let Some(t) = self.read_if_there(&i.file).await? else { continue };
            let archived = crate::backlog_edit::archived(&t, "done", &now, week, "")?;
            self.move_note(&i.file, &target, &archived).await?;
            done.push(format!("Archived {target}"));
        }
        let events_path = crate::extract::events_path();
        if !c.remove_events.is_empty() {
            let old = self.read_required(&events_path).await?;
            let allowed: Vec<String> = c.remove_events.iter().filter(|d| d.as_str() >= monday && d.as_str() <= sunday && d.as_str() <= now.as_str()).cloned().collect();
            let new = remove_days(&old, &allowed);
            if new != old {
                self.write_checked(&events_path, &new).await?;
                done.push(format!("Removed {} past day(s) from the calendar", allowed.len()));
            }
        }
        // next week
        let next_mon = shift(monday, "+7 day");
        let next = week_of(&next_mon);
        let next_path = p.week_path(&next);
        let (base, existed) = match self.read_if_there(&next_path).await? {
            Some(t) => (t, true),
            None => (self.read_required(&p.week_template_path()).await?, false),
        };
        let events = self.read_if_there(&events_path).await?.unwrap_or_default();
        let mut linked = self.linked_for(&next_mon).await?;
        if let Some((title, estimate)) = boundary(&now, &next_mon) {
            let area = if p.backlog.areas.iter().any(|a| a == "Self") { "Self" } else { p.backlog.areas.first().map(String::as_str).unwrap_or_default() };
            let item = format!("{}/{area}/{title}.md", p.vault.backlog);
            let closed = match p.archive_target(&item) {
                Some(a) => self.read_if_there(&a).await?.is_some(),
                None => false,
            };
            if !closed && self.read_if_there(&item).await?.is_none() {
                self.create_new(&item, &format!("---\ntags: [action]\nestimate: {estimate}\nactual:\nnext_action: Open the review form in Loki\n---\n\n# {title}\n\nLinked: [[{next_mon}]]\n")).await?;
                done.push(format!("Created {item}"));
            }
            if !closed && !linked.iter().any(|l| l.1.contains(&title)) {
                linked.push((group_for_area(area).to_string(), format!("[[{title}]]")));
            }
        }
        let out = next_week(&base, &next, &next_mon, &shift(&next_mon, "+6 day"), c, &week_events(&events, &next_mon), &linked, n)?;
        if !existed {
            self.create_new(&next_path, &out).await?;
            done.push(format!("Created {next_path}"));
        } else if out.trim_end() != base.trim_end() {
            self.write_checked(&next_path, &out).await?;
            done.push(format!("Updated {next_path}"));
        }
        // archive the closed week, only when approved
        if c.archive_week {
            if sunday > now.as_str() && shift(sunday, "-1 day") > now {
                done.push("Not archived: the week isn't over yet.".into());
                return Ok(());
            }
            let folder = format!("{}/Weekly/{week}", p.vault.archive);
            for k in 0..7 {
                let d = shift(monday, &format!("+{k} day"));
                let from = p.daily_path(&d);
                if let Some(t) = self.read_if_there(&from).await? {
                    self.move_note(&from, &format!("{folder}/{d}.md"), &t).await?;
                    done.push(format!("Archived {d}"));
                }
            }
            let (path, t) = self.week_note(week).await?;
            self.move_note(&path, &format!("{folder}/{week}.md"), &t).await?;
            done.push(format!("Archived the sprint note to {folder}/"));
        }
        Ok(())
    }
}

fn filled(note: &str, label: &str) -> String {
    let v = rf::field(note, RETRO, label);
    if rf::placeholder(&v) { String::new() } else { v }
}

/// One line per day of the week that has calendar entries: `- **Mon 11/30** — a · b`.
pub fn week_events(events: &str, monday: &str) -> Vec<String> {
    (0..7)
        .filter_map(|k| {
            let d = shift(monday, &format!("+{k} day"));
            let items: Vec<String> = crate::needs_you::upcoming_events_raw(events).into_iter().filter(|(x, _)| *x == d).map(|(_, t)| t.replace("**", "")).collect();
            (!items.is_empty()).then(|| format!("- **{}** — {}", fmt_date(&d, "%a %-m/%-d"), items.join(" · ")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names { backlog: "## Sprint Backlog".into(), skip: vec!["Standing Commitments".into(), "Routines".into(), "Done".into(), "Events".into()], routines: "Routines".into() }
    }
    const NOTE: &str = "---\nweek: 2026-W49\n---\n\n# Week\n\n## Sprint Goal\nShip it.\n\n---\n\n## Capacity\n\n| | Hours |\n|---|---|\n| Available (effective) | |\n| Committed (Active + Queue) | |\n| Buffer | **_h (_%)** |\n\n---\n\n## Sprint Backlog\n> Open Monday with /bow to finalize.\n\n> **Active: _/5** | **Done: _**\n\n**Active this sprint:**\n1. Memo draft, ~1h. due Tue\n2. [[Pi Upgrade]]\n\n### Routines\n- [ ] /bow — plan the week\n- [ ] /eow — close the week\n\n### Standing Commitments\n- [ ] Gym\n\n### School\n- [ ] Memo draft (due Tue)\n  - outline first\n- [ ] Reading ~30m\n\n### Projects / Research\n- [ ] [[Pi Upgrade]]\n\n### ⏳ Queue\n*waiting*\n- [ ] Email the office, ~2h\n\n### ✅ Done\n- [x] old\n\n---\n\n## Sprint Review\n*Sun*\n\n**Completed:**\n\n**Returned to backlog:**\n\n---\n\n## Sprint Retrospective\n*Sun*\n\n**What worked:**\n\n**What didn't:**\n\n**One thing to change next sprint:**\n\n**Estimation accuracy:** *(avg ratio)*\n\n**Quality:** *(what did you do)*\n";

    #[test]
    fn hours_are_read_the_ways_they_are_written() {
        for (s, h) in [("1h", 1.0), ("~1h", 1.0), ("15m", 0.25), ("~20 min", 1.0 / 3.0), ("4h45m", 4.75), ("0.5h", 0.5), ("~2.5h *(note)*", 2.5)] {
            assert!((hours(s).unwrap() - h).abs() < 1e-9, "{s}");
        }
        assert!(hours("soon").is_none() && hours("").is_none());
    }

    #[test]
    fn the_sprint_is_read_with_active_queue_and_estimates() {
        let v = sprint_items(NOTE, &names(), "Active this sprint");
        let got: Vec<(&str, &str, &str)> = v.iter().map(|i| (i.group.as_str(), i.state.as_str(), i.estimate.as_str())).collect();
        assert_eq!(got, [("School", "active", "1h"), ("School", "keep", "0.5h"), ("Projects / Research", "active", ""), ("Queue", "queue", "2h")]);
        assert!(!v.iter().any(|i| i.text == "Gym" || i.text == "old"));
    }

    #[test]
    fn planning_moves_lines_does_the_math_and_holds_the_limit() {
        let n = names();
        let mut items = sprint_items(NOTE, &n, "Active this sprint");
        items[0].state = "queue".into();
        items[1].state = "cut".into();
        items[3].state = "active".into();
        items.push(Item { text: "New thing".into(), group: "Home".into(), state: "active".into(), estimate: "1.5h".into(), new: true, ..Default::default() });
        let p = Plan { items: items.clone(), available: "10".into(), retro_answer: "yes".into(), change: "plan earlier".into(), ..Default::default() };
        assert_eq!(capacity(&items, "10"), Capacity { available: 10.0, committed: 4.5, buffer: 5.5, percent: 55, unestimated: 1, active: 3 });
        let out = apply_plan(NOTE, &p, &n, "Active this sprint", &[]).unwrap();
        assert!(out.contains("| Available (effective) | 10h |") && out.contains("| Committed (Active + Queue) | 4.5h (1 not estimated) |") && out.contains("**5.5h (55%)**"), "{out}");
        assert!(out.contains("**Active this sprint:**\n1. [[Pi Upgrade]]\n2. Email the office, ~2h\n3. New thing, ~1.5h\n") && out.contains("**Active: 3/5** | **Done: 0**"));
        assert!(!out.contains("Reading") && !out.contains("Open Monday"));
        let queue = &out[out.find("### ⏳ Queue").unwrap()..out.find("### ✅ Done").unwrap()];
        assert!(queue.contains("- [ ] Memo draft (due Tue)\n  - outline first"), "sub-lines travel with their task: {queue}");
        assert!(out.contains("### Home\n- [ ] New thing") && out.contains("**Last week's change:** plan earlier → yes") && out.contains("- [x] /bow") && out.contains("- [ ] Gym"));
        let too_many = Plan { items: (0..6).map(|k| Item { text: format!("t{k}"), state: "active".into(), new: true, ..Default::default() }).collect(), ..Default::default() };
        assert!(apply_plan(NOTE, &too_many, &n, "Active this sprint", &[]).unwrap_err().contains("limit"));
    }

    #[test]
    fn the_plan_writes_the_goal_top_three_and_check() {
        let n = names();
        let note = NOTE.replace("Ship it.\n", "*One sentence: what does a successful week look like?*\n").replace("## Sprint Backlog\n", "## Slow Productivity Check\n*Answer first.*\n\n- **Cut:** What am I carrying?\n- **Pace:** What's one thing I'm rushing?\n- **Quality:** What does well look like?\n- **Mission:** *(open priorities)*\n- **Permanent notes:** *(scan)*\n\n---\n\n## Sprint Backlog\n");
        assert_eq!((goal_text(&note), priorities(&note).len(), check_answers(&note)), (String::new(), 0, vec![String::new(); 5]));
        let items = sprint_items(&note, &n, "Active this sprint");
        let p = Plan { items: items.clone(), goal: "Rest well".into(), priorities: vec!["a".into(), "b".into(), "".into()], check: vec!["The old list".into(), "".into(), "Good prose".into(), "".into(), "".into()], retro_answer: "yes".into(), ..Default::default() };
        let out = apply_plan(&note, &p, &n, "Active this sprint", &[]).unwrap();
        assert!(out.contains("## Sprint Goal\nRest well\n\n**Top 3 sprint priorities**\n1. a\n2. b\n**Last week's change:** yes\n\n---"), "{out}");
        assert!(out.contains("- **Cut:** The old list\n- **Pace:** What's one thing I'm rushing?\n- **Quality:** Good prose\n- **Mission:** *(open priorities)*"), "{out}");
        assert_eq!((goal_text(&out), priorities(&out), check_answers(&out)[2].clone()), ("Rest well".to_string(), vec!["a".to_string(), "b".into()], "Good prose".to_string()));
        assert_eq!(apply_plan(&out, &p, &n, "Active this sprint", &[]).unwrap(), out, "saving again changes nothing");
        // Blank answers erase nothing, and a fourth priority the form doesn't show stays.
        let four = out.replace("2. b\n", "2. b\n3. c\n4. d\n");
        let q = Plan { items, goal: "Rest more".into(), priorities: vec!["a".into(), "B".into(), "c".into()], ..Default::default() };
        let out = apply_plan(&four, &q, &n, "Active this sprint", &[]).unwrap();
        assert!(out.contains("Rest more\n\n**Top 3 sprint priorities**\n1. a\n2. B\n3. c\n4. d\n") && out.contains("- **Cut:** The old list"), "{out}");
    }

    #[test]
    fn saving_an_unchanged_plan_leaves_your_wording_alone() {
        let n = names();
        let note = NOTE.replace("1. Memo draft, ~1h. due Tue", "1. Memo draft: the long description, ~1h. HARD DUE Tue *(email it)*").replace("| Available (effective) | |", "| Available (effective) | 10h |").replace("| Committed (Active + Queue) | |", "| Committed (my own note) | 3h |");
        let items = sprint_items(&note, &n, "Active this sprint");
        let p = Plan { items: items.clone(), available: "10".into(), ..Default::default() };
        let out = apply_plan(&note, &p, &n, "Active this sprint", &[]).unwrap();
        assert!(out.contains("1. Memo draft: the long description, ~1h. HARD DUE Tue *(email it)*\n2. [[Pi Upgrade]]") && out.contains("| Committed (my own note) | 3h |"), "{out}");
        let mut changed = items;
        changed[0].estimate = "2h".into();
        changed[3].state = "active".into();
        let out = apply_plan(&note, &Plan { items: changed, available: "10".into(), ..Default::default() }, &n, "Active this sprint", &[]).unwrap();
        assert!(out.contains("1. Memo draft: the long description, ~2h. HARD DUE Tue *(email it)*\n2. [[Pi Upgrade]]\n3. Email the office, ~2h") && out.contains("| Committed (Active + Queue) | 4h (1 not estimated) |"), "{out}");
    }

    #[test]
    fn closing_fills_the_review_without_rewriting_the_backlog() {
        let n = names();
        let mut items = sprint_items(NOTE, &n, "Active this sprint");
        items.retain(|i| !i.group.is_empty());
        items[0].done = true;
        items[0].actual = "2h".into();
        items[3].note = "waiting on a reply".into();
        let c = Close { items, extra_done: vec!["Fixed the gate".into()], worked: "Mornings.".into(), domains: vec![Domain { name: "School".into(), status: "on track".into(), note: "".into() }], ..Default::default() };
        let out = apply_review(NOTE, &c, &n).unwrap();
        assert!(out.contains("**Completed:**\n- Memo draft (due Tue) — est: 1h / actual: 2h\n- Fixed the gate *(not in sprint)*"), "{out}");
        assert!(out.contains("- Email the office, ~2h — waiting on a reply") && out.contains("**By domain:**\n- School: on track"));
        assert!(out.contains("**What worked:** Mornings.") && out.contains("**Estimation accuracy:** 2.00x") && out.contains("**Quality:** *(what did you do)*"));
        assert!(out.contains("- [x] Memo draft (due Tue)\n  - outline first") && out.contains("**Done: 1**") && out.contains("- [x] /eow"));
        assert_eq!(apply_review(&out, &c, &n).unwrap(), out);
    }

    #[test]
    fn the_estimation_log_grows_and_both_coefficients_move() {
        let log = "# Log\n| Item | Sprint | Estimate | Actual | Ratio |\n|---|---|---|---|---|\n| [[A]] | 2026-W48 | 1h | 1h | 1.0x |\n\n## Correction Coefficient\n**Data points:** 9\n**Total estimated:** 10h | **Total actual:** ~11h\n**Last updated:** 2026-W48\n\n| Method | Coefficient | Use for |\n|---|---|---|\n| Total actual ÷ total estimate | **1.10x** | x |\n| Average of individual ratios | **~1.20x** | y |\n";
        let items = vec![Item { text: "[[B]] thing".into(), done: true, estimate: "2h".into(), actual: "4h".into(), ..Default::default() }, Item { text: "no actual".into(), done: true, estimate: "1h".into(), ..Default::default() }];
        let (out, added) = add_to_log(log, "2026-W49", &items).unwrap();
        assert_eq!(added, 1);
        assert!(out.contains("| [[A]] | 2026-W48 | 1h | 1h | 1.0x |\n| [[B]] | 2026-W49 | 2h | 4h | 2.00x |\n"));
        assert!(out.contains("**Data points:** 10") && out.contains("**Total estimated:** 12h | **Total actual:** ~15h") && out.contains("**1.25x**") && out.contains("**~1.28x**") && out.contains("2026-W49"));
        assert_eq!(add_to_log(&out, "2026-W49", &items).unwrap().1, 0, "not logged twice");
        assert!(add_to_log("# nothing", "2026-W49", &items).is_err());
    }

    #[test]
    fn only_ticked_days_leave_the_calendar() {
        let e = "# E\n\n## 2026-11\n\n### 2026-11-30 — Monday\n- a\n  - sub\n\n### 2026-12-01 — Tuesday\n- b\n\n## Pending\n- c\n";
        let out = remove_days(e, &["2026-11-30".to_string()]);
        assert!(!out.contains("11-30") && !out.contains("- a") && out.contains("- b") && out.contains("## Pending\n- c") && out.contains("## 2026-11"));
    }

    #[test]
    fn next_week_is_built_and_boundaries_are_noticed() {
        let t = "# Week of YYYY-MM-DD (Sprint WW)\n\n## Sprint Goal\n*One sentence: what?*\n\n---\n\n## Sprint Backlog\n\n### School\n- [ ] \n\n### ⏳ Queue\n- [ ] \n";
        let c = Close { next_goal: "Rest well".into(), priorities: vec!["a".into(), "".into(), "b".into()], ..Default::default() };
        let out = next_week(t, "2026-W50", "2026-12-07", "2026-12-13", &c, &["- **Mon** — x".to_string()], &[("School".to_string(), "[[Paper]]".to_string())], &names()).unwrap();
        assert!(out.starts_with("---\ntags: [weekly, sprint]\nweek: 2026-W50") && out.contains("# Week of 2026-12-07 (Sprint W50)"));
        assert!(out.contains("Rest well\n\n**Top 3 sprint priorities**\n1. a\n2. b") && out.contains("### Events this week") && out.contains("- [ ] [[Paper]]") && out.contains("Open Monday with /bow"));
        assert_eq!(next_week(&out, "2026-W50", "2026-12-07", "2026-12-13", &c, &["- x".to_string()], &[("School".to_string(), "[[Paper]]".to_string())], &names()).unwrap(), out);
        assert_eq!(boundary("2026-11-29", "2026-11-30"), None);
        assert_eq!(boundary("2026-11-29", "2026-12-07").unwrap().0, "Monthly Check-In (bom) — 2026-12");
        assert_eq!(boundary("2026-12-27", "2027-01-04").unwrap().0, "Quarterly Review (boq) — 2027-Q1");
    }
}
