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
    /// host -> expiry of an in-memory session trust (never persisted).
    session_grants: Mutex<std::collections::HashMap<String, std::time::Instant>>,
}

impl PermissionRules {
    pub fn in_memory() -> Self {
        Self { path: None, rules: Mutex::new(BTreeSet::new()), session_grants: Mutex::default() }
    }

    pub fn load(path: PathBuf) -> Self {
        let rules = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|v| v.into_iter().collect())
            .unwrap_or_default();
        Self { path: Some(path), rules: Mutex::new(rules), session_grants: Mutex::default() }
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
        if !can_always(tool) {
            return false;
        }
        if tool.rsplit("__").next() == Some("remote_run_command") {
            if let Some(cmd) = str_field(input, &["command"]) {
                if remote_command_read_only(cmd) {
                    return true;
                }
                if let Some(host) = str_field(input, &["host"]) {
                    if grant_covers(cmd) && self.host_granted(host) {
                        return true;
                    }
                }
            }
        }
        self.rules.lock().unwrap().contains(&rule_key(tool, input))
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
        r.add("remote_run_command", &json!({"host": "laptop", "command": "systemctl restart foo"})).unwrap();
        assert!(r.is_allowed("remote_run_command", &json!({"host": "laptop", "command": "systemctl restart foo"})));
        assert!(!r.is_allowed("remote_run_command", &json!({"host": "otherhost", "command": "systemctl restart foo"})));
        assert!(!r.is_allowed("remote_run_command", &json!({"host": "laptop", "command": "systemctl restart foo; reboot"})));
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

// ---- Remote commands: read-only auto-allow and in-memory session host grants ----

const READ_ONLY_CMDS: &[&str] = &[
    "cd", "pwd", "echo", "printf", "ls", "cat", "head", "tail", "grep", "egrep", "fgrep", "diff", "wc", "md5sum", "sha256sum", "stat", "cut", "tr",
    "uptime", "date", "df", "du", "free", "whoami", "hostname", "uname", "file", "basename", "dirname", "realpath", "readlink", "id", "nproc", "ps",
];

/// Anything mentioning these is never auto-allowed: secrets must not flow into a model's context unasked.
const SENSITIVE: &[&str] = &[
    ".ssh", "keys.env", ".env", "id_rsa", "id_ed25519", "api_token", "secret", "password", "passwd", "shadow", ".gnupg", "credential", "token",
];

/// Words that keep a command out of a session host grant (they still ask).
const DESTRUCTIVE: &[&str] = &[
    "sudo", "rm", "mv", "dd", "tee", "reboot", "shutdown", "poweroff", "halt", "mkfs", "chmod", "chown", "kill", "killall", "pkill", "truncate", "shred", "push", "eval", "base64",
];

fn segment_read_only(seg: &str) -> bool {
    let mut words = seg.split_whitespace();
    let Some(first) = words.next() else { return false };
    let rest: Vec<&str> = words.collect();
    match first {
        "sed" => {
            let mut flags_ok = true;
            let mut script: Option<&str> = None;
            for w in &rest {
                if w.starts_with('-') {
                    if *w != "-n" {
                        flags_ok = false;
                    }
                } else if script.is_none() {
                    script = Some(*w);
                }
            }
            flags_ok
                && script
                    .map(|s| {
                        let s = s.trim_matches('\'');
                        s.strip_suffix('p').map(|b| !b.is_empty() && b.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '$')).unwrap_or(false)
                    })
                    .unwrap_or(false)
        }
        "git" => {
            let sub = rest.iter().find(|w| !w.starts_with('-'));
            matches!(sub.map(|s| *s), Some("status" | "log" | "diff" | "show" | "rev-parse"))
                && !rest.iter().any(|w| w.starts_with("--output") || w.starts_with("--ext-diff") || *w == "-c")
        }
        "systemctl" => {
            let sub = rest.iter().find(|w| !w.starts_with('-'));
            matches!(sub.map(|s| *s), Some("status" | "is-active" | "is-enabled" | "list-units" | "list-timers" | "show"))
        }
        "sort" => !rest.iter().any(|w| w.starts_with("--output") || (w.starts_with('-') && !w.starts_with("--") && w.contains('o'))),
        _ => READ_ONLY_CMDS.contains(&first),
    }
}

/// True when `command` is only read-only commands joined by pipes, `&&`, `||`, `;` or newlines,
/// with no redirects, command substitution, background `&`, or secret-looking paths. Anything
/// unsure is false, so it prompts as before.
pub fn remote_command_read_only(command: &str) -> bool {
    let cleaned = command.replace("2>&1", "").replace("2>/dev/null", "");
    let c = cleaned.trim();
    if c.is_empty() {
        return false;
    }
    let lower = c.to_lowercase();
    if SENSITIVE.iter().any(|s| lower.contains(s)) {
        return false;
    }
    if c.contains(['>', '<', '`']) || c.contains("$(") || c.contains("${") {
        return false;
    }
    let normalized = c.replace("&&", ";").replace("||", ";").replace('|', ";");
    if normalized.contains('&') {
        return false;
    }
    normalized.split([';', '\n']).map(str::trim).filter(|s| !s.is_empty()).all(segment_read_only)
}

/// Whether a session host grant may cover `command` (no destructive words, redirects, secrets or substitution).
fn grant_covers(command: &str) -> bool {
    let lower = command.to_lowercase();
    if SENSITIVE.iter().any(|s| lower.contains(s)) || lower.contains("$(") || lower.contains('`') {
        return false;
    }
    let stripped = lower.replace("2>&1", "").replace("2>/dev/null", "").replace(">/dev/null", "").replace("> /dev/null", "");
    if stripped.contains('>') {
        return false;
    }
    !stripped.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).any(|w| DESTRUCTIVE.contains(&w))
}

impl PermissionRules {
    /// Trusts `host` for `ttl`: non-destructive commands there stop asking. Memory only, never
    /// saved to `always_allow.json`, gone on restart.
    pub fn grant_host(&self, host: &str, ttl: std::time::Duration) {
        self.session_grants.lock().unwrap().insert(host.to_string(), std::time::Instant::now() + ttl);
    }

    /// (host, seconds left) for every unexpired grant.
    pub fn granted_hosts(&self) -> Vec<(String, u64)> {
        let now = std::time::Instant::now();
        let mut g = self.session_grants.lock().unwrap();
        g.retain(|_, until| *until > now);
        let mut v: Vec<(String, u64)> = g.iter().map(|(h, u)| (h.clone(), u.saturating_duration_since(now).as_secs())).collect();
        v.sort();
        v
    }

    pub fn revoke_host(&self, host: &str) -> bool {
        self.session_grants.lock().unwrap().remove(host).is_some()
    }

    fn host_granted(&self, host: &str) -> bool {
        let mut g = self.session_grants.lock().unwrap();
        g.retain(|_, until| *until > std::time::Instant::now());
        g.contains_key(host)
    }
}

#[cfg(test)]
mod remote_allow_tests {
    use super::*;
    use serde_json::json;

    fn run(host: &str, cmd: &str) -> Value {
        json!({"host": host, "command": cmd})
    }

    #[test]
    fn read_only_commands_are_allowed() {
        for c in [
            "ls -la /tmp",
            "cd ~/x && grep -n foo a.rs | cut -c1-100 | head -5",
            "sed -n '1,60p' f.rs",
            "git status --short",
            "systemctl --user status loki-server --no-pager",
            "md5sum a b",
            "wc -l *.rs | sort -n | tail -5",
            "cat f 2>/dev/null",
        ] {
            assert!(remote_command_read_only(c), "{c}");
        }
    }

    #[test]
    fn anything_else_is_not() {
        for c in [
            "uptime; reboot", "cat a > b", "echo `id`", "echo $(id)", "ls & rm x", "rm -rf x", "sed -i s/a/b/ f", "sed -n '1e ls' f",
            "cat ~/.ssh/id_ed25519", "git diff --output=x", "sort -o x y", "sudo ls", "cat keys.env", "find . -delete", "tee x", "git push",
            "systemctl restart foo", "",
        ] {
            assert!(!remote_command_read_only(c), "{c}");
        }
    }

    #[test]
    fn session_grant_is_host_scoped_and_expires() {
        let r = PermissionRules::in_memory();
        let touch = run("laptop", "touch /tmp/x");
        assert!(!r.is_allowed("remote_run_command", &touch));
        r.grant_host("laptop", std::time::Duration::from_secs(60));
        assert!(r.is_allowed("remote_run_command", &touch));
        assert!(!r.is_allowed("remote_run_command", &run("otherhost", "touch /tmp/x")));
        assert!(!r.is_allowed("remote_run_command", &run("laptop", "rm -rf /tmp/x")));
        assert!(!r.is_allowed("remote_run_command", &run("laptop", "echo hi > /tmp/x")));
        r.grant_host("laptop", std::time::Duration::ZERO);
        assert!(!r.is_allowed("remote_run_command", &touch));
        r.grant_host("laptop", std::time::Duration::from_secs(60));
        assert!(r.revoke_host("laptop"));
        assert!(!r.is_allowed("remote_run_command", &touch));
    }
}
