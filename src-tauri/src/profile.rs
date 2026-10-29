//! The user's profile: where things live in their vault and how their backlog is organised. This is the one place that knows
//! folder names, so Loki works with any vault layout, not just the one it grew up with.
//!
//! Source of truth is `~/.config/loki/profile.toml` (or `$LOKI_PROFILE`). Every field is optional; what is missing falls back to
//! a generic blank-vault layout. Ready-made layouts ship under `packs/` (see `packs/scrum-zettelkasten/profile.toml`).
//! A profile file that exists but is wrong stops the server from starting instead of quietly writing to the wrong folders.

use serde::Deserialize;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Vault {
    pub inbox: String,
    pub daily: String,
    pub weeks: String,
    pub months: String,
    pub quarters: String,
    pub backlog: String,
    pub projects: String,
    pub notes: String,
    pub mocs: String,
    pub sources: String,
    pub reference: String,
    pub templates: String,
    pub archive: String,
    /// Where AI routines and findings live; edits there always need confirmation.
    pub agent: String,
}

impl Default for Vault {
    /// A blank vault: plain folder names, nothing numbered.
    fn default() -> Self {
        let s = |x: &str| x.to_string();
        Vault {
            inbox: s("Inbox"),
            daily: s("Daily"),
            weeks: s("Weeks"),
            months: s("Months"),
            quarters: s("Quarters"),
            backlog: s("Backlog"),
            projects: s("Projects"),
            notes: s("Notes"),
            mocs: s("MOCs"),
            sources: s("Sources"),
            reference: s("Reference"),
            templates: s("Templates"),
            archive: s("Archive"),
            agent: s("Loki"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Backlog {
    /// Subfolders of the backlog (and of the archive). Empty = a flat backlog.
    pub areas: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub vault: Vault,
    pub backlog: Backlog,
}

/// A folder name that is safe to join onto the vault root.
fn valid_folder(f: &str) -> bool {
    let f = f.trim();
    !f.is_empty() && f == f.trim_matches('/') && !f.starts_with('.') && !f.starts_with('~') && !f.contains("..") && !f.contains('\\') && !f.contains("//") && !f.contains(':') && f.len() <= 120
}

impl Profile {
    /// Parses and checks a profile file's text.
    pub fn from_toml(text: &str) -> Result<Profile, String> {
        let p: Profile = toml::from_str(text).map_err(|e| format!("profile.toml is not valid: {e}"))?;
        p.validate()?;
        Ok(p)
    }

    pub fn validate(&self) -> Result<(), String> {
        let v = &self.vault;
        let folders = [("inbox", &v.inbox), ("daily", &v.daily), ("weeks", &v.weeks), ("months", &v.months), ("quarters", &v.quarters), ("backlog", &v.backlog), ("projects", &v.projects), ("notes", &v.notes), ("mocs", &v.mocs), ("sources", &v.sources), ("reference", &v.reference), ("templates", &v.templates), ("archive", &v.archive), ("agent", &v.agent)];
        for (name, f) in folders {
            if !valid_folder(f) {
                return Err(format!("profile.toml: vault.{name} = {f:?} must be a plain folder name relative to the vault (no leading or trailing slash, no \"..\")"));
            }
        }
        for (i, (a, fa)) in folders.iter().enumerate() {
            if let Some((b, _)) = folders.iter().skip(i + 1).find(|(_, fb)| fb.to_lowercase() == fa.to_lowercase()) {
                return Err(format!("profile.toml: vault.{a} and vault.{b} point at the same folder ({fa})"));
            }
        }
        for a in &self.backlog.areas {
            if !valid_folder(a) || a.contains('/') {
                return Err(format!("profile.toml: backlog area {a:?} must be a single folder name"));
            }
        }
        let mut seen = std::collections::HashSet::new();
        if let Some(d) = self.backlog.areas.iter().find(|a| !seen.insert(a.to_lowercase())) {
            return Err(format!("profile.toml: backlog area {d:?} is listed twice"));
        }
        Ok(())
    }

    /// The Zettelkasten + Personal Scrum starter pack, as shipped in `packs/`.
    pub fn starter() -> Profile {
        Profile::from_toml(include_str!("../../packs/scrum-zettelkasten/profile.toml")).expect("the shipped starter pack is valid")
    }

    // ---- paths ----

    /// `<folder>/` for prefix checks.
    pub fn prefix(folder: &str) -> String {
        format!("{folder}/")
    }

    /// True when `path` is inside `folder`.
    pub fn inside(path: &str, folder: &str) -> bool {
        path.starts_with(&Self::prefix(folder))
    }

    /// Folders Loki never writes into on its own: finished work, templates, the AI instructions, today's notes and Obsidian's own files.
    pub fn protected_prefixes(&self) -> Vec<String> {
        vec![Self::prefix(&self.vault.archive), Self::prefix(&self.vault.templates), Self::prefix(&self.vault.agent), Self::prefix(&self.vault.daily), ".obsidian/".to_string()]
    }

    /// `<backlog>/<area>/<file>.md` (or `<backlog>/<file>.md` for a flat backlog) and nothing else.
    pub fn is_backlog_item(&self, p: &str) -> bool {
        let parts: Vec<&str> = p.split('/').collect();
        let file = parts.last().copied().unwrap_or("");
        let shape_ok = if self.backlog.areas.is_empty() {
            parts.len() == 2 && parts[0] == self.vault.backlog
        } else {
            parts.len() == 3 && parts[0] == self.vault.backlog && self.backlog.areas.iter().any(|a| a == parts[1])
        };
        shape_ok && file.ends_with(".md") && file.len() > 3 && !p.contains("..") && !file.starts_with('.')
    }

    /// Where a closed backlog item is filed: `<archive>/<area>/<file>` (or `<archive>/<file>`), or None if the path isn't a backlog item.
    pub fn archive_target(&self, backlog_path: &str) -> Option<String> {
        if !self.is_backlog_item(backlog_path) {
            return None;
        }
        let parts: Vec<&str> = backlog_path.split('/').collect();
        Some(if self.backlog.areas.is_empty() { format!("{}/{}", self.vault.archive, parts[1]) } else { format!("{}/{}/{}", self.vault.archive, parts[1], parts[2]) })
    }
}

fn path() -> PathBuf {
    std::env::var("LOKI_PROFILE").map(PathBuf::from).unwrap_or_else(|_| dirs::config_dir().unwrap_or_default().join("loki").join("profile.toml"))
}

static PROFILE: OnceLock<Profile> = OnceLock::new();

/// Loads the profile once. A missing file means the blank-vault defaults; a file that is present but wrong is an error.
pub fn init() -> Result<&'static Profile, String> {
    if let Some(p) = PROFILE.get() {
        return Ok(p);
    }
    let explicit = std::env::var("LOKI_PROFILE").is_ok();
    let p = match std::fs::read_to_string(path()) {
        Ok(text) => Profile::from_toml(&text)?,
        // no file at the usual place = a fresh install on the blank-vault defaults; a path that was asked for by name must exist
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => Profile::default(),
        Err(e) => return Err(format!("could not read {}: {e}", path().display())),
    };
    Ok(PROFILE.get_or_init(|| p))
}

/// The active profile. `init()` should have been called at startup; if it wasn't (tools) this falls back to the defaults.
#[cfg(not(test))]
pub fn get() -> &'static Profile {
    PROFILE.get().unwrap_or_else(|| PROFILE.get_or_init(|| init().map(|p| p.clone()).unwrap_or_default()))
}

/// In tests the active profile is the shipped starter pack, so path tests check the numbered layout; the blank defaults are tested directly.
#[cfg(test)]
pub fn get() -> &'static Profile {
    static T: OnceLock<Profile> = OnceLock::new();
    T.get_or_init(Profile::starter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_vault_defaults_are_valid_and_plain() {
        let p = Profile::default();
        assert!(p.validate().is_ok());
        assert_eq!(p.vault.inbox, "Inbox");
        assert!(p.backlog.areas.is_empty());
    }

    #[test]
    fn starter_pack_is_the_numbered_layout() {
        let p = Profile::starter();
        assert_eq!(p.vault.backlog, "30 - Backlog");
        assert_eq!(p.vault.archive, "99 - Archive");
        assert_eq!(p.backlog.areas, vec!["Tech", "Home", "School", "Self"]);
    }

    #[test]
    fn partial_files_fall_back_per_field() {
        let p = Profile::from_toml("[vault]\ninbox = \"Capture\"\n").unwrap();
        assert_eq!(p.vault.inbox, "Capture");
        assert_eq!(p.vault.daily, "Daily");
    }

    #[test]
    fn bad_profiles_are_refused() {
        for bad in ["[vault]\ninbox = \"../outside\"\n", "[vault]\ninbox = \"/abs\"\n", "[vault]\ninbox = \"Inbox/\"\n", "[vault]\ninbox = \"Notes\"\n", "[vault]\ninbox = \"\"\n", "[backlog]\nareas = [\"A/B\"]\n", "[backlog]\nareas = [\"A\", \"a\"]\n", "[vault\n"] {
            assert!(Profile::from_toml(bad).is_err(), "should refuse: {bad:?}");
        }
    }

    #[test]
    fn backlog_item_paths_follow_the_profile() {
        let s = Profile::starter();
        assert!(s.is_backlog_item("30 - Backlog/Tech/Thing.md"));
        assert!(!s.is_backlog_item("30 - Backlog/Thing.md"));
        assert!(!s.is_backlog_item("30 - Backlog/Other/Thing.md"));
        assert!(!s.is_backlog_item("30 - Backlog/Tech/../../x.md"));
        assert!(!s.is_backlog_item("10 - Daily/2026-10-28.md"));
        let flat = Profile::default();
        assert!(flat.is_backlog_item("Backlog/Thing.md"));
        assert!(!flat.is_backlog_item("Backlog/Tech/Thing.md"));
    }

    #[test]
    fn archive_targets() {
        assert_eq!(Profile::starter().archive_target("30 - Backlog/Tech/Thing.md").as_deref(), Some("99 - Archive/Tech/Thing.md"));
        assert_eq!(Profile::default().archive_target("Backlog/Thing.md").as_deref(), Some("Archive/Thing.md"));
        assert_eq!(Profile::starter().archive_target("50 - Notes/x.md"), None);
    }

    #[test]
    fn protected_folders_follow_the_profile() {
        let p = Profile::starter();
        let prot = p.protected_prefixes();
        for f in ["99 - Archive/", "90 - Templates/", "AI Infrastructure/", "10 - Daily/", ".obsidian/"] {
            assert!(prot.iter().any(|x| x == f), "{f} should be protected");
        }
    }
}
