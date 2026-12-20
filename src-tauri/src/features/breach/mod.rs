//! Breach Watch: incidents reported by the n8n "Breach Watch (hourly)" workflow (`POST /api/v1/breaches`). A report is merged
//! into an existing incident when it is the same breach (same organization, or a near-identical headline, within 48 hours), so a
//! story picked up by five outlets is one incident and one notification. Incidents live in `~/.local/share/loki/breaches.json`;
//! every change re-renders that ISO week's log note in the vault (`10 - Daily/News/Breach Watch/YYYY-Www.md`), which Loki owns.
//! New incidents send a notification whose tap opens `/breach/<id>`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

pub const VAULT_DIR: &str = "10 - Daily/News/Breach Watch";
const MERGE_WINDOW_SECS: u64 = 48 * 3600;
const KEEP_SECS: u64 = 120 * 24 * 3600;

/// One lock for every read-modify-write of the store, held across the vault write.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Source {
    #[serde(default)]
    pub outlet: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub link: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Incident {
    pub id: String,
    pub headline: String,
    #[serde(default)]
    pub entity: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub sources: Vec<Source>,
    pub first_seen: u64,
    pub last_seen: u64,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub week: String,
    #[serde(default)]
    pub seen: bool,
}

/// What n8n posts. `outlet`/`link` describe the reporting article; `sources` may list several at once.
#[derive(Deserialize, Debug, Default, Clone)]
pub struct Report {
    pub headline: String,
    #[serde(default)]
    pub entity: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub outlet: String,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub sources: Vec<Source>,
}

pub struct Outcome {
    pub incident: Incident,
    pub is_new: bool,
}

fn clean(s: &str, n: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>().trim().to_string()
}

fn safe_link(s: &str) -> String {
    let s = clean(s, 500);
    if s.starts_with("https://") || s.starts_with("http://") { s } else { String::new() }
}

/// Lower-case, accents folded ("Nestlé" → "nestle"), punctuation to spaces, single-spaced.
pub fn fold(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let r = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' | 'č' | 'ć' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' | 'ń' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ł' => 'l',
            'ß' => {
                out.push_str("ss");
                continue;
            }
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        out.push(r);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

const STOP: &[&str] = &[
    "the", "and", "for", "after", "says", "say", "with", "its", "was", "has", "hit", "hits", "data", "breach", "breached", "hackers",
    "hacker", "hacked", "attack", "ransomware", "cyberattack", "confirms", "confirmed", "from", "over", "new", "by", "into", "gang",
    "claims", "claim", "stolen", "steal", "leak", "leaked", "security", "incident", "discloses", "disclosed", "million", "customers",
];

fn words(s: &str) -> BTreeSet<String> {
    fold(s).split(' ').filter(|w| w.chars().count() > 2 && !STOP.contains(w)).map(String::from).collect()
}

/// Two headlines about the same story: at least two meaningful words shared, covering 60% of the shorter one.
pub fn similar(a: &str, b: &str) -> bool {
    let (x, y) = (words(a), words(b));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    let shared = x.intersection(&y).count();
    shared >= 2 && shared as f64 / x.len().min(y.len()) as f64 >= 0.6
}

fn names(entity: &str, headline: &str) -> bool {
    let e = fold(entity);
    e.chars().count() >= 3 && format!(" {} ", fold(headline)).contains(&format!(" {e} "))
}

fn same(inc: &Incident, r: &Report) -> bool {
    let (e1, e2) = (fold(&inc.entity), fold(&r.entity));
    if !e1.is_empty() && e1 == e2 {
        return true;
    }
    if names(&inc.entity, &r.headline) || names(&r.entity, &inc.headline) {
        return true;
    }
    similar(&inc.headline, &r.headline) || inc.sources.iter().any(|s| similar(&s.title, &r.headline))
}

fn has(list: &[Source], s: &Source) -> bool {
    list.iter().any(|x| if s.link.is_empty() { x.outlet == s.outlet && x.title == s.title } else { x.link == s.link })
}

/// Adds a report to the list: merged into a matching recent incident, or a new incident at the front. `None` without a headline.
pub fn merge(list: &mut Vec<Incident>, r: Report, now: u64, date: &str, time: &str, week: &str) -> Option<Outcome> {
    let headline = clean(&r.headline, 200);
    if headline.is_empty() {
        return None;
    }
    let r = Report { headline, entity: clean(&r.entity, 80), summary: clean(&r.summary, 300), ..r };
    let mut sources: Vec<Source> = Vec::new();
    let given = r.sources.iter().map(|s| Source { outlet: clean(&s.outlet, 60), title: clean(&s.title, 200), link: safe_link(&s.link) });
    let own = (!r.outlet.is_empty() || !r.link.is_empty()).then(|| Source { outlet: clean(&r.outlet, 60), title: r.headline.clone(), link: safe_link(&r.link) });
    for s in given.chain(own) {
        if !has(&sources, &s) {
            sources.push(s);
        }
    }
    if let Some(inc) = list.iter_mut().find(|i| now.saturating_sub(i.last_seen) <= MERGE_WINDOW_SECS && same(i, &r)) {
        let before = inc.sources.len();
        for s in sources {
            if !has(&inc.sources, &s) {
                inc.sources.push(s);
            }
        }
        if inc.sources.len() > before {
            inc.last_seen = now;
        }
        if inc.entity.is_empty() {
            inc.entity = r.entity;
        }
        if inc.summary.is_empty() {
            inc.summary = r.summary;
        }
        return Some(Outcome { incident: inc.clone(), is_new: false });
    }
    let mut n = 0;
    let id = loop {
        let id = format!("b{now}{n}");
        if !list.iter().any(|i| i.id == id) {
            break id;
        }
        n += 1;
    };
    let inc = Incident {
        id,
        headline: r.headline,
        entity: r.entity,
        summary: r.summary,
        sources,
        first_seen: now,
        last_seen: now,
        date: date.to_string(),
        time: time.to_string(),
        week: week.to_string(),
        seen: false,
    };
    list.insert(0, inc.clone());
    Some(Outcome { incident: inc, is_new: true })
}

fn md_text(s: &str) -> String {
    s.replace('[', "(").replace(']', ")").replace('\n', " ")
}

fn md_link(s: &str) -> String {
    s.replace(' ', "%20").replace('(', "%28").replace(')', "%29")
}

/// The week's log note: one `##` per day, one `###` per incident, oldest first.
pub fn render_week(week: &str, list: &[Incident]) -> String {
    let mut items: Vec<&Incident> = list.iter().filter(|i| i.week == week).collect();
    items.sort_by_key(|i| i.first_seen);
    let mut s = format!(
        "---\ntype: breach-log\nweek: {week}\ngenerated_by: loki\n---\n\n# Breach Watch — {week}\n\n> Kept by Loki from the Breach Watch feed and rewritten on every new report, so keep your own notes in another note.\n"
    );
    if items.is_empty() {
        s.push_str("\nNo incidents yet.\n");
    }
    let mut day = "";
    for i in items {
        if i.date != day {
            day = &i.date;
            s.push_str(&format!("\n## {day}\n"));
        }
        s.push_str(&format!("\n### {} — {}\n", i.time, md_text(&i.headline)));
        if !i.entity.is_empty() {
            s.push_str(&format!("- **Organization:** {}\n", md_text(&i.entity)));
        }
        if !i.summary.is_empty() {
            s.push_str(&format!("- **Summary:** {}\n", md_text(&i.summary)));
        }
        let n = i.sources.len();
        s.push_str(&format!("- **Reported by:** {n} outlet{}\n", if n == 1 { "" } else { "s" }));
        for src in &i.sources {
            let label = match (src.outlet.is_empty(), src.title.is_empty()) {
                (false, false) => format!("{}: {}", src.outlet, src.title),
                (false, true) => src.outlet.clone(),
                _ => src.title.clone(),
            };
            if src.link.is_empty() {
                s.push_str(&format!("  - {}\n", md_text(&label)));
            } else {
                s.push_str(&format!("  - [{}]({})\n", md_text(&label), md_link(&src.link)));
            }
        }
    }
    s
}

fn file() -> Option<PathBuf> {
    crate::paths::data_dir().map(|d| d.join("loki").join("breaches.json"))
}

pub fn load() -> Vec<Incident> {
    file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(list: &[Incident]) -> Result<(), String> {
    let p = file().ok_or("no data folder")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn notify(i: &Incident) {
    let who = if i.entity.is_empty() { &i.headline } else { &i.entity };
    let title: String = format!("Breach Watch: {who}").chars().take(80).collect();
    let body: String = (if i.summary.is_empty() { &i.headline } else { &i.summary }).chars().take(240).collect();
    let message = serde_json::json!({ "title": title, "body": body, "url": format!("/breach/{}", i.id), "tag": format!("breach-{}", i.id) });
    crate::proactive::remember(&message, &crate::needs_you::clock().date);
    crate::push::send_in_background(message);
}

/// Stores one report, rewrites that week's vault note, and notifies for a new incident. A vault failure is logged, not fatal:
/// the incident is already saved and shows in the panel.
pub async fn record(obsidian: &dyn crate::note_store::NoteStore, r: Report) -> Result<Outcome, String> {
    let _one = ONE.lock().await;
    let c = crate::needs_you::clock();
    let now = now_secs();
    let time = format!("{:02}{:02}", c.minutes / 60, c.minutes % 60);
    let mut list = load();
    list.retain(|i| i.first_seen + KEEP_SECS > now);
    let out = merge(&mut list, r, now, &c.date, &time, &c.iso_week).ok_or("a headline is needed")?;
    save(&list)?;
    let week = out.incident.week.clone();
    if !week.is_empty() {
        let path = format!("{VAULT_DIR}/{week}.md");
        if let Err(e) = obsidian.put_content(&path, &render_week(&week, &list)).await {
            eprintln!("[breach] couldn't write {path}: {e}");
        }
    }
    if out.is_new {
        notify(&out.incident);
    }
    Ok(out)
}

/// The panel's list, newest first, with the unread count.
pub fn list_json() -> serde_json::Value {
    let mut list = load();
    list.sort_by(|a, b| b.first_seen.cmp(&a.first_seen));
    let unread = list.iter().filter(|i| !i.seen).count();
    serde_json::json!({ "incidents": list, "unread": unread })
}

/// Marks one incident (or `all`) as seen.
pub async fn mark_seen(id: &str) -> Result<(), String> {
    let _one = ONE.lock().await;
    let mut list = load();
    let mut hit = false;
    for i in list.iter_mut().filter(|i| id == "all" || i.id == id) {
        i.seen = true;
        hit = true;
    }
    if !hit && id != "all" {
        return Err("no such incident".into());
    }
    save(&list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rep(h: &str, e: &str, o: &str, l: &str) -> Report {
        Report { headline: h.into(), entity: e.into(), outlet: o.into(), link: l.into(), ..Default::default() }
    }

    #[test]
    fn folds_accents() {
        assert_eq!(fold("Nestlé  confirms—breach!"), "nestle confirms breach");
    }

    #[test]
    fn same_entity_with_accent_merges() {
        let mut l = Vec::new();
        let a = merge(&mut l, rep("Nestlé hit by ransomware", "Nestlé", "BleepingComputer", "https://b.example/1"), 1000, "2026-12-10", "0907", "2026-W50").unwrap();
        assert!(a.is_new);
        let b = merge(&mut l, rep("Nestle confirms data breach after ransomware attack", "Nestle", "The Record", "https://r.example/2"), 5000, "2026-12-10", "1007", "2026-W50").unwrap();
        assert!(!b.is_new);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].sources.len(), 2);
    }

    #[test]
    fn entity_named_in_other_headline_merges() {
        let mut l = Vec::new();
        merge(&mut l, rep("Latitude.sh discloses breach", "Latitude.sh", "A", "https://a.example/1"), 0, "d", "t", "w");
        let b = merge(&mut l, rep("Hackers stole customer records from Latitude.sh", "", "B", "https://b.example/1"), 10, "d", "t", "w").unwrap();
        assert!(!b.is_new);
    }

    #[test]
    fn different_breaches_stay_apart_and_window_expires() {
        let mut l = Vec::new();
        merge(&mut l, rep("Acme hit by ransomware", "Acme", "A", "https://a.example/1"), 0, "d", "t", "w");
        assert!(merge(&mut l, rep("Globex data breach exposes patients", "Globex", "A", "https://a.example/2"), 10, "d", "t", "w").unwrap().is_new);
        assert!(merge(&mut l, rep("Acme hit again", "Acme", "B", "https://b.example/3"), MERGE_WINDOW_SECS + 100, "d", "t", "w").unwrap().is_new);
        assert_eq!(l.len(), 3);
    }

    #[test]
    fn duplicate_link_is_not_added_twice_and_bad_links_dropped() {
        let mut l = Vec::new();
        merge(&mut l, rep("Acme hit by ransomware", "Acme", "A", "javascript:alert(1)"), 0, "d", "t", "w");
        assert_eq!(l[0].sources[0].link, "");
        merge(&mut l, rep("Acme hit by ransomware", "Acme", "B", "https://b.example/1"), 1, "d", "t", "w");
        merge(&mut l, rep("Acme hit by ransomware", "Acme", "B", "https://b.example/1"), 2, "d", "t", "w");
        assert_eq!(l[0].sources.len(), 2);
    }

    #[test]
    fn empty_headline_is_refused() {
        assert!(merge(&mut Vec::new(), rep("  ", "", "", ""), 0, "d", "t", "w").is_none());
    }

    #[test]
    fn renders_week_note_with_h3_entries() {
        let mut l = Vec::new();
        merge(&mut l, rep("Acme [hit] by ransomware", "Acme", "BleepingComputer", "https://b.example/a b"), 0, "2026-12-10", "0907", "2026-W50");
        merge(&mut l, rep("Other week", "Zed", "A", "https://a.example"), 5, "2026-12-01", "0807", "2026-W49");
        let note = render_week("2026-W50", &l);
        assert!(note.starts_with("---\ntype: breach-log"));
        assert!(note.contains("## 2026-12-10"));
        assert!(note.contains("### 0907 — Acme (hit) by ransomware"));
        assert!(note.contains("[BleepingComputer: Acme (hit) by ransomware](https://b.example/a%20b)"));
        assert!(!note.contains("Other week"));
    }
}

// ---- HTTP routes (moved from server.rs; merged into the authenticated /api/v1 router) ----

use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{extract::State, Json, Router};

/// This feature's routes.
pub fn routes() -> Router<std::sync::Arc<crate::core::Core>> {
    Router::new().route("/api/v1/breaches", get(v1_breaches).post(v1_add_breach)).route("/api/v1/breaches/{id}/seen", post(v1_breach_seen))
}

/// `GET /api/v1/breaches` — Breach Watch incidents, newest first, with the unread count.
async fn v1_breaches() -> Json<serde_json::Value> {
    Json(list_json())
}

/// `POST /api/v1/breaches` — the n8n Breach Watch workflow reports one hit; Loki merges it into an incident, keeps the week's
/// vault log, and notifies only for a new incident (the tap opens `/breach/<id>`).
async fn v1_add_breach(State(core): State<std::sync::Arc<crate::core::Core>>, Json(r): Json<Report>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let o = record(&*core.obsidian, r).await.map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(serde_json::json!({ "id": o.incident.id, "new": o.is_new, "sources": o.incident.sources.len() })))
}

/// `POST /api/v1/breaches/{id}/seen` — marks one incident (or `all`) as seen.
async fn v1_breach_seen(axum::extract::Path(id): axum::extract::Path<String>) -> Result<StatusCode, (StatusCode, String)> {
    mark_seen(&id).await.map(|_| StatusCode::OK).map_err(|e| (StatusCode::NOT_FOUND, e))
}

