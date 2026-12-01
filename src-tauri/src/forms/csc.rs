//! Schedule intake. A calendar export (PDF, or its text) is read by code: no model is involved. You tick and edit what was found,
//! and the ticked items are merged into the events note without changing a line that is already there. Free text that the reader
//! doesn't recognise can be sent to the local model instead. Meeting links, dial-ins and attendee lists are never kept.

use super::*;
use crate::routine_forms::one_line;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub date: String,
    /// `HHMM`, or empty for an all-day item.
    pub start: String,
    pub end: String,
    pub title: String,
    pub place: String,
    /// Set for items that run over several days ("through Mon 11/30 0800").
    pub until: String,
    /// Ticked in the form.
    pub on: bool,
    /// Why it starts unticked.
    pub why: String,
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

fn hhmm(h: &str, m: &str, ap: &str) -> String {
    let mut h: u32 = h.parse().unwrap_or(0) % 12;
    if ap.eq_ignore_ascii_case("pm") {
        h += 12;
    }
    format!("{h:02}{m}")
}

/// Two-column week views are laid out side by side; read the left column in full, then the right.
fn unfold_columns(text: &str) -> String {
    let day = Regex::new(r"(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday), [A-Z][a-z]+ \d{1,2}, \d{4}").unwrap();
    text.split('\x0c')
        .map(|page| {
            let at = page.lines().find_map(|l| day.find_iter(l).nth(1).map(|m| l[..m.start()].chars().count()));
            let Some(at) = at else { return page.to_string() };
            let cut = |l: &str| {
                let c: Vec<char> = l.chars().collect();
                // The right column can start a few characters early or late; cut at the gap nearest the column start.
                let from = at.saturating_sub(6).min(c.len());
                let to = (at + 2).min(c.len());
                let i = (from..to).rev().find(|&i| i == 0 || c[i - 1] == ' ' && c.get(i).is_some_and(|x| *x != ' ') && i >= 2 && c[i - 2] == ' ').unwrap_or_else(|| at.min(c.len()));
                (c[..i].iter().collect::<String>(), c[i..].iter().collect::<String>())
            };
            let (left, right): (Vec<String>, Vec<String>) = page.lines().map(cut).unzip();
            format!("{}\n{}", left.join("\n"), right.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reads the two calendar layouts: a list with "Mon 11/30/2026 9:00 AM - 10:30 AM" under each title, and a week view with
/// "9:00 AM - 4:30 PM Title Place" under each day heading.
pub fn parse(text: &str) -> Vec<Item> {
    let t = r"(\d{1,2}):(\d{2}) (AM|PM)";
    let day = Regex::new(r"^\s*(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday), ([A-Z][a-z]+) (\d{1,2}), (\d{4})\s*$").unwrap();
    let listed = Regex::new(&format!(r"^\s*(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun) (\d{{1,2}})/(\d{{1,2}})/(\d{{4}}),? {t} (?:- {t}|to (Mon|Tue|Wed|Thu|Fri|Sat|Sun) (\d{{1,2}})/(\d{{1,2}})/\d{{4}}, {t})")).unwrap();
    let timed = Regex::new(&format!(r"^\s*{t} - {t}\s+(\S.*)$")).unwrap();
    let junk = Regex::new(r"(?i)^(\s*$|_{5,}|location:|organizer:|required attendees|optional attendees|resources:|microsoft teams|join:|meeting id|passcode|dial in|\+\d|find a local|phone conference|for organizers|need help|org help|csc students)|<[^>]*@|@[a-z0-9.-]+\.(mil|edu|com)").unwrap();
    let text = unfold_columns(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Item> = Vec::new();
    let mut current = String::new();
    let mut title_at: Option<usize> = None;
    for (i, l) in lines.iter().enumerate() {
        if let Some(c) = day.captures(l) {
            if let Some(m) = MONTHS.iter().position(|m| c[1].eq_ignore_ascii_case(m)) {
                current = format!("{}-{:02}-{:02}", &c[3], m + 1, c[2].parse::<u32>().unwrap_or(0));
            }
            title_at = None;
            continue;
        }
        if let Some(c) = listed.captures(l) {
            let Some(ti) = title_at else { continue };
            let title = one_line(lines[ti]);
            let date = format!("{}-{:02}-{:02}", &c[3], c[1].parse::<u32>().unwrap_or(0), c[2].parse::<u32>().unwrap_or(0));
            let start = hhmm(&c[4], &c[5], &c[6]);
            let (end, until) = match c.get(10) {
                Some(d) => (String::new(), format!("through {} {}/{} {}", d.as_str(), &c[11], &c[12], hhmm(&c[13], &c[14], &c[15]))),
                None => (hhmm(&c[7], &c[8], &c[9]), String::new()),
            };
            // The place is on its own "Location:" line before the next event.
            let place = lines[i + 1..]
                .iter()
                .take_while(|x| !listed.is_match(x) && !day.is_match(x))
                .take(5)
                .find_map(|x| x.trim().strip_prefix("Location:").map(|p| one_line(p)))
                .unwrap_or_default();
            out.push(Item { date, start, end, title, place, until, ..Default::default() });
            title_at = None;
            continue;
        }
        if let Some(c) = timed.captures(l) {
            if !current.is_empty() {
                out.push(Item { date: current.clone(), start: hhmm(&c[1], &c[2], &c[3]), end: hhmm(&c[4], &c[5], &c[6]), title: one_line(&c[7]), ..Default::default() });
            }
            continue;
        }
        if !junk.is_match(l.trim()) {
            title_at = Some(i);
        }
    }
    out.sort_by(|a, b| (&a.date, &a.start, &a.title).cmp(&(&b.date, &b.start, &b.title)));
    out.dedup_by(|a, b| a.date == b.date && a.start == b.start && a.title.eq_ignore_ascii_case(&b.title));
    out
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2 && !["the", "and", "for", "even", "odd"].contains(w)).map(String::from).collect()
}

/// Ticks what is new. Items the calendar already seems to list, and other groups' sections, start unticked with the reason.
pub fn mark(events: &str, items: &mut [Item]) {
    let code = Regex::new(r"\b\d{4}[A-Z]?\b").unwrap();
    for it in items.iter_mut() {
        let block = crate::extract::events_between(events, &it.date, &it.date);
        let mine = words(&it.title);
        let codes: Vec<&str> = code.find_iter(&it.title).map(|m| m.as_str()).collect();
        let squash = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let name = squash(&it.title);
        let (mut listed, mut moved) = (false, false);
        for l in block.lines().filter(|l| l.trim_start().starts_with("- ")) {
            let theirs = words(l);
            // The whole title (so short ones like "PC-B" count), or all of its words.
            let same_title = (name.len() >= 3 && squash(l).contains(&name)) || (!mine.is_empty() && mine.iter().all(|w| theirs.contains(w)));
            let same_time = !it.start.is_empty() && l.contains(&it.start);
            let timed = Regex::new(r"\b([01]\d|2[0-3])[0-5]\d\b").unwrap().is_match(l);
            if same_title && (same_time || it.start.is_empty() || !timed) || (same_time && (codes.iter().any(|c| l.contains(c)) || mine.iter().filter(|w| theirs.contains(w)).count() >= 2)) {
                listed = true;
            } else if same_title {
                moved = true;
            }
        }
        let odd = it.title.to_lowercase().starts_with("odd");
        it.why = if listed { "already on your calendar".into() } else if odd { "odd conference group".into() } else if moved { "on your calendar that day at another time".into() } else { String::new() };
        it.on = !listed && !odd;
    }
}

pub fn lines_for(it: &Item) -> Vec<String> {
    let when = match (it.start.is_empty(), it.end.is_empty()) {
        (true, _) => String::new(),
        (false, true) => format!("{} — ", it.start),
        (false, false) => format!("{}–{} — ", it.start, it.end),
    };
    let mut tail = Vec::new();
    if !it.place.is_empty() {
        tail.push(one_line(&it.place));
    }
    if !it.until.is_empty() {
        tail.push(one_line(&it.until));
    }
    let tail = if tail.is_empty() { String::new() } else { format!(" ({})", tail.join("; ")) };
    vec![format!("- **{when}{}**{tail}", one_line(&it.title.replace("**", "")))]
}

/// Adds the ticked items under their dates. Existing lines are all kept, in order.
pub fn merge(events: &str, items: &[Item], weekday: impl Fn(&str) -> String) -> Result<(String, usize), String> {
    let mut chosen: Vec<&Item> = items.iter().filter(|i| i.on).collect();
    chosen.sort_by(|a, b| (&a.date, &a.start).cmp(&(&b.date, &b.start)));
    let mut text = events.to_string();
    let mut added = 0;
    for it in chosen {
        if !crate::extract::is_date(&it.date) || one_line(&it.title).is_empty() {
            return Err(format!("\"{}\" needs a title and a date as YYYY-MM-DD", it.title));
        }
        let line = lines_for(it);
        if crate::extract::events_between(&text, &it.date, &it.date).lines().any(|l| l == line[0]) {
            continue;
        }
        text = crate::extract::insert_event(&text, &it.date, &weekday(&it.date), &line);
        added += 1;
    }
    if !crate::extract::preserves(events, &text) {
        return Err("stopped: the merge would have changed existing lines. Nothing was written.".into());
    }
    Ok((text, added))
}

/// The text of a PDF, using the system's `pdftotext`. The file is never stored.
pub async fn pdf_text(bytes: Vec<u8>) -> Result<String, String> {
    use tokio::io::AsyncWriteExt;
    if !bytes.starts_with(b"%PDF") {
        return Err("that isn't a PDF".into());
    }
    let mut child = tokio::process::Command::new("pdftotext")
        .args(["-layout", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "this server can't read PDFs (pdftotext isn't installed)".to_string())?;
    let mut input = child.stdin.take().ok_or("couldn't open the PDF reader")?;
    let writer = tokio::spawn(async move {
        let _ = input.write_all(&bytes).await;
    });
    let out = tokio::time::timeout(std::time::Duration::from_secs(40), child.wait_with_output()).await.map_err(|_| "reading the PDF took too long".to_string())?.map_err(|e| e.to_string())?;
    let _ = writer.await;
    if !out.status.success() {
        return Err("the PDF couldn't be read (is it password protected?)".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Request {
    text: String,
    items: Vec<Item>,
}

impl Core {
    pub(crate) async fn csc_form(&self) -> Result<Value, String> {
        Ok(json!({ "events": crate::extract::events_path() }))
    }

    async fn csc_marked(&self, mut items: Vec<Item>) -> Result<Value, String> {
        let events = self.read_required(&crate::extract::events_path()).await?;
        mark(&events, &mut items);
        Ok(json!({ "items": items }))
    }

    pub async fn csc_pdf(&self, bytes: Vec<u8>) -> Result<Value, String> {
        let text = pdf_text(bytes).await?;
        let items = parse(&text);
        if items.is_empty() {
            // Hand the text back so it can be edited or sent to the model.
            return Ok(json!({ "items": [], "text": text.chars().take(20000).collect::<String>() }));
        }
        self.csc_marked(items).await
    }

    pub(crate) async fn csc_post(&self, action: &str, body: Value) -> Result<Value, String> {
        let r: Request = serde_json::from_value(body).map_err(|e| e.to_string())?;
        match action {
            "parse" => self.csc_marked(parse(&r.text)).await,
            "ai" => {
                if r.text.trim().is_empty() {
                    return Err("paste the schedule text first".into());
                }
                let input = format!("TODAY: {}\n\n{}", today(), r.text.chars().take(12000).collect::<String>());
                let reply = self.ask_local("schedule_extract", &input, 180).await?;
                let found: Vec<Item> = json_reply(&reply).and_then(|v| serde_json::from_value(v).ok()).ok_or("the model didn't answer in the expected shape; try again")?;
                let items: Vec<Item> = found.into_iter().filter(|i| crate::extract::is_date(&i.date) && !i.title.trim().is_empty()).take(80).collect();
                self.csc_marked(items).await
            }
            "apply" => {
                let path = crate::extract::events_path();
                let old = self.read_required(&path).await?;
                let (new, added) = merge(&old, &r.items, |d| fmt_date(d, "%A"))?;
                if added == 0 {
                    return Ok(json!({ "done": ["Nothing new to add."] }));
                }
                self.write_checked(&path, &new).await?;
                Ok(json!({ "done": [format!("Added {added} item{} to {path}", if added == 1 { "" } else { "s" })] }))
            }
            _ => Err("unknown action".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "11/29/2026 to 12/5/2026\n School Students\n\nMonday, November 30, 2026\n\n Long Weekend\n Thu 11/26/2026, 4:30 PM to Mon 11/30/2026, 8:00 AM\n\n 1407 Lecture\n Mon 11/30/2026 9:00 AM - 10:30 AM\n\n Location: Main Hall\n Organizer: School Students\n Optional Attendees: Doe CIV Jane <jane@example.edu>;\n ______________________\n Microsoft Teams meeting\n Join: https://teams.example/x\n Passcode: abc\n\n Even CG 1406: Topic\n Mon 11/30/2026 12:30 PM - 2:00 PM\n\n Location: CG Rooms\n Odd: 1406 Topic\n Mon 11/30/2026 12:30 PM - 2:00 PM\n\n\nThursday, November 26, 2026\n Long Weekend\n Thu 11/26/2026, 4:30 PM to Mon 11/30/2026, 8:00 AM\n";

    #[test]
    fn the_list_layout_is_read_without_links_or_attendees() {
        let v = parse(LIST);
        assert_eq!(v.iter().map(|i| (i.date.as_str(), i.start.as_str(), i.title.as_str())).collect::<Vec<_>>(), [("2026-11-26", "1630", "Long Weekend"), ("2026-11-30", "0900", "1407 Lecture"), ("2026-11-30", "1230", "Even CG 1406: Topic"), ("2026-11-30", "1230", "Odd: 1406 Topic")]);
        assert_eq!((v[1].end.as_str(), v[1].place.as_str()), ("1030", "Main Hall"));
        assert_eq!((v[0].end.as_str(), v[0].until.as_str()), ("", "through Mon 11/30 0800"));
        let all = format!("{v:?}");
        assert!(!all.contains("teams") && !all.contains('@') && !all.contains("Passcode"));
    }

    #[test]
    fn the_two_column_week_view_keeps_each_item_on_its_own_day() {
        let l = |a: &str, b: &str| format!("{a:<60}{b}");
        let text = [l("Monday, December 14, 2026", "Thursday, December 17, 2026"), l(" 9:00 AM - 4:30 PM Block B CG Rooms", " 9:00 AM - 4:30 PM Block B CG Rooms"), l(" 3:00 PM - 4:30 PM All Call Hall 1", ""), l("", ""), l("Tuesday, December 15, 2026", "Friday, December 18, 2026"), l(" 8:00 AM - 9:00 AM Breakfast", " 1:00 PM - 2:00 PM Outbrief")].join("\n");
        let v = parse(&text);
        assert_eq!(v.iter().map(|i| (&i.date[8..], i.start.as_str(), i.title.as_str())).collect::<Vec<_>>(), [("14", "0900", "Block B CG Rooms"), ("14", "1500", "All Call Hall 1"), ("15", "0800", "Breakfast"), ("17", "0900", "Block B CG Rooms"), ("18", "1300", "Outbrief")]);
    }

    #[test]
    fn only_new_items_are_ticked_and_the_merge_keeps_every_line() {
        let cal = "# Upcoming Events\n\n## 2026-11\n\n### 2026-11-30 — Monday\n- **0900–1030 — 1407 Lecture** (Main Hall)\n- **1230–1400 — 1406: Topic**, even CGs\n\n## 2027-01\n";
        let mut v = parse(LIST);
        mark(cal, &mut v);
        let on: Vec<&str> = v.iter().filter(|i| i.on).map(|i| i.title.as_str()).collect();
        assert_eq!(on, ["Long Weekend"]);
        assert!(v.iter().any(|i| i.why == "already on your calendar"));
        let (new, added) = merge(cal, &v, |_| "Thursday".into()).unwrap();
        assert_eq!(added, 1);
        assert!(new.contains("### 2026-11-26 — Thursday\n- **1630 — Long Weekend** (through Mon 11/30 0800)"));
        assert!(new.find("2026-11-26").unwrap() < new.find("2026-11-30 — Monday").unwrap());
        assert!(crate::extract::preserves(cal, &new));
        assert_eq!(merge(&new, &v, |_| "Thursday".into()).unwrap().1, 0, "running it twice adds nothing");
    }

    #[test]
    fn short_titles_are_recognised_and_a_new_time_is_pointed_out() {
        let cal = "## 2026-12\n\n### 2026-12-07 — Monday\n- **0900–1630 — PC-B** (CG Rooms)\n";
        let it = |start: &str| Item { date: "2026-12-07".into(), start: start.into(), title: "PC-B".into(), ..Default::default() };
        let mut v = vec![it("0900"), it("1300")];
        mark(cal, &mut v);
        assert!(!v[0].on && v[0].why == "already on your calendar");
        assert!(v[1].on && v[1].why.contains("another time"));
    }

    #[tokio::test]
    async fn only_pdfs_are_accepted() {
        assert!(pdf_text(b"hello".to_vec()).await.is_err());
    }
}
