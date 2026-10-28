//! Keeps Loki's copy of the Ledger (finance.home) fresh. The Ledger already syncs itself (Firefly every 10 minutes, bank
//! data through SimpleFIN about daily); this module reads it from homeserver's loopback every 10 minutes, keeps the last
//! good copy if homeserver can't be reached, and remembers when each side last worked so the Finance tab can say how
//! fresh the numbers are. Tier 3: the values are parsed here and shown only to the signed-in user; nothing is logged
//! and no model ever sees them.

use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

/// Read-only: the overview, spending by category, and just the status fields of the SimpleFIN link (its account
/// list is never pulled across).
const READ_SCRIPT: &str = r#"curl -s -m 8 http://127.0.0.1:8097/api/overview; echo
echo '---SPENDING---'
curl -s -m 8 http://127.0.0.1:8097/api/spending; echo
echo '---SIMPLEFIN---'
curl -s -m 8 http://127.0.0.1:8097/api/simplefin | python3 -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps({"connected": d.get("connected"), "last_ok": d.get("last_ok"), "state": d.get("state")}))'
"#;

/// Asks the Ledger to sync now (Firefly mirror and, if linked, the banks). Same calls its own Sync button makes.
const SYNC_SCRIPT: &str = r#"curl -s -m 6 -X POST -H 'X-Requested-With: ledger' http://127.0.0.1:8097/api/sync; echo
curl -s -m 6 -X POST -H 'X-Requested-With: ledger' http://127.0.0.1:8097/api/simplefin/sync; echo
"#;

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub fetched_at: i64,
    pub overview: Value,
    pub spending: Value,
    pub simplefin: Value,
}

#[derive(Default)]
struct State {
    good: Option<Snapshot>,
    last_try: i64,
    error: String,
}

static STATE: Mutex<State> = Mutex::new(State { good: None, last_try: 0, error: String::new() });

/// Splits the script's output at its markers and checks the overview looks like the Ledger's.
pub fn parse(out: &str, now: i64) -> Result<Snapshot, String> {
    let (a, rest) = out.split_once("---SPENDING---").ok_or("unexpected answer from the Ledger")?;
    let (b, c) = rest.split_once("---SIMPLEFIN---").ok_or("unexpected answer from the Ledger")?;
    let overview: Value = serde_json::from_str(a.trim()).map_err(|_| "the Ledger didn't return an overview (is it up?)".to_string())?;
    if overview["month"].is_null() && overview["networth"].is_null() {
        return Err("the Ledger's overview had no month or net worth".into());
    }
    Ok(Snapshot { fetched_at: now, overview, spending: serde_json::from_str(b.trim()).unwrap_or(Value::Null), simplefin: serde_json::from_str(c.trim()).unwrap_or(Value::Null) })
}

/// One refresh: keeps the new copy on success, the previous good one (with the error noted) on failure.
pub async fn refresh() -> Result<(), String> {
    let now = crate::needs_you::now_unix();
    let result = match crate::needs_you::remote_script("finance-sync", "homeserver", READ_SCRIPT, Duration::ZERO).await {
        Some(out) => parse(&out, now),
        None => Err("couldn't reach homeserver".into()),
    };
    let mut st = STATE.lock().unwrap();
    st.last_try = now;
    match result {
        Ok(snap) => {
            st.good = Some(snap);
            st.error.clear();
            Ok(())
        }
        Err(e) => {
            st.error = e.clone();
            Err(e)
        }
    }
}

/// The last good copy, when Loki last tried, and the last error ("" when the last try worked). If nothing has been
/// fetched yet (just started), tries once first.
pub async fn current() -> Option<(Snapshot, i64, String)> {
    let empty = STATE.lock().unwrap().good.is_none();
    if empty {
        let _ = refresh().await;
    }
    let st = STATE.lock().unwrap();
    st.good.clone().map(|g| (g, st.last_try, st.error.clone()))
}

/// Refreshes in the background every 10 minutes, starting now.
pub fn spawn_loop() {
    tokio::spawn(async {
        loop {
            if let Err(e) = refresh().await {
                eprintln!("[loki-debug] finance refresh failed: {e}");
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
}

/// Triggers the Ledger's own sync, gives it a few seconds, then re-reads it.
pub async fn sync_now() -> Result<String, String> {
    crate::needs_you::remote_script("finance-sync-now", "homeserver", SYNC_SCRIPT, Duration::ZERO).await.ok_or("couldn't reach the Ledger on homeserver")?;
    tokio::time::sleep(Duration::from_secs(10)).await;
    refresh().await?;
    Ok("The Ledger was asked to sync. Loki re-read it just now; bank data can take a minute or two longer to land.".into())
}

/// Extra fields for the Finance tab beyond the card's own: accounts, history, payday, spending, and how fresh it all is.
pub fn extras(snap: &Snapshot, last_try: i64, error: &str, now: i64) -> Value {
    let o = &snap.overview;
    let accounts: Vec<Value> = o["accounts"].as_array().into_iter().flatten().filter(|a| a["hidden"] != true).map(|a| json!({ "label": a["label"], "kind": a["kind"], "balance": a["balance"], "last_tx": a["last_tx"] })).collect();
    let manual: Vec<Value> = o["manual"].as_array().into_iter().flatten().map(|m| json!({ "name": m["name"], "kind": m["kind"], "sub": m["sub"], "balance": m["balance"], "change30": m["change30"], "as_of": m["as_of"] })).collect();
    let rows: Vec<Value> = snap.spending["rows"].as_array().into_iter().flatten().take(14).cloned().collect();
    json!({
        "accounts": accounts, "manual": manual, "history": o["history"], "payday": o["payday"],
        "spending": { "rows": rows, "series": snap.spending["series"] },
        "sync": { "ledger": o["sync"], "simplefin": snap.simplefin, "loki": { "fetched_at": snap.fetched_at, "last_try": last_try, "error": error, "now": now } },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_three_parts_and_rejects_junk() {
        let ok = "{\"month\":{\"spent\":1},\"sync\":{\"ts\":1.0}}\n---SPENDING---\n{\"rows\":[]}\n---SIMPLEFIN---\n{\"connected\":true,\"last_ok\":5}\n";
        let s = parse(ok, 100).unwrap();
        assert_eq!((s.fetched_at, s.overview["month"]["spent"].as_i64(), s.simplefin["last_ok"].as_i64()), (100, Some(1), Some(5)));
        assert!(parse("<html>502</html>", 1).is_err());
        assert!(parse("{\"x\":1}\n---SPENDING---\n{}\n---SIMPLEFIN---\n{}\n", 1).is_err(), "not the Ledger's overview");
        assert!(parse("curl: (7) Failed to connect\n---SPENDING---\n\n---SIMPLEFIN---\n\n", 1).is_err());
    }

    #[test]
    fn extras_leave_out_hidden_accounts_and_report_freshness() {
        let snap = Snapshot { fetched_at: 90, overview: json!({ "accounts": [{ "label": "A", "kind": "cash", "balance": 1.0, "hidden": false }, { "label": "B", "hidden": true }], "sync": { "ok": true }, "history": [] }), spending: json!({ "rows": [{ "category": "Food" }], "series": [] }), simplefin: json!({ "last_ok": 3 }) };
        let e = extras(&snap, 95, "", 100);
        assert_eq!(e["accounts"].as_array().unwrap().len(), 1);
        assert_eq!((e["sync"]["loki"]["fetched_at"].as_i64(), e["sync"]["loki"]["now"].as_i64()), (Some(90), Some(100)));
        assert_eq!(e["spending"]["rows"][0]["category"], "Food");
    }
}
