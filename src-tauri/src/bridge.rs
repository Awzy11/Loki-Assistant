//! Request/response bridge between a running turn and the person at the client.
//!
//! A turn that needs a human decision (approve a Tier-2 action) or something only the client
//! can do (read a file on the desktop the app runs on) emits a request event on the session's
//! live SSE stream and waits here for the client's answer, posted back to
//! `/api/v1/bridge/respond`. Both the local-model path (`agent::run_turn`) and the Claude path
//! (via the `loki-bridge-mcp` helper Claude is spawned with) go through this one broker, so
//! the gate is enforced once, on the server, not in UI code.
//!
//! Fail-closed: no connected client, a timeout, or a dropped turn all mean "denied"/"error",
//! never "allowed".

use crate::events::{ChatEvent, EventSink};
use crate::permission_rules::PermissionRules;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

/// Names of the tools that act on the device running the client. Shared by the local tool
/// registry, the HTTP bridge endpoint, and `loki-bridge-mcp`.
pub const DEVICE_TOOLS: &[&str] = &[
    "device_read_file",
    "device_list_dir",
    "device_write_file",
    "device_edit_file",
    "device_run_command",
];

/// Device tools that change state and therefore need the user's approval each time (the
/// client may auto-answer from "always allow" rules). Reads are allowed without a prompt.
pub fn device_tool_needs_confirmation(name: &str) -> bool {
    matches!(name, "device_write_file" | "device_edit_file" | "device_run_command")
}

const PERMISSION_TIMEOUT: Duration = Duration::from_secs(300);
const DEVICE_TIMEOUT: Duration = Duration::from_secs(150);

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum BridgeError {
    #[error("no client is connected to this turn (it is not interactive)")]
    NoClient,
    #[error("timed out waiting for the client")]
    Timeout,
    #[error("the turn was cancelled")]
    Cancelled,
}

pub struct Bridge {
    rules: Arc<PermissionRules>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    sinks: Mutex<HashMap<String, EventSink>>,
}

impl Default for Bridge {
    fn default() -> Self {
        Self::new(Arc::new(PermissionRules::in_memory()))
    }
}

/// Unregisters a session's sink when the streaming turn ends (or is cancelled).
pub struct SinkGuard {
    bridge: Arc<Bridge>,
    session_id: String,
}

impl Drop for SinkGuard {
    fn drop(&mut self) {
        self.bridge.sinks.lock().unwrap().remove(&self.session_id);
    }
}

/// Removes a pending request if the waiting future is dropped before an answer arrives.
struct PendingGuard<'a> {
    bridge: &'a Bridge,
    id: String,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.bridge.pending.lock().unwrap().remove(&self.id);
    }
}

impl Bridge {
    pub fn new(rules: Arc<PermissionRules>) -> Self {
        Self { rules, next_id: AtomicU64::new(0), pending: Mutex::new(HashMap::new()), sinks: Mutex::new(HashMap::new()) }
    }

    pub fn rules(&self) -> &Arc<PermissionRules> {
        &self.rules
    }

    pub fn register_sink(self: &Arc<Self>, session_id: &str, sink: EventSink) -> SinkGuard {
        self.sinks.lock().unwrap().insert(session_id.to_string(), sink);
        SinkGuard { bridge: self.clone(), session_id: session_id.to_string() }
    }

    /// Emits the event built by `make_event` (given a fresh request id) on `session_id`'s
    /// stream and waits for the client's answer.
    pub async fn ask(
        &self,
        session_id: &str,
        make_event: impl FnOnce(String) -> ChatEvent,
        timeout: Duration,
    ) -> Result<Value, BridgeError> {
        let sink = self.sinks.lock().unwrap().get(session_id).cloned().ok_or(BridgeError::NoClient)?;
        let id = format!("req-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), tx);
        let _guard = PendingGuard { bridge: self, id: id.clone() };
        sink.send(make_event(id)).map_err(|_| BridgeError::NoClient)?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(_)) => Err(BridgeError::Cancelled),
            Err(_) => Err(BridgeError::Timeout),
        }
    }

    /// Delivers the client's answer. `false` if the request is unknown (already answered,
    /// timed out, or the turn is gone).
    pub fn respond(&self, id: &str, value: Value) -> bool {
        match self.pending.lock().unwrap().remove(id) {
            Some(tx) => tx.send(value).is_ok(),
            None => false,
        }
    }

    /// Asks the user to approve `tool` with `input`. Any failure is a denial.
    pub async fn request_permission(&self, session_id: &str, tool: &str, input: &Value) -> bool {
        if self.rules.is_allowed(tool, input) {
            // Saved "always allow" rule: no prompt, but show the user it happened.
            if let Some(sink) = self.sinks.lock().unwrap().get(session_id) {
                let _ = sink.send(ChatEvent::PermissionAuto { tool: tool.to_string(), input: input.clone() });
            }
            return true;
        }
        let tool_owned = tool.to_string();
        let input_owned = input.clone();
        let answer = self
            .ask(
                session_id,
                move |id| ChatEvent::PermissionRequest { id, tool: tool_owned, input: input_owned },
                PERMISSION_TIMEOUT,
            )
            .await;
        match answer {
            Ok(v) => v["allow"].as_bool().unwrap_or(false),
            Err(e) => {
                eprintln!("[loki-debug] permission request for '{tool}' denied: {e}");
                false
            }
        }
    }

    /// Runs a `device_*` tool on the client's machine. `confirm`: ask the user first (the
    /// Claude path, where nothing else gates it; the local path gates in `agent::run_turn`).
    /// Returns the tool's text output, or an error string suitable for handing to a model.
    pub async fn device_call(&self, session_id: &str, name: &str, input: &Value, confirm: bool) -> Result<String, String> {
        if !DEVICE_TOOLS.contains(&name) {
            return Err(format!("unknown device tool '{name}'"));
        }
        if confirm && device_tool_needs_confirmation(name) && !self.request_permission(session_id, name, input).await {
            return Err("the user denied this action".to_string());
        }
        let name_owned = name.to_string();
        let input_owned = input.clone();
        let answer = self
            .ask(session_id, move |id| ChatEvent::DeviceRequest { id, name: name_owned, input: input_owned }, DEVICE_TIMEOUT)
            .await
            .map_err(|e| match e {
                BridgeError::NoClient => {
                    "no device is connected — device tools only work from the Loki desktop app".to_string()
                }
                other => other.to_string(),
            })?;
        let content = answer["content"].as_str().unwrap_or_default().to_string();
        if answer["is_error"].as_bool().unwrap_or(false) {
            Err(content)
        } else {
            Ok(content)
        }
    }
}

/// JSON a Claude Code `--permission-prompt-tool` must return.
pub fn permission_decision(allow: bool, input: &Value) -> Value {
    if allow {
        json!({ "behavior": "allow", "updatedInput": input })
    } else {
        json!({ "behavior": "deny", "message": "The user declined this action in Loki." })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Arc<Bridge>, SinkGuard, tokio::sync::mpsc::UnboundedReceiver<ChatEvent>) {
        let bridge = Arc::new(Bridge::default());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let guard = bridge.register_sink("s", tx);
        (bridge, guard, rx)
    }

    #[tokio::test]
    async fn permission_allow_and_deny() {
        let (bridge, _g, mut rx) = setup();
        let b = bridge.clone();
        let t = tokio::spawn(async move { b.request_permission("s", "obsidian_delete_file", &json!({"path":"a.md"})).await });
        let ChatEvent::PermissionRequest { id, tool, .. } = rx.recv().await.unwrap() else { panic!("wrong event") };
        assert_eq!(tool, "obsidian_delete_file");
        assert!(bridge.respond(&id, json!({"allow": true})));
        assert!(t.await.unwrap());

        let b = bridge.clone();
        let t = tokio::spawn(async move { b.request_permission("s", "x", &json!({})).await });
        let ChatEvent::PermissionRequest { id, .. } = rx.recv().await.unwrap() else { panic!() };
        bridge.respond(&id, json!({"allow": false}));
        assert!(!t.await.unwrap());
    }

    #[tokio::test]
    async fn saved_rule_auto_allows_without_prompting() {
        let (bridge, _g, mut rx) = setup();
        bridge.rules().add("Bash", &json!({"command": "ls"})).unwrap();
        assert!(bridge.request_permission("s", "Bash", &json!({"command": "ls"})).await);
        assert!(matches!(rx.recv().await.unwrap(), ChatEvent::PermissionAuto { .. }));
        // A different command still prompts (and with no one answering, times out denied only
        // after the long timeout — so just assert a request event is emitted).
        let b = bridge.clone();
        let t = tokio::spawn(async move { b.request_permission("s", "Bash", &json!({"command": "rm -rf /"})).await });
        assert!(matches!(rx.recv().await.unwrap(), ChatEvent::PermissionRequest { .. }));
        t.abort();
    }

    #[tokio::test]
    async fn no_client_is_denied() {
        let bridge = Bridge::default();
        assert!(!bridge.request_permission("nobody", "x", &json!({})).await);
        assert!(bridge.device_call("nobody", "device_read_file", &json!({}), false).await.unwrap_err().contains("no device"));
    }

    #[tokio::test]
    async fn device_call_round_trip_and_error() {
        let (bridge, _g, mut rx) = setup();
        let b = bridge.clone();
        let t = tokio::spawn(async move { b.device_call("s", "device_read_file", &json!({"path":"/a"}), true).await });
        let ChatEvent::DeviceRequest { id, name, .. } = rx.recv().await.unwrap() else { panic!() };
        assert_eq!(name, "device_read_file"); // reads never prompt, even with confirm=true
        bridge.respond(&id, json!({"content":"hello","is_error":false}));
        assert_eq!(t.await.unwrap().unwrap(), "hello");

        let b = bridge.clone();
        let t = tokio::spawn(async move { b.device_call("s", "device_write_file", &json!({}), true).await });
        let ChatEvent::PermissionRequest { id, .. } = rx.recv().await.unwrap() else { panic!("write must prompt first") };
        bridge.respond(&id, json!({"allow": false}));
        assert!(t.await.unwrap().unwrap_err().contains("denied"));
    }

    #[tokio::test]
    async fn dropped_waiter_cleans_up_and_late_answer_is_rejected() {
        let (bridge, _g, mut rx) = setup();
        let b = bridge.clone();
        let t = tokio::spawn(async move { b.request_permission("s", "x", &json!({})).await });
        let ChatEvent::PermissionRequest { id, .. } = rx.recv().await.unwrap() else { panic!() };
        t.abort();
        let _ = t.await;
        assert!(!bridge.respond(&id, json!({"allow": true})));
    }

    #[tokio::test]
    async fn sink_guard_unregisters() {
        let (bridge, guard, _rx) = setup();
        drop(guard);
        assert_eq!(bridge.ask("s", |id| ChatEvent::Status { message: id }, Duration::from_millis(10)).await.unwrap_err(), BridgeError::NoClient);
    }

    #[test]
    fn unknown_device_tool_rejected() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let bridge = Bridge::default();
        assert!(rt.block_on(bridge.device_call("s", "rm_rf", &json!({}), false)).is_err());
    }
}
