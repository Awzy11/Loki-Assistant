use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct OllamaConfig {
    pub host: String,
    pub port: u16,
    pub model: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ObsidianConfig {
    pub host: String,
    pub port: u16,
    pub api_key: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChromaConfig {
    pub host: String,
    pub port: u16,
    pub collection_id: String,
    pub embed_model: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClaudeConfig {
    #[serde(default = "default_claude_binary")]
    pub binary_path: String,
    #[serde(default = "default_claude_timeout_secs")]
    pub timeout_secs: u64,
}

impl Default for ClaudeConfig {
    fn default() -> Self {
        Self { binary_path: default_claude_binary(), timeout_secs: default_claude_timeout_secs() }
    }
}

fn default_claude_binary() -> String {
    "claude".to_string()
}

fn default_claude_timeout_secs() -> u64 {
    120
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub ollama: OllamaConfig,
    pub obsidian: ObsidianConfig,
    pub chroma: ChromaConfig,
    /// Optional — an existing config.toml with no [claude] section still loads fine and
    /// falls back to `claude` on PATH with a 120s timeout.
    #[serde(default)]
    pub claude: ClaudeConfig,
}

impl OllamaConfig {
    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }
}

impl ObsidianConfig {
    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }
}

impl ChromaConfig {
    /// Base URL through the tenant/database path — matches Chroma's v2 API shape,
    /// same as the reference vault-search-mcp implementation on loki-host.
    pub fn base_url(&self) -> String {
        format!(
            "http://{}:{}/api/v2/tenants/default_tenant/databases/default_database",
            self.host, self.port
        )
    }
}

fn config_path() -> anyhow::Result<PathBuf> {
    let dir = dirs::config_dir().ok_or_else(|| anyhow::anyhow!("no config dir found for this OS"))?;
    Ok(dir.join("loki").join("config.toml"))
}

pub fn load() -> anyhow::Result<Config> {
    let path = config_path()?;
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        anyhow::anyhow!(
            "couldn't read config at {} ({e}). Copy config.example.toml to that path and fill in real values.",
            path.display()
        )
    })?;
    let config: Config = toml::from_str(&raw)?;
    Ok(config)
}
