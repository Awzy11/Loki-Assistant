//! Recordings: lectures and seminars recorded on a device, held here until they are
//! transcribed by the speech worker (`/jobs/transcribe-diarize`, Whisper + speaker turns),
//! then written to the vault as a transcript note. Replaces Odin's Echo.
//!
//! Audio and an index (`index.json`) live in `<data>/loki/recordings/`. A recording is
//! `held` (waiting for the user), `queued`/`transcribing`, `done` (note written) or `failed`.
//! A title can be suggested from the day's Focus Windows; it only becomes the title when the
//! user accepts it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Recording {
    pub id: String,
    pub title: String,
    /// From the schedule; shown for confirmation, never applied on its own.
    #[serde(default)]
    pub suggested_title: Option<String>,
    /// Local time the recording started, `YYYY-MM-DD HH:MM`.
    pub recorded_at: String,
    #[serde(default)]
    pub duration_s: Option<f64>,
    #[serde(default)]
    pub bytes: u64,
    pub file: String,
    pub status: String,
    #[serde(default)]
    pub job_id: Option<String>,
    #[serde(default)]
    pub vault_path: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub source: String,
    /// A transcript note migrated from Muninn that looks like the same session.
    #[serde(default)]
    pub duplicate_of: Option<String>,
    /// Unix seconds when transcription finished (the card keeps done ones for a day after this).
    #[serde(default)]
    pub finished_at: Option<u64>,
}

pub fn dir() -> Option<PathBuf> {
    let d = crate::paths::data_dir()?.join("loki").join("recordings");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn load() -> Vec<Recording> {
    dir().and_then(|d| std::fs::read_to_string(d.join("index.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(list: &[Recording]) {
    if let Some(d) = dir() {
        let tmp = d.join("index.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(list).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(tmp, d.join("index.json"));
        }
    }
}

pub fn list() -> Vec<Recording> {
    let _g = LOCK.lock().unwrap();
    let mut l = load();
    l.sort_by(|a, b| b.recorded_at.cmp(&a.recorded_at));
    l
}

pub fn get(id: &str) -> Option<Recording> {
    list().into_iter().find(|r| r.id == id)
}

fn update(id: &str, f: impl FnOnce(&mut Recording)) -> Option<Recording> {
    let _g = LOCK.lock().unwrap();
    let mut l = load();
    let r = l.iter_mut().find(|r| r.id == id)?;
    f(r);
    let out = r.clone();
    save(&l);
    Some(out)
}

/// Removes the entry and its audio (the transcript note, if any, stays in the vault).
pub fn remove(id: &str) -> bool {
    let _g = LOCK.lock().unwrap();
    let mut l = load();
    let Some(pos) = l.iter().position(|r| r.id == id) else { return false };
    let r = l.remove(pos);
    if let Some(d) = dir() {
        let _ = std::fs::remove_file(d.join(&r.file));
    }
    save(&l);
    true
}

/// Characters that are awkward in vault file names.
pub fn clean_title(t: &str) -> String {
    // "11:10" → "1110" (a time); any other colon or awkward character → a space.
    let cs: Vec<char> = t.chars().collect();
    let s: String = cs
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| {
            if c == ':' && i > 0 && cs[i - 1].is_ascii_digit() && cs.get(i + 1).is_some_and(|n| n.is_ascii_digit()) {
                None
            } else if "/\\:*?\"<>|#^[]".contains(c) {
                Some(' ')
            } else {
                Some(c)
            }
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

/// The Focus Window covering `minute` (or starting within 20 minutes after it), as a title.
pub fn suggest_from_windows(windows: &[(u32, u32, String, String)], minute: u32) -> Option<String> {
    windows
        .iter()
        .find(|(a, b, _, _)| *a <= minute && minute < *b)
        .or_else(|| windows.iter().filter(|(a, _, _, _)| *a > minute && *a - minute <= 20).min_by_key(|(a, _, _, _)| *a))
        .map(|(_, _, kind, who)| if who.trim().is_empty() { kind.clone() } else { who.clone() })
        .map(|t| clean_title(&t))
        .filter(|t| !t.is_empty())
}

async fn suggest(core: &crate::core::Core, recorded_at: &str) -> Option<String> {
    let (date, time) = recorded_at.split_once(' ')?;
    let (h, m) = time.split_once(':')?;
    let minute = h.parse::<u32>().ok()? * 60 + m.get(..2)?.parse::<u32>().ok()?;
    // Today's notes live in the daily folder; closed weeks move to the archive.
    let text = match core.obsidian.read_file(&crate::profile::get().daily_path(date)).await {
        Ok(t) => t,
        Err(_) => {
            let week = crate::conversation_log::date_format_for(date, "%G-W%V")?;
            core.obsidian.read_file(&crate::profile::get().archived_daily_path(&week, date)).await.ok()?
        }
    };
    suggest_from_windows(&crate::needs_you::focus_windows(&text), minute)
}

/// Stores a new recording. `transcribe` starts the job right away; otherwise it is held.
pub async fn add(core: Arc<crate::core::Core>, bytes: Vec<u8>, ext: &str, title: Option<String>, recorded_at: Option<String>, duration_s: Option<f64>, source: &str, transcribe: bool) -> Result<Recording, String> {
    let d = dir().ok_or("no data folder for recordings")?;
    let id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let ext = if ext.chars().all(|c| c.is_ascii_alphanumeric()) && !ext.is_empty() && ext.len() <= 5 { ext } else { "bin" };
    let file = format!("{id}.{ext}");
    std::fs::write(d.join(&file), &bytes).map_err(|e| format!("couldn't save the recording: {e}"))?;
    let recorded_at = recorded_at.filter(|s| s.len() >= 16).unwrap_or_else(|| crate::conversation_log::now_local().chars().take(16).collect());
    let suggested = suggest(&core, &recorded_at).await;
    let title = title.map(|t| clean_title(&t)).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Recording {recorded_at}"));
    let rec = Recording {
        id: id.clone(),
        suggested_title: suggested.filter(|s| *s != title),
        title,
        recorded_at,
        duration_s,
        bytes: bytes.len() as u64,
        file,
        status: "held".into(),
        source: source.into(),
        ..Default::default()
    };
    {
        let _g = LOCK.lock().unwrap();
        let mut l = load();
        l.push(rec.clone());
        save(&l);
    }
    if transcribe {
        start(core, &id)?;
    }
    Ok(get(&id).unwrap_or(rec))
}

pub fn rename(id: &str, title: &str) -> Option<Recording> {
    let t = clean_title(title);
    if t.is_empty() {
        return None;
    }
    update(id, |r| {
        if r.suggested_title.as_deref() == Some(t.as_str()) {
            r.suggested_title = None;
        }
        r.title = t;
    })
}

/// Looks the title up again from the schedule (for recordings added before a suggestion was possible).
pub async fn resuggest(core: &crate::core::Core, id: &str) -> Option<Recording> {
    let r = get(id)?;
    let s = suggest(core, &r.recorded_at).await.filter(|s| *s != r.title);
    update(id, |r| r.suggested_title = s)
}

pub fn reject_suggestion(id: &str) -> Option<Recording> {
    update(id, |r| r.suggested_title = None)
}

/// Starts transcription in the background. Finishing writes the note and notifies the phone.
pub fn start(core: Arc<crate::core::Core>, id: &str) -> Result<(), String> {
    let r = get(id).ok_or("no such recording")?;
    if matches!(r.status.as_str(), "queued" | "transcribing") {
        return Ok(());
    }
    if !crate::speech::configured() {
        return Err("the speech worker isn't set up (no speech_token)".into());
    }
    update(id, |r| {
        r.status = "queued".into();
        r.error = None;
    });
    let id = id.to_string();
    tokio::spawn(async move {
        let outcome = run(&core, &id).await;
        settle(&id, outcome);
    });
    Ok(())
}

/// After a restart: keep waiting on jobs that were already sent to the worker; resend ones that weren't.
pub fn resume_all(core: Arc<crate::core::Core>) {
    for r in list().into_iter().filter(|r| matches!(r.status.as_str(), "queued" | "transcribing")) {
        let core = core.clone();
        tokio::spawn(async move {
            let outcome = match r.job_id.clone() {
                Some(job) => finish(&core, &r.id, &job).await,
                None => run(&core, &r.id).await,
            };
            settle(&r.id, outcome);
        });
    }
}

fn settle(id: &str, outcome: Result<String, String>) {
    let id = id.to_string();
    {
        let r = match outcome {
            Ok(path) => update(&id, |r| {
                r.status = "done".into();
                r.vault_path = Some(path);
                r.finished_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
            }),
            Err(e) => update(&id, |r| {
                r.status = "failed".into();
                r.error = Some(e);
            }),
        };
        if let Some(r) = r {
            let (title, body) = if r.status == "done" { ("Transcript ready", r.title.clone()) } else { ("Transcription failed", format!("{} — {}", r.title, r.error.clone().unwrap_or_default())) };
            crate::push::send_in_background(json!({ "title": title, "body": body, "url": "/", "tag": format!("rec-{}", r.id) }));
        }
    }
}

async fn run(core: &crate::core::Core, id: &str) -> Result<String, String> {
    let r = get(id).ok_or("the recording disappeared")?;
    let d = dir().ok_or("no data folder")?;
    let bytes = std::fs::read(d.join(&r.file)).map_err(|e| format!("couldn't read the audio: {e}"))?;
    let token = crate::speech::token().ok_or("no speech_token")?;
    let base = core.speech_config().worker_url.clone();
    let http = reqwest::Client::builder().timeout(Duration::from_secs(600)).build().map_err(|e| e.to_string())?;
    let part = reqwest::multipart::Part::bytes(bytes).file_name(r.file.clone()).mime_str("application/octet-stream").map_err(|e| e.to_string())?;
    let form = reqwest::multipart::Form::new().part("file", part).text("title", r.title.clone());
    let resp = http.post(format!("{base}/jobs/transcribe-diarize")).bearer_auth(&token).multipart(form).send().await.map_err(|e| format!("couldn't reach the speech worker: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("speech worker error {}", resp.status()));
    }
    let job_id = resp.json::<Value>().await.map_err(|e| e.to_string())?["job_id"].as_str().ok_or("no job id")?.to_string();
    update(id, |r| {
        r.status = "queued".into();
        r.job_id = Some(job_id.clone());
    });
    finish(core, id, &job_id).await
}

/// Waits for the worker's job (it runs one transcription at a time, so others wait as "queued"),
/// then writes the note. The 3-hour limit counts only from when the job starts running.
async fn finish(core: &crate::core::Core, id: &str, job_id: &str) -> Result<String, String> {
    let token = crate::speech::token().ok_or("no speech_token")?;
    let base = core.speech_config().worker_url.clone();
    let http = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    let mut running_since: Option<std::time::Instant> = None;
    let mut misses = 0u32;
    let result = loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let job = match http.get(format!("{base}/jobs/{job_id}")).bearer_auth(&token).send().await {
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => return Err("the worker no longer has this job (it may have restarted): press Retry".into()),
            Ok(resp) => resp.json::<Value>().await.ok(),
            Err(_) => None,
        };
        let Some(job) = job else {
            misses += 1;
            if misses > 360 {
                return Err("the speech worker has been unreachable for an hour".into());
            }
            continue;
        };
        misses = 0;
        match job["status"].as_str() {
            Some("done") => break job["result"].clone(),
            Some("failed") => return Err(job["error"].as_str().unwrap_or("the transcription failed").chars().take(200).collect()),
            Some("running") => {
                if running_since.is_none() {
                    running_since = Some(std::time::Instant::now());
                    update(id, |r| r.status = "transcribing".into());
                }
                if running_since.is_some_and(|t| t.elapsed() > Duration::from_secs(3 * 3600)) {
                    return Err("the transcription ran longer than 3 hours".into());
                }
            }
            Some("queued") if running_since.is_none() => {
                update(id, |r| if r.status != "queued" { r.status = "queued".into() });
            }
            _ => {}
        }
    };
    let r = get(id).ok_or("the recording disappeared")?;
    if let Some(s) = result["duration"].as_f64() {
        update(id, |x| x.duration_s = Some(s));
    }
    let mut note = transcript_note(&r, &result);
    let date = r.recorded_at.get(..10).unwrap_or("");
    let folder = crate::profile::get().vault.transcripts.clone().unwrap_or_else(|| "Transcripts".to_string());
    if let Some(dup) = find_duplicate(core, &folder, date, &note).await {
        let name = dup.rsplit('/').next().unwrap_or(&dup).trim_end_matches(".md").to_string();
        note = note.replacen("\n---\n", &format!("\npossible_duplicate: \"[[{name}]]\"\n---\n"), 1);
        update(id, |x| x.duplicate_of = Some(name.clone()));
        crate::push::send_in_background(json!({ "title": "Possible duplicate transcript", "body": format!("{} looks like {name}", r.title), "url": "/", "tag": format!("recdup-{}", r.id) }));
    }
    let mut path = format!("{folder}/{date} - {}.md", r.title);
    if core.obsidian.read_file(&path).await.is_ok() {
        path = format!("{folder}/{date} - {} ({}).md", r.title, r.recorded_at.get(11..16).unwrap_or("").replace(':', ""));
    }
    core.obsidian.put_content(&path, &note).await.map_err(|e| format!("couldn't write the note: {e}"))?;
    Ok(path)
}

/// Looks for a same-day transcript migrated from Muninn that covers the same session: most of the
/// new transcript's 6-word runs also appear in it. Speaker labels and timestamps are ignored, since
/// the two were diarized separately.
async fn find_duplicate(core: &crate::core::Core, folder: &str, date: &str, note: &str) -> Option<String> {
    if date.is_empty() { return None; }
    let files = core.obsidian.list_files(Some(folder)).await.ok()?;
    let mine = shingles(note);
    if mine.len() < 50 { return None; }
    let mut best: Option<(f64, String)> = None;
    for f in files.into_iter().filter(|f| f.starts_with(date) && f.ends_with(".md")) {
        let path = format!("{folder}/{f}");
        let Ok(text) = core.obsidian.read_file(&path).await else { continue };
        if !text.contains("migrated_from: muninn") { continue; }
        let score = overlap(&mine, &shingles(&text));
        if score >= 0.2 && best.as_ref().map_or(true, |(b, _)| score > *b) { best = Some((score, path)); }
    }
    best.map(|(_, p)| p)
}

fn shingles(text: &str) -> std::collections::HashSet<String> {
    let body = text.split("\n## Transcript").nth(1).unwrap_or(text);
    let words: Vec<String> = body.split_whitespace()
        .filter(|w| !w.contains("SPEAKER_") && !w.starts_with('['))
        .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase())
        .filter(|w| !w.is_empty()).collect();
    words.windows(6).map(|w| w.join(" ")).collect()
}

/// Share of `a`'s runs found in `b`.
fn overlap(a: &std::collections::HashSet<String>, b: &std::collections::HashSet<String>) -> f64 {
    if a.is_empty() { return 0.0; }
    a.iter().filter(|x| b.contains(*x)).count() as f64 / a.len() as f64
}

fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The vault note: front matter, then the transcript with one paragraph per speaker turn.
pub fn transcript_note(r: &Recording, result: &Value) -> String {
    let segs = result["segments"].as_array().cloned().unwrap_or_default();
    let mut body = String::new();
    let mut last = String::new();
    for s in &segs {
        let who = s["speaker"].as_str().unwrap_or("Speaker").to_string();
        let text = s["text"].as_str().unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if who != last {
            body.push_str(&format!("\n\n**{who}** [{}] ", clock(s["start"].as_f64().unwrap_or(0.0))));
            last = who;
        } else {
            body.push(' ');
        }
        body.push_str(text);
    }
    let speakers = result["speaker_count"].as_u64().unwrap_or(0);
    let dur = result["duration"].as_f64().or(r.duration_s).map(clock).unwrap_or_default();
    format!(
        "---\ntags:\n  - transcript\ndate: {}\nrecorded: {}\nduration: \"{}\"\nspeakers: {}\nsource: loki-recordings\n---\n\n# {}\n\n## Summary\n*Ask Loki: \"Summarize this transcript\" to fill this in.*\n\n## Transcript{}\n",
        r.recorded_at.get(..10).unwrap_or(""),
        r.recorded_at,
        dur,
        speakers,
        r.title,
        body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_the_covering_window_or_one_starting_soon() {
        let w = vec![(540, 630, "School".to_string(), "1407 Lecture".to_string()), (750, 840, "School".to_string(), "CG 1406: Topic".to_string())];
        assert_eq!(suggest_from_windows(&w, 545).as_deref(), Some("1407 Lecture"));
        assert_eq!(suggest_from_windows(&w, 735).as_deref(), Some("CG 1406 Topic"));
        assert_eq!(suggest_from_windows(&w, 700), None);
        assert_eq!(clean_title("Recording 2026-12-03 11:10"), "Recording 2026-12-03 1110");
    }

    #[test]
    fn note_groups_speaker_turns() {
        let r = Recording { title: "1407 Lecture".into(), recorded_at: "2026-12-03 11:10".into(), ..Default::default() };
        let res = json!({"segments":[{"speaker":"SPEAKER_00","start":0.0,"text":"Good morning."},{"speaker":"SPEAKER_00","start":2.0,"text":"Let's start."},{"speaker":"SPEAKER_01","start":65.0,"text":"Question."}],"speaker_count":2,"duration":3725.0});
        let n = transcript_note(&r, &res);
        assert!(n.contains("**SPEAKER_00** [0:00] Good morning. Let's start."));
        assert!(n.contains("**SPEAKER_01** [1:05] Question."));
        assert!(n.contains("duration: \"1:02:05\"") && n.contains("# 1407 Lecture"));
    }

    #[test]
    fn spots_the_same_session_despite_different_speaker_labels() {
        let talk = "the joint force commander must balance tempo against sustainment while the adversary contests every line of communication across the theater and that is why we plan branches";
        let a = format!("---\n---\n## Transcript\n\n**SPEAKER_00** [0:00]\n{talk}\n");
        let b = format!("---\nmigrated_from: muninn (echo)\n---\n## Transcript\n\nSPEAKER_03: {talk}\n");
        let other = "## Transcript\n\nsomething else entirely about logistics and the weather in the pacific during the second world war campaign season";
        assert!(overlap(&shingles(&a), &shingles(&b)) > 0.9);
        assert!(overlap(&shingles(&a), &shingles(other)) < 0.05);
    }
}
