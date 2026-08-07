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
pub struct Config {
    pub ollama: OllamaConfig,
    pub obsidian: ObsidianConfig,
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
