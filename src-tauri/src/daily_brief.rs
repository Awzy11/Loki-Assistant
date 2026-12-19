//! The daily brief: once each morning (`[brief] time`, default 05:30) the LOCAL model writes a spoken-style
//! rundown from the home data (schedule, deadlines, upcoming events, mail, headlines and their trends, system
//! alerts, weather, health and fitness), the gpu-box worker reads it aloud to an MP3, and a phone push links to
//! both. Mail is part of the input, so only a local model writes it (email never reaches a cloud model).
//!
//! Stored in `<data>/loki/briefs/<date>.json` + `<date>.mp3`. The audio link carries a per-brief random key so a
//! phone can play it straight from the notification without the API token.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BriefConfig {
    pub enabled: bool,
    /// Local time, HH:MM.
    pub time: String,
    /// Kokoro voice id for the audio; empty = the speech worker's default.
    pub voice: String,
    /// Address the phone uses to reach Loki, for the link in the notification.
    pub public_url: String,
}

impl Default for BriefConfig {
    fn default() -> Self {
        Self { enabled: true, time: "05:30".into(), voice: String::new(), public_url: "https://loki.lan".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Brief {
    pub date: String,
    pub generated_at: u64,
    /// pending / writing / voicing / done / failed
    pub status: String,
    pub markdown: String,
    #[serde(default)]
    pub audio: bool,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub error: Option<String>,
}

pub fn dir() -> Option<PathBuf> {
    let d = crate::paths::data_dir()?.join("loki").join("briefs");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn valid_date(d: &str) -> bool {
    d.len() == 10 && d.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() })
}

pub fn load(date: &str) -> Option<Brief> {
    if !valid_date(date) {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(dir()?.join(format!("{date}.json"))).ok()?).ok()
}

/// The newest brief on disk.
pub fn latest() -> Option<Brief> {
    let mut names: Vec<String> = std::fs::read_dir(dir()?).ok()?.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".json")).collect();
    names.sort();
    load(names.last()?.trim_end_matches(".json"))
}

fn save(b: &Brief) {
    if let Some(d) = dir() {
        let _ = std::fs::write(d.join(format!("{}.json", b.date)), serde_json::to_string_pretty(b).unwrap_or_default());
    }
}

pub fn audio_path(date: &str) -> Option<PathBuf> {
    valid_date(date).then(|| dir().map(|d| d.join(format!("{date}.mp3")))).flatten()
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Kinds of home card the brief reads, in the order it reads them. Finance, Zotero and the rest stay out.
const KINDS: &[&str] = &["shape", "countdowns", "week", "weather", "rhythm", "training", "mail", "news", "signals", "network", "workflows", "leads"];

/// The home data as compact text for the model: each card's title, one-line summary and rows.
pub fn facts(home: &Value) -> String {
    let mut out = String::new();
    out.push_str(&format!("Date: {} ({})\n", home["date"].as_str().unwrap_or(""), home["weekday"].as_str().unwrap_or("")));
    if let Some(items) = home["items"].as_array() {
        out.push_str("\n## Needs you (deadlines and open items)\n");
        for i in items.iter().take(10) {
            out.push_str(&format!("- {}{}\n", i["title"].as_str().unwrap_or(""), i["next_action"].as_str().map(|n| format!(" (next: {n})")).unwrap_or_default()));
        }
    }
    if let Some(cal) = calendar(home["date"].as_str().unwrap_or(""), 14) {
        out.push_str(&format!("\n## Calendar (use these weekdays; never work one out)\n{cal}\n"));
    }
    let cards = home["briefings"].as_array().cloned().unwrap_or_default();
    for kind in KINDS {
        for b in cards.iter().filter(|b| b["kind"].as_str() == Some(kind)) {
            if *kind == "mail" {
                out.push_str(&mail_facts(b));
                continue;
            }
            out.push_str(&format!("\n## {} — {}\n", b["title"].as_str().unwrap_or(kind), b["blurb"].as_str().unwrap_or("")));
            let rows = b["rows"].as_array().cloned().unwrap_or_default();
            let cap = if *kind == "news" { 8 } else if *kind == "mail" { 14 } else { 10 };
            for r in rows.iter().take(cap) {
                let text: String = r["text"].as_str().unwrap_or("").chars().take(if *kind == "news" { 900 } else { 220 }).collect();
                out.push_str(&format!("- {}: {}\n", r["head"].as_str().unwrap_or(""), text));
            }
        }
    }
    out
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// "Thu 2026-12-10 (today), Fri 2026-12-11, …": the model gets weekdays wrong when it works them out itself.
pub fn calendar(date: &str, days: i64) -> Option<String> {
    let p: Vec<i64> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    if p.len() != 3 {
        return None;
    }
    let start = days_from_civil(p[0], p[1], p[2]);
    const WD: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"]; // 1970-01-01 was a Thursday
    Some((0..days).map(|i| {
        let z = start + i;
        let (y, m, d) = civil_from_days(z);
        format!("{} {y:04}-{m:02}-{d:02}{}", WD[z.rem_euclid(7) as usize], if i == 0 { " (today)" } else { "" })
    }).collect::<Vec<_>>().join(", "))
}

/// Mail for the brief: how many arrived in the last day, and only the messages triage marked as needing action
/// (welcome notes, newsletters and FYI mail stay out). Rows read "subject · 5 h ago" under section headings.
fn mail_facts(card: &Value) -> String {
    let rows = card["rows"].as_array().cloned().unwrap_or_default();
    let (mut new, mut section, mut action) = (0usize, String::new(), Vec::new());
    for r in &rows {
        let head = r["head"].as_str().unwrap_or("");
        let text = r["text"].as_str().unwrap_or("");
        if r["heading"].as_bool() == Some(true) {
            section = head.to_string();
            continue;
        }
        if head == "Summary" {
            continue;
        }
        let recent = text.rsplit(" · ").next().and_then(|a| a.strip_suffix(" ago")).map(|a| {
            let mut w = a.split(' ');
            let n: i64 = w.next().and_then(|n| n.parse().ok()).unwrap_or(i64::MAX);
            match w.next() { Some("min") => true, Some("h") => n <= 24, _ => false }
        }) == Some(true);
        if recent {
            new += 1;
        }
        if section.starts_with("Needs action") {
            let subject = text.rsplit_once(" · ").map(|(s, _)| s).unwrap_or(text);
            action.push(format!("- {head}: {subject}"));
        }
    }
    let mut out = format!("\n## Mail\n- New in the last 24 hours: {new} (say this number, not the inbox total)\n");
    if action.is_empty() {
        out.push_str("- Nothing marked as needing him.\n");
    } else {
        out.push_str("- Marked as needing him:\n");
        for a in action.iter().take(5) {
            out.push_str(&format!("  {a}\n"));
        }
    }
    out
}

const PROMPT: &str = "You write the owner's daily brief: a rundown he reads on his phone and hears read aloud while driving or training. \
Write it from the facts below only; never invent events, numbers or headlines. Plain, direct, warm but not chatty; no hype, no alarm. \
Use these sections, each as a `## ` heading, skipping any with nothing in the facts: \
Today (the schedule in time order, and where the open time is), Deadlines (what is due today and in the next few days), \
Coming up (events in the next week), Mail (one line with how many arrived in the last 24 hours, then at most three of the messages marked as needing him, sender and subject only, never message text; if none are marked, say nothing needs him), \
Headlines (four to six, one line each), Trends (two or three patterns the headlines and signals point to, and why they matter to him: a student interested in strategy, technology and markets), \
Systems (anything down, unhealthy, failed or noisy; one line if all is quiet), Weather, Health and fitness (sleep, weight trend, training this week). \
Open with one or two sentences that say what kind of day it is. Keep it under 450 words. Whenever you name a weekday, take it from the Calendar facts. Write times as 0900-style military time. \
Short sentences that read well aloud. Markdown only for the headings and bullet lists.";

/// Markdown to a script for text-to-speech: headings become their own sentences, markup and links go.
pub fn spoken(md: &str) -> String {
    let mut out = String::new();
    for line in md.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let l = l.trim_start_matches('#').trim_start_matches(['-', '*', '•']).trim();
        let mut s = String::new();
        let mut rest = l;
        // [text](url) -> text
        while let Some(i) = rest.find('[') {
            let Some(j) = rest[i..].find("](") else { break };
            let Some(k) = rest[i + j..].find(')') else { break };
            s.push_str(&rest[..i]);
            s.push_str(&rest[i + 1..i + j]);
            rest = &rest[i + j + k + 1..];
        }
        s.push_str(rest);
        let s = s.replace(['*', '_', '`'], "").replace("—", ", ").replace("–", " to ");
        out.push_str(s.trim());
        if !s.trim_end().ends_with(['.', '!', '?', ':']) {
            out.push('.');
        }
        out.push('\n');
    }
    out
}

/// Writes today's brief (or `date`'s), voices it and sends the push. Safe to call again: it rewrites the brief.
pub async fn generate(core: Arc<crate::core::Core>, date: &str, cfg: &BriefConfig, push: bool) -> Result<Brief, String> {
    let mut b = Brief { date: date.to_string(), generated_at: now_unix(), status: "writing".into(), key: format!("{:032x}", rand::random::<u128>()), ..Default::default() };
    save(&b);
    let result = write_and_voice(&core, &mut b, cfg).await;
    match &result {
        Ok(()) => b.status = "done".into(),
        Err(e) => {
            b.status = if b.markdown.is_empty() { "failed".into() } else { "done".into() };
            b.error = Some(e.clone());
        }
    }
    save(&b);
    if push && !b.markdown.is_empty() {
        let first: String = b.markdown.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").chars().take(140).collect();
        let url = if b.audio { format!("{}/api/v1/brief/audio/{}?k={}", cfg.public_url.trim_end_matches('/'), b.date, b.key) } else { "/".into() };
        crate::push::send_in_background(json!({ "title": if b.audio { "Daily brief ▶ tap to listen" } else { "Daily brief" }, "body": first, "url": url, "tag": format!("brief-{}", b.date) }));
    }
    if result.is_err() && b.markdown.is_empty() { Err(b.error.clone().unwrap_or_default()) } else { Ok(b) }
}

async fn write_and_voice(core: &Arc<crate::core::Core>, b: &mut Brief, cfg: &BriefConfig) -> Result<(), String> {
    let home = core.needs_you().await;
    let facts = facts(&home);
    let llm = core.local_llm().ok_or("no local model is available (the brief includes mail, so it is written locally)")?;
    use crate::providers::Message;
    let reply = llm.chat_low_effort(&[Message::system(PROMPT), Message::user(format!("Facts for {}:\n\n{facts}", b.date))]).await.map_err(|e| format!("the local model failed: {e}"))?;
    let md = reply.content.trim().to_string();
    if md.is_empty() {
        return Err("the local model wrote nothing".into());
    }
    b.markdown = md;
    b.status = "voicing".into();
    save(b);
    // The money section is built after the model, from fixed templates, and stored apart from the brief.
    let money = money_section(&b.date).await;
    voice(core, b, cfg, money.as_deref()).await
}

/// Sends the spoken script to the gpu-box worker's TTS queue and saves the MP3.
async fn money_section(date: &str) -> Option<String> {
    let _ = crate::homelab::finance_sync::refresh().await;
    let (snap, _, _) = crate::homelab::finance_sync::current().await?;
    if snap.digest.is_null() {
        return None;
    }
    let (text, speech) = (crate::finance_brief::text(&snap.digest), crate::finance_brief::speech(&snap.digest));
    crate::finance_brief::save(date, &text, &speech);
    Some(speech)
}

async fn voice(core: &crate::core::Core, b: &mut Brief, cfg: &BriefConfig, money: Option<&str>) -> Result<(), String> {
    let token = crate::speech::token().ok_or("no speech_token, so no audio")?;
    let base = core.speech_config().worker_url.clone();
    let http = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    let script = format!("Daily brief for {}.\n{}\n{}", b.date, spoken(&b.markdown), money.unwrap_or(""));
    let form = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(script.into_bytes()).file_name("brief.txt").mime_str("text/plain").map_err(|e| e.to_string())?)
        .text("title", format!("Daily brief {}", b.date))
        .text("voice", if cfg.voice.is_empty() { core.speech_config().tts_voice.clone() } else { cfg.voice.clone() });
    let job: Value = http.post(format!("{base}/jobs/tts")).bearer_auth(&token).multipart(form).send().await.map_err(|e| format!("couldn't reach the speech worker: {e}"))?.json().await.map_err(|e| e.to_string())?;
    let id = job["job_id"].as_str().ok_or("the worker didn't take the job")?.to_string();
    // TTS waits behind any transcriptions in the worker's queue; give it up to two hours.
    for _ in 0..720 {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let Ok(resp) = http.get(format!("{base}/jobs/{id}")).bearer_auth(&token).send().await else { continue };
        let Ok(j) = resp.json::<Value>().await else { continue };
        match j["status"].as_str() {
            Some("done") => {
                let bytes = http.get(format!("{base}/jobs/{id}/audio")).bearer_auth(&token).send().await.map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;
                std::fs::write(audio_path(&b.date).ok_or("no data folder")?, &bytes).map_err(|e| e.to_string())?;
                b.audio = true;
                return Ok(());
            }
            Some("failed") => return Err(format!("text-to-speech failed: {}", j["error"].as_str().unwrap_or("unknown"))),
            _ => {}
        }
    }
    Err("text-to-speech took longer than two hours".into())
}

/// Runs the brief once a day at `cfg.time` (checked every minute; a missed time is caught up the same morning, before noon).
pub fn spawn(core: Arc<crate::core::Core>, cfg: BriefConfig) {
    if !cfg.enabled {
        return;
    }
    let (h, m) = cfg.time.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))).unwrap_or((5, 30));
    let at = h * 60 + m;
    tokio::spawn(async move {
        loop {
            let now = crate::needs_you::clock();
            if now.minutes >= at && now.minutes < 12 * 60 && load(&now.date).is_none_or(|b| b.status == "failed" && now.minutes < at + 30) {
                if let Err(e) = generate(core.clone(), &now.date, &cfg, true).await {
                    eprintln!("[loki-debug] daily brief failed: {e}");
                }
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_script_drops_markup() {
        let md = "## Today\n- **0900–1630** PC-B in the [CG rooms](https://x)\n\nAll quiet";
        assert_eq!(spoken(md), "Today.\n0900 to 1630 PC-B in the CG rooms.\nAll quiet.\n");
    }

    #[test]
    fn facts_keep_needs_and_known_cards_only() {
        let home = json!({ "date": "2026-12-10", "weekday": "Thu", "items": [{ "title": "ESSAY2 paper" }],
            "briefings": [{ "kind": "weather", "title": "Weather", "blurb": "41°", "rows": [{ "head": "Now", "text": "Overcast" }] },
                          { "kind": "finance", "title": "Finance", "blurb": "secret", "rows": [] }] });
        let f = facts(&home);
        assert!(f.contains("ESSAY2 paper") && f.contains("Weather — 41°") && f.contains("Now: Overcast"));
        assert!(!f.contains("secret"));
    }

    #[test]
    fn dates_are_checked() {
        assert!(valid_date("2026-12-10"));
        assert!(!valid_date("../etc/pas"));
    }

    #[test]
    fn calendar_weekdays_are_right() {
        let c = calendar("2026-12-10", 4).unwrap();
        assert_eq!(c, "Thu 2026-12-10 (today), Fri 2026-12-11, Sat 2026-12-12, Sun 2026-12-13");
        assert!(calendar("2026-12-31", 2).unwrap().ends_with("Fri 2027-01-01"));
    }

    #[test]
    fn mail_counts_new_and_keeps_only_action() {
        let card = json!({ "rows": [
            { "head": "Summary", "text": "619 unread" },
            { "head": "Needs action (1)", "text": "", "heading": true },
            { "head": "Registrar", "text": "Schedule change · 3 h ago" },
            { "head": "To review (1)", "text": "", "heading": true },
            { "head": "MCU", "text": "Welcome to a world of learning · 30 h ago" },
            { "head": "Coach", "text": "Plan · 20 min ago" } ] });
        let f = mail_facts(&card);
        assert!(f.contains("last 24 hours: 2"), "{f}");
        assert!(f.contains("Registrar: Schedule change") && !f.contains("MCU"), "{f}");
    }
}
