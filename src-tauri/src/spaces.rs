//! The layout-A spaces the server knows about, and which of them stay on the local model.
//!
//! The browser used to be the only place that knew a chat belonged to the Money or Mail space
//! (`src/layoutA/spaces.ts`, kept in `localStorage`). The server now records it on the chat
//! itself (`Core::set_space`), and decides "local-only" from this list, never from what the
//! browser says. Recording it changes no routing: the `/exit` switch still does that.

/// Every space key and whether its chat stays on the local model. Keep in step with
/// `src/layoutA/spaces.ts` (a test checks).
pub const SPACES: &[(&str, bool)] = &[
    ("homelab", false),
    ("money", true),
    ("fitness", false),
    ("library", false),
    ("meetings", false),
    ("mail", true),
    ("news", false),
];

/// The space's name as the front end shows it (`label` in spaces.ts), used to title its chat.
pub fn label(key: &str) -> &'static str {
    match key {
        "homelab" => "Home lab",
        "money" => "Money",
        "fitness" => "Fitness",
        "library" => "Library",
        "meetings" => "Meetings",
        "mail" => "Mail",
        "news" => "News",
        _ => "Space",
    }
}

/// `Some(true)` for a local-only space, `Some(false)` for any other known space, `None` for an unknown key.
pub fn local_only(key: &str) -> Option<bool> {
    SPACES.iter().find(|(k, _)| *k == key).map(|(_, l)| *l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_mail_are_the_local_spaces() {
        assert_eq!(local_only("money"), Some(true));
        assert_eq!(local_only("mail"), Some(true));
        for k in ["homelab", "fitness", "library", "meetings", "news"] {
            assert_eq!(local_only(k), Some(false), "{k}");
        }
        assert_eq!(local_only("Money"), None);
        assert_eq!(local_only("bank"), None);
        assert_eq!(local_only(""), None);
    }

    #[test]
    fn list_matches_the_front_end() {
        let ts = include_str!("../../src/layoutA/spaces.ts");
        let mut seen = Vec::new();
        for line in ts.lines().filter(|l| l.trim_start().starts_with("{ key: \"")) {
            let key = line.split("key: \"").nth(1).and_then(|r| r.split('"').next()).unwrap();
            let local = line.contains("local: true");
            assert_eq!(local_only(key), Some(local), "space '{key}' differs between spaces.ts and spaces.rs");
            let label = line.split("label: \"").nth(1).and_then(|r| r.split('"').next()).unwrap();
            assert_eq!(super::label(key), label, "label of '{key}'");
            seen.push(key);
        }
        assert_eq!(seen.len(), SPACES.len(), "spaces.ts has {seen:?}");
    }
}
