use crate::config::ObsidianConfig;
use serde::Deserialize;

pub struct ObsidianClient {
    http: reqwest::Client,
    config: ObsidianConfig,
}

#[derive(Debug, Deserialize)]
struct VaultListing {
    files: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SearchResult {
    filename: String,
    #[serde(default)]
    score: f64,
}

impl ObsidianClient {
    pub fn new(config: ObsidianConfig) -> Self {
        Self { http: reqwest::Client::new(), config }
    }

    fn auth(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        builder.bearer_auth(&self.config.api_key)
    }

    /// Lists the vault root, or a specific directory if `path` is Some (no leading/trailing slash needed).
    pub async fn list_files(&self, path: Option<&str>) -> anyhow::Result<Vec<String>> {
        let url = match path {
            Some(p) => format!("{}/vault/{}/", self.config.base_url(), p.trim_matches('/')),
            None => format!("{}/vault/", self.config.base_url()),
        };
        let resp = self.auth(self.http.get(&url)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("list_files({path:?}) failed: {}", resp.status());
        }
        let listing: VaultListing = resp.json().await?;
        Ok(listing.files)
    }

    /// Reads a single file's raw content.
    pub async fn read_file(&self, path: &str) -> anyhow::Result<String> {
        let url = format!("{}/vault/{}", self.config.base_url(), path.trim_start_matches('/'));
        let resp = self.auth(self.http.get(&url)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("read_file({path}) failed: {}", resp.status());
        }
        Ok(resp.text().await?)
    }

    /// Appends content to a file, creating it if it doesn't exist.
    pub async fn append_content(&self, path: &str, content: &str) -> anyhow::Result<()> {
        let url = format!("{}/vault/{}", self.config.base_url(), path.trim_start_matches('/'));
        let resp = self
            .auth(self.http.post(&url))
            .header("Content-Type", "text/markdown")
            .body(content.to_string())
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("append_content({path}) failed: {}", resp.status());
        }
        Ok(())
    }

    /// Deletes a file outright. No confirmation here — the agent layer must gate this
    /// behind explicit user confirmation before ever calling it (Tier 2, per the vault's
    /// own AI Permission Model — mirror that policy in Loki, don't relax it).
    pub async fn delete_file(&self, path: &str) -> anyhow::Result<()> {
        let url = format!("{}/vault/{}", self.config.base_url(), path.trim_start_matches('/'));
        let resp = self.auth(self.http.delete(&url)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("delete_file({path}) failed: {}", resp.status());
        }
        Ok(())
    }

    /// Simple full-text search across the vault.
    pub async fn simple_search(&self, query: &str, context_length: u32) -> anyhow::Result<Vec<(String, f64)>> {
        let url = format!(
            "{}/search/simple/?query={}&contextLength={}",
            self.config.base_url(),
            urlencoding::encode(query),
            context_length
        );
        let resp = self.auth(self.http.post(&url)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("simple_search({query}) failed: {}", resp.status());
        }
        let results: Vec<SearchResult> = resp.json().await?;
        Ok(results.into_iter().map(|r| (r.filename, r.score)).collect())
    }
}
