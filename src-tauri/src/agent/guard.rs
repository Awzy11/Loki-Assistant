//! Code checks that stop wrong actions before they run: a tool name that doesn't exist, a call missing required arguments, the same
//! failing call made again, and a note rewrite that would drop most of the note.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// After this many failures of one tool in a turn, the error also tells the model to change approach.
const WARN_AFTER: usize = 3;
/// After this many, the tool is not run again in this turn.
const STOP_AFTER: usize = 5;

#[derive(Default)]
pub struct RepeatGuard {
    failed_calls: HashSet<String>,
    failures: HashMap<String, usize>,
}

impl RepeatGuard {
    fn key(name: &str, args: &Value) -> String {
        format!("{name} {args}")
    }

    /// Why this call must not run, if it must not.
    pub fn blocked(&self, name: &str, args: &Value) -> Option<String> {
        if self.failures.get(name).copied().unwrap_or(0) >= STOP_AFTER {
            return Some(format!("error: '{name}' has failed {STOP_AFTER} times in this turn, so it was not run. Do not call it again; use another way or tell the user what failed."));
        }
        self.failed_calls.contains(&Self::key(name, args)).then(|| {
            format!("error: this exact '{name}' call already failed in this turn, so it was not run again. Change the arguments, use another tool, or tell the user what failed.")
        })
    }

    /// Records a result. A success clears the memory of failed calls, since what failed before may work now. Returns advice to add.
    pub fn record(&mut self, name: &str, args: &Value, failed: bool) -> Option<&'static str> {
        if !failed {
            self.failed_calls.clear();
            self.failures.remove(name);
            return None;
        }
        self.failed_calls.insert(Self::key(name, args));
        let n = self.failures.entry(name.to_string()).or_insert(0);
        *n += 1;
        (*n >= WARN_AFTER).then_some("\nThis tool keeps failing. Stop retrying it: use another way, or tell the user what failed.")
    }
}

/// Required arguments named by `schema` that `args` doesn't supply.
pub fn missing_args(schema: &Value, args: &Value) -> Vec<String> {
    let Some(required) = schema["required"].as_array() else { return Vec::new() };
    required.iter().filter_map(Value::as_str).filter(|k| args.get(*k).is_none_or(Value::is_null)).map(String::from).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (diagonal + usize::from(ca != *cb)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Up to three known names that look like a mistyped one.
pub fn closest(name: &str, known: &[String]) -> Vec<String> {
    let limit = (name.len() / 5).clamp(2, 6);
    let mut near: Vec<(usize, &String)> = known.iter().map(|k| (distance(name, k), k)).filter(|(d, _)| *d <= limit).collect();
    near.sort();
    near.into_iter().take(3).map(|(_, k)| k.clone()).collect()
}

/// Whether replacing `old` with `new` throws away most of a note of real size (fewer than 60% of its lines survive).
pub fn drops_most(old: &str, new: &str) -> bool {
    let kept: HashSet<&str> = new.lines().map(str::trim).collect();
    let lines: Vec<&str> = old.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.len() >= 15 && lines.iter().filter(|l| kept.contains(**l)).count() * 5 < lines.len() * 3
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_same_failed_call_is_not_run_twice_until_something_succeeds() {
        let mut g = RepeatGuard::default();
        let args = json!({"path":"a.md"});
        assert!(g.blocked("read_file", &args).is_none());
        g.record("read_file", &args, true);
        assert!(g.blocked("read_file", &args).is_some());
        assert!(g.blocked("read_file", &json!({"path":"b.md"})).is_none());
        g.record("list_files_in_dir", &json!({}), false);
        assert!(g.blocked("read_file", &args).is_none());
    }

    #[test]
    fn a_tool_that_keeps_failing_is_warned_then_stopped() {
        let mut g = RepeatGuard::default();
        let advice: Vec<bool> = (0..STOP_AFTER).map(|i| g.record("t", &json!({"i": i}), true).is_some()).collect();
        assert_eq!(advice, [false, false, true, true, true]);
        assert!(g.blocked("t", &json!({"i": 99})).unwrap().contains("not run"));
    }

    #[test]
    fn finds_missing_arguments() {
        let s = json!({"required":["filepath","target"]});
        assert_eq!(missing_args(&s, &json!({"filepath":"a","target":null})), ["target"]);
        assert!(missing_args(&s, &json!({"filepath":"a","target":""})).is_empty());
        assert!(missing_args(&json!({}), &json!({})).is_empty());
    }

    #[test]
    fn suggests_the_name_that_was_mistyped() {
        let known: Vec<String> = ["mcp__osint__ucdp_events", "mcp__osint__earthquakes", "read_file"].map(String::from).to_vec();
        assert_eq!(closest("mcp__osint__udlp_events", &known), ["mcp__osint__ucdp_events"]);
        assert!(closest("send_a_rocket", &known).is_empty());
    }

    #[test]
    fn notices_a_rewrite_that_drops_most_of_a_note() {
        let old: String = (0..20).map(|i| format!("line {i}\n")).collect();
        assert!(drops_most(&old, "line 1\n"));
        assert!(!drops_most(&old, &format!("{old}more\n")));
        assert!(!drops_most("short\nnote\n", "x"));
    }
}
