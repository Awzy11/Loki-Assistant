//! Slash commands (`/bod`, `/eod`, `/news`, …): the markdown files in `~/.claude/commands`.
//! Loki expands them itself, so they work on any engine — Claude, Gemini, or a local model —
//! instead of only inside Claude Code's own CLI. The model sees the full instructions; the UI
//! and the vault log keep showing what the owner typed (`/bod`).
//!
//! Format (same as Claude Code): plain markdown; `$ARGUMENTS` is replaced by whatever followed
//! the command name, and if the file has no placeholder the arguments are appended.

use std::path::PathBuf;

pub struct Expanded {
    pub name: String,
    pub text: String,
}

fn commands_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("commands"))
}

/// Names reserved for Loki's own handling.
const RESERVED: &[&str] = &["exit", "clear"];

pub fn expand(message: &str) -> Option<Expanded> {
    expand_in(message, &commands_dir()?)
}

pub fn expand_in(message: &str, dir: &std::path::Path) -> Option<Expanded> {
    let trimmed = message.trim();
    let rest = trimmed.strip_prefix('/')?;
    let (name, args) = match rest.split_once(char::is_whitespace) {
        Some((n, a)) => (n, a.trim()),
        None => (rest, ""),
    };
    // Looks like a command name (so "/usr/bin/foo" or "/ 3" are not), and isn't reserved.
    let valid = !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid || RESERVED.contains(&name) {
        return None;
    }
    let body = std::fs::read_to_string(dir.join(format!("{name}.md"))).ok()?;
    let text = if body.contains("$ARGUMENTS") {
        body.replace("$ARGUMENTS", args)
    } else if args.is_empty() {
        body
    } else {
        format!("{body}\n\nARGUMENTS: {args}")
    };
    Some(Expanded { name: name.to_string(), text })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(files: &[(&str, &str)]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("loki-cmd-test-{}-{}", std::process::id(), files.len()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, c) in files {
            std::fs::write(d.join(format!("{n}.md")), c).unwrap();
        }
        d
    }

    #[test]
    fn expands_with_and_without_arguments() {
        let d = dir_with(&[("eod", "Close the day. Date: $ARGUMENTS."), ("bod", "Start the day."), ("lc", "Lesson card walkthrough.")]);
        assert_eq!(expand_in("/eod 2026-10-08", &d).unwrap().text, "Close the day. Date: 2026-10-08.");
        assert_eq!(expand_in("/eod", &d).unwrap().text, "Close the day. Date: .");
        assert_eq!(expand_in("  /bod  ", &d).unwrap().text, "Start the day.");
        // No placeholder: arguments are appended.
        assert_eq!(expand_in("/lc 1101", &d).unwrap().text, "Lesson card walkthrough.\n\nARGUMENTS: 1101");
        assert_eq!(expand_in("/bod", &d).unwrap().name, "bod");
    }

    #[test]
    fn ignores_non_commands_and_reserved_names() {
        let d = dir_with(&[("exit", "nope"), ("bod", "x")]);
        assert!(expand_in("hello /bod", &d).is_none());
        assert!(expand_in("/usr/bin/env", &d).is_none());
        assert!(expand_in("/exit", &d).is_none()); // Loki's own toggle
        assert!(expand_in("/missing", &d).is_none());
        assert!(expand_in("/../etc/passwd", &d).is_none());
        assert!(expand_in("/", &d).is_none());
    }
}
