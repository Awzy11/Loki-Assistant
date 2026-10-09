//! Server-side "always allow" rules for approval prompts. They live on the `loki-server` host
//! (`~/.local/share/loki/always_allow.json`), so one "Yes, always" applies to every client and
//! device instead of being re-granted per browser.
//!
//! A rule is deliberately narrower than "this tool": shell commands match the **exact**
//! command, file writes/edits match the **path**, `WebFetch` matches the **host**. Actions that
//! are destructive or outward-facing (delete, merge, push, publish, send…) can never be made
//! "always" — they ask every time.

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

/// Tool names whose approval can never be made permanent.
pub fn can_always(tool: &str) -> bool {
    let t = tool.to_lowercase();
    !["delete", "merge", "push", "publish", "send", "trash", "spam", "remove", "drop"].iter().any(|w| t.contains(w))
}

fn str_field<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| input[*k].as_str())
}

/// `tool` plus whatever makes the rule specific. Shared by matching and creating rules.
pub fn rule_key(tool: &str, input: &Value) -> String {
    let short = tool.rsplit("__").next().unwrap_or(tool);
    let detail = match short {
        "Bash" | "device_run_command" => str_field(input, &["command"]).map(|c| c.trim().to_string()),
        // A rule covers one exact command on one host, never "anything on that machine".
        "remote_run_command" => match (str_field(input, &["host"]), str_field(input, &["command"])) {
            (Some(h), Some(c)) => Some(format!("{h}: {}", c.trim())),
            _ => None,
        },
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "device_write_file" | "device_edit_file" => {
            str_field(input, &["file_path", "notebook_path", "path"]).map(str::to_string)
        }
        "Glob" | "Grep" => Some(str_field(input, &["path"]).unwrap_or("").to_string()),
        "WebFetch" => str_field(input, &["url"]).and_then(|u| {
            u.split("://").nth(1).and_then(|rest| rest.split(['/', '?', '#']).next()).map(str::to_string)
        }),
        _ => None,
    };
    match detail {
        Some(d) => format!("{tool}:{d}"),
        None => tool.to_string(),
    }
}

pub struct PermissionRules {
    path: Option<PathBuf>,
    rules: Mutex<BTreeSet<String>>,
}

impl PermissionRules {
    pub fn in_memory() -> Self {
        Self { path: None, rules: Mutex::new(BTreeSet::new()) }
    }

    pub fn load(path: PathBuf) -> Self {
        let rules = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|v| v.into_iter().collect())
            .unwrap_or_default();
        Self { path: Some(path), rules: Mutex::new(rules) }
    }

    fn save(&self, rules: &BTreeSet<String>) {
        let Some(path) = &self.path else { return };
        let result = (|| -> anyhow::Result<()> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&rules.iter().collect::<Vec<_>>())?)?;
            std::fs::rename(tmp, path)?;
            Ok(())
        })();
        if let Err(e) = result {
            eprintln!("[loki-debug] couldn't save always-allow rules (non-fatal): {e}");
        }
    }

    pub fn is_allowed(&self, tool: &str, input: &Value) -> bool {
        can_always(tool) && self.rules.lock().unwrap().contains(&rule_key(tool, input))
    }

    /// Adds a rule for exactly this call. Errors (with a reason) for never-always tools.
    pub fn add(&self, tool: &str, input: &Value) -> Result<String, String> {
        if !can_always(tool) {
            return Err(format!("'{tool}' can't be made always-allowed; it asks every time"));
        }
        let key = rule_key(tool, input);
        let mut rules = self.rules.lock().unwrap();
        rules.insert(key.clone());
        self.save(&rules);
        Ok(key)
    }

    pub fn remove(&self, key: &str) -> bool {
        let mut rules = self.rules.lock().unwrap();
        let removed = rules.remove(key);
        if removed {
            self.save(&rules);
        }
        removed
    }

    pub fn list(&self) -> Vec<String> {
        self.rules.lock().unwrap().iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_are_specific() {
        assert_eq!(rule_key("Bash", &json!({"command": " git status "})), "Bash:git status");
        assert_eq!(rule_key("device_run_command", &json!({"command": "ls"})), "device_run_command:ls");
        assert_eq!(rule_key("device_write_file", &json!({"path": "/a/b.txt", "content": "x"})), "device_write_file:/a/b.txt");
        assert_eq!(rule_key("WebFetch", &json!({"url": "https://example.com/a?b=1"})), "WebFetch:example.com");
        assert_eq!(rule_key("mcp__mealie__create_mealplan", &json!({"x": 1})), "mcp__mealie__create_mealplan");
    }

    #[test]
    fn remote_rules_are_per_host_and_exact_command() {
        let r = PermissionRules::in_memory();
        r.add("remote_run_command", &json!({"host": "laptop", "command": "uptime"})).unwrap();
        assert!(r.is_allowed("remote_run_command", &json!({"host": "laptop", "command": "uptime"})));
        assert!(!r.is_allowed("remote_run_command", &json!({"host": "otherhost", "command": "uptime"})));
        assert!(!r.is_allowed("remote_run_command", &json!({"host": "laptop", "command": "uptime; reboot"})));
    }

    #[test]
    fn shell_rules_match_only_the_exact_command() {
        let r = PermissionRules::in_memory();
        r.add("Bash", &json!({"command": "git status"})).unwrap();
        assert!(r.is_allowed("Bash", &json!({"command": "git status"})));
        assert!(!r.is_allowed("Bash", &json!({"command": "git push --force"})));
        assert!(!r.is_allowed("Bash", &json!({"command": "git status; rm -rf ~"})));
    }

    #[test]
    fn destructive_tools_can_never_be_always() {
        let r = PermissionRules::in_memory();
        for t in ["delete_file", "mcp__obsidian__obsidian_delete_file", "mcp__github__merge_pull_request", "mcp__claude_ai_Gmail__send_message"] {
            assert!(r.add(t, &json!({})).is_err(), "{t}");
            assert!(!r.is_allowed(t, &json!({})));
        }
    }

    #[test]
    fn persists_and_removes() {
        let path = std::env::temp_dir().join(format!("loki-rules-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let r = PermissionRules::load(path.clone());
        let key = r.add("WebFetch", &json!({"url": "https://example.com/x"})).unwrap();
        let again = PermissionRules::load(path.clone());
        assert_eq!(again.list(), vec![key.clone()]);
        assert!(again.remove(&key));
        assert!(PermissionRules::load(path).list().is_empty());
    }
}
