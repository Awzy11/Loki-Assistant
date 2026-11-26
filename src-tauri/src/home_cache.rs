//! The home screen's data takes seconds to gather (many notes, other machines, MCP calls), so it is served from a saved copy.
//!
//! A copy newer than `FRESH` is returned as is. An older one is still returned at once, marked `refreshing`, while a new one is
//! gathered in the background. The caller waits only when there is no usable copy: first start, a new day, a copy older than
//! `MAX_STALE`, or after Loki itself changed the vault (so a ticked task never comes back unticked). The copy is held in memory only.

use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const FRESH: Duration = Duration::from_secs(45);
pub const MAX_STALE: Duration = Duration::from_secs(15 * 60);
/// How often the copy is regathered with nobody asking.
pub const WARM_EVERY: Duration = Duration::from_secs(4 * 60);

static CHANGES: AtomicU64 = AtomicU64::new(0);

/// Called after Loki changes something the home screen shows (a vault note, a decision).
pub fn changed() {
    CHANGES.fetch_add(1, Ordering::SeqCst);
}

struct Entry {
    value: Value,
    built: Instant,
    date: String,
    changes: u64,
}

#[derive(Default)]
pub struct HomeCache {
    entry: Mutex<Option<Entry>>,
    /// Held while gathering, so one gathering runs at a time.
    pub building: tokio::sync::Mutex<()>,
}

pub enum Cached {
    Fresh(Value),
    /// Usable now, but worth regathering.
    Stale(Value),
    Missing,
}

impl HomeCache {
    pub fn get(&self, today: &str) -> Cached {
        self.get_at(today, Instant::now(), CHANGES.load(Ordering::SeqCst))
    }

    fn get_at(&self, today: &str, now: Instant, changes: u64) -> Cached {
        match self.entry.lock().unwrap().as_ref() {
            Some(e) if e.date == today && e.changes == changes && now.duration_since(e.built) < MAX_STALE => {
                if now.duration_since(e.built) < FRESH {
                    Cached::Fresh(e.value.clone())
                } else {
                    Cached::Stale(e.value.clone())
                }
            }
            _ => Cached::Missing,
        }
    }

    /// The change count to note before gathering: a change made meanwhile makes the result out of date.
    pub fn mark() -> u64 {
        CHANGES.load(Ordering::SeqCst)
    }

    pub fn store(&self, value: Value, mark: u64) {
        let date = value["date"].as_str().unwrap_or("").to_string();
        *self.entry.lock().unwrap() = Some(Entry { value, built: Instant::now(), date, changes: mark });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fresh_then_stale_then_gone() {
        let c = HomeCache::default();
        assert!(matches!(c.get_at("2026-01-01", Instant::now(), 0), Cached::Missing));
        c.store(json!({"date":"2026-01-01"}), 0);
        let now = Instant::now();
        assert!(matches!(c.get_at("2026-01-01", now, 0), Cached::Fresh(_)));
        assert!(matches!(c.get_at("2026-01-01", now + FRESH + Duration::from_secs(1), 0), Cached::Stale(_)));
        assert!(matches!(c.get_at("2026-01-01", now + MAX_STALE + Duration::from_secs(1), 0), Cached::Missing));
        assert!(matches!(c.get_at("2026-01-02", now, 0), Cached::Missing), "a new day");
        assert!(matches!(c.get_at("2026-01-01", now, 1), Cached::Missing), "after a change");
    }
}
