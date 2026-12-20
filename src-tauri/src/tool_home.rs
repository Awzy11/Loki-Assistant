//! Settings, data folder and AI engine for a standalone tool (see docs/feature-split-plan.md, "Decisions").
//!
//! Each person runs their own copy of each tool, and each tool brings its own AI. A tool keeps
//! everything in two folders of its own, named after the tool:
//!
//! - settings: `<config dir>/loki-tools/<tool>/settings.toml` (e.g. `~/.config/loki-tools/fitness/`)
//! - data:     `<data dir>/loki-tools/<tool>/`                (e.g. `~/.local/share/loki-tools/fitness/`)
//!
//! Nothing here reads Loki's own config, the vault, the home network or the owner's keys.
//!
//! The engine is one of two:
//!
//! - **OpenAI-compatible:** base URL, API key and model. The key lives only in the person's local
//!   settings file (written 0600), never in the repo. Claude works here through Anthropic's
//!   OpenAI-compatible endpoint with an API key ([`EngineSetting::anthropic_api`]).
//! - **Claude Code:** runs the person's own installed, unmodified `claude` CLI, which they sign in
//!   to themselves. The tool never handles, stores or passes their login or token, and offers no
//!   Claude login: this setting has no field that could hold one, and a settings file that tries
//!   to add one is refused.
//!
//! Owner's Loki is unaffected: it keeps its own engines (`crate::engines`) and the finance guard.

use crate::providers::{ClaudeCliProvider, LlmProvider, OpenAiCompatibleClient};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Anthropic's OpenAI-compatible endpoint (takes an Anthropic API key, not a subscription login).
pub const ANTHROPIC_OPENAI_BASE_URL: &str = "https://api.anthropic.com/v1/";

const IDLE_TIMEOUT_SECS: u64 = 300;

/// Which AI a standalone tool uses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EngineSetting {
    OpenaiCompatible {
        base_url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        api_key: Option<String>,
        model: String,
    },
    /// The person's own `claude` CLI. Deliberately no login, token or key field.
    ClaudeCode {
        /// Path to `claude`; default: `claude` on PATH.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        binary: Option<String>,
        /// A CLI alias (`sonnet`, `opus`, `haiku`) or full id; default: the CLI's own default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
}

impl std::fmt::Debug for EngineSetting {
    // Never prints the API key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OpenaiCompatible { base_url, api_key, model } => f
                .debug_struct("OpenaiCompatible")
                .field("base_url", base_url)
                .field("api_key", &api_key.as_ref().map(|_| "<set>"))
                .field("model", model)
                .finish(),
            Self::ClaudeCode { binary, model } => {
                f.debug_struct("ClaudeCode").field("binary", binary).field("model", model).finish()
            }
        }
    }
}

impl EngineSetting {
    /// Claude through Anthropic's OpenAI-compatible endpoint, with the person's own API key.
    pub fn anthropic_api(api_key: String, model: String) -> Self {
        Self::OpenaiCompatible { base_url: ANTHROPIC_OPENAI_BASE_URL.into(), api_key: Some(api_key), model }
    }

    /// Does this engine send the conversation off the machine?
    pub fn is_cloud(&self) -> bool {
        match self {
            Self::ClaudeCode { .. } => true,
            Self::OpenaiCompatible { base_url, .. } => {
                let rest = base_url.split("://").nth(1).unwrap_or(base_url);
                let host = if rest.starts_with('[') { rest.split(']').next().unwrap_or("").trim_start_matches('[') } else { rest.split(['/', ':']).next().unwrap_or("") };
                !matches!(host, "localhost" | "127.0.0.1" | "::1")
            }
        }
    }
}

/// A tool's settings file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineSetting>,
}

/// A tool's own settings and data folders.
#[derive(Debug, Clone)]
pub struct ToolHome {
    pub name: String,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
}

impl ToolHome {
    /// The standard folders for tool `name` (lowercase letters, digits and `-`).
    pub fn for_tool(name: &str) -> anyhow::Result<Self> {
        let config = crate::paths::config_dir().ok_or_else(|| anyhow::anyhow!("no config folder on this system"))?;
        let data = crate::paths::data_dir().ok_or_else(|| anyhow::anyhow!("no data folder on this system"))?;
        Self::under(name, config, data)
    }

    /// Folders for tool `name` under the given base folders (tests, or a portable install).
    pub fn under(name: &str, config_base: PathBuf, data_base: PathBuf) -> anyhow::Result<Self> {
        if !valid_name(name) {
            anyhow::bail!("tool name must be lowercase letters, digits and '-': {name:?}");
        }
        Ok(Self {
            name: name.into(),
            config_dir: config_base.join("loki-tools").join(name),
            data_dir: data_base.join("loki-tools").join(name),
        })
    }

    pub fn settings_path(&self) -> PathBuf {
        self.config_dir.join("settings.toml")
    }

    /// Reads the settings; a missing file means defaults (no engine chosen yet).
    pub fn load(&self) -> anyhow::Result<ToolSettings> {
        match std::fs::read_to_string(self.settings_path()) {
            Ok(raw) => toml::from_str(&raw).map_err(|e| anyhow::anyhow!("{}: {e}", self.settings_path().display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ToolSettings::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Writes the settings, readable only by the person (it may hold an API key).
    pub fn save(&self, s: &ToolSettings) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        crate::paths::write_private(&self.settings_path(), toml::to_string_pretty(s)?)?;
        Ok(())
    }

    /// The data folder, created if needed.
    pub fn data(&self) -> anyhow::Result<PathBuf> {
        std::fs::create_dir_all(&self.data_dir)?;
        Ok(self.data_dir.clone())
    }

    /// The tool's notes: plain Markdown files in `<data dir>/notes/`, never the owner's vault.
    pub fn notes(&self) -> anyhow::Result<crate::note_store::FolderStore> {
        let dir = self.data()?.join("notes");
        std::fs::create_dir_all(&dir)?;
        Ok(crate::note_store::FolderStore::new(dir))
    }

    /// The chat engine from the settings.
    pub fn engine(&self) -> anyhow::Result<Arc<dyn LlmProvider>> {
        let setting = self.load()?.engine.ok_or_else(|| {
            anyhow::anyhow!("no AI engine chosen yet: set [engine] in {}", self.settings_path().display())
        })?;
        Ok(match setting {
            EngineSetting::OpenaiCompatible { base_url, api_key, model } => {
                Arc::new(OpenAiCompatibleClient::new(base_url, api_key, model))
            }
            EngineSetting::ClaudeCode { binary, model } => Arc::new(ClaudeCliProvider::in_dir(
                binary.unwrap_or_else(|| "claude".into()),
                model,
                IDLE_TIMEOUT_SECS,
                self.data_dir.join("claude-cwd"),
            )),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp() -> Tmp {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("loki-tool-home-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }

    fn home(t: &Tmp) -> ToolHome {
        ToolHome::under("fitness", t.path().join("cfg"), t.path().join("data")).unwrap()
    }

    #[test]
    fn folders_are_per_tool() {
        let t = tmp();
        let h = home(&t);
        assert_eq!(h.settings_path(), t.path().join("cfg/loki-tools/fitness/settings.toml"));
        assert_eq!(h.data().unwrap(), t.path().join("data/loki-tools/fitness"));
        assert!(ToolHome::under("../x", t.path().into(), t.path().into()).is_err());
        assert!(ToolHome::under("Fit", t.path().into(), t.path().into()).is_err());
    }

    #[test]
    fn missing_settings_mean_no_engine() {
        let t = tmp();
        let h = home(&t);
        assert_eq!(h.load().unwrap(), ToolSettings::default());
        assert!(h.engine().is_err());
    }

    #[test]
    fn openai_settings_round_trip_privately() {
        let t = tmp();
        let h = home(&t);
        let s = ToolSettings { engine: Some(EngineSetting::anthropic_api("sk-test".into(), "claude-x".into())) };
        h.save(&s).unwrap();
        assert_eq!(h.load().unwrap(), s);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(h.settings_path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert_eq!(h.engine().unwrap().name(), "openai_compatible");
    }

    #[test]
    fn notes_live_in_the_tool_data_folder() {
        let t = tmp();
        let h = home(&t);
        assert_eq!(h.notes().unwrap().root(), t.path().join("data/loki-tools/fitness/notes"));
    }

    #[test]
    fn debug_never_shows_the_key() {
        let e = EngineSetting::anthropic_api("sk-secret-value".into(), "m".into());
        let d = format!("{e:?}");
        assert!(!d.contains("sk-secret-value"));
        assert!(d.contains("<set>"));
    }

    #[test]
    fn claude_code_setting_has_no_login_field() {
        let ok: ToolSettings = toml::from_str("[engine]\nkind = \"claude_code\"\nmodel = \"sonnet\"\n").unwrap();
        assert_eq!(ok.engine, Some(EngineSetting::ClaudeCode { binary: None, model: Some("sonnet".into()) }));
        for field in ["oauth_token = \"x\"", "api_key = \"x\"", "token = \"x\""] {
            let raw = format!("[engine]\nkind = \"claude_code\"\n{field}\n");
            assert!(toml::from_str::<ToolSettings>(&raw).is_err(), "{field} must be refused");
        }
    }

    #[test]
    fn claude_code_runs_in_the_tool_folder() {
        let t = tmp();
        let h = home(&t);
        h.save(&ToolSettings { engine: Some(EngineSetting::ClaudeCode { binary: None, model: None }) }).unwrap();
        let p = h.engine().unwrap();
        assert!(p.is_cloud());
        assert!(t.path().join("data/loki-tools/fitness/claude-cwd").is_dir());
    }

    #[test]
    fn local_openai_endpoint_is_not_cloud() {
        let local = EngineSetting::OpenaiCompatible { base_url: "http://localhost:11434/v1".into(), api_key: None, model: "m".into() };
        assert!(!local.is_cloud());
        let v6 = EngineSetting::OpenaiCompatible { base_url: "http://[::1]:8080/v1".into(), api_key: None, model: "m".into() };
        assert!(!v6.is_cloud());
        assert!(EngineSetting::anthropic_api("k".into(), "m".into()).is_cloud());
    }
}
