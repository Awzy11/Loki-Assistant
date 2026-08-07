use crate::config::{ChromaConfig, OllamaConfig};
use serde::Deserialize;

pub struct ChromaClient {
    http: reqwest::Client,
    ollama: OllamaConfig,
    chroma: ChromaConfig,
}

#[derive(Debug, Deserialize)]
struct EmbedResponse {
    embeddings: Vec<Vec<f32>>,
}

#[derive(Debug, Deserialize)]
struct QueryResponse {
    documents: Vec<Vec<String>>,
    metadatas: Vec<Vec<serde_json::Value>>,
    distances: Vec<Vec<f64>>,
}

#[derive(Debug, serde::Serialize)]
pub struct SemanticResult {
    pub path: String,
    pub snippet: String,
    pub distance: f64,
}

impl ChromaClient {
    pub fn new(ollama: OllamaConfig, chroma: ChromaConfig) -> Self {
        Self { http: reqwest::Client::new(), ollama, chroma }
    }

    async fn embed(&self, text: &str) -> anyhow::Result<Vec<f32>> {
        let url = format!("{}/api/embed", self.ollama.base_url());
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "model": self.chroma.embed_model, "input": text }))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("embed failed: {}", resp.status());
        }
        let parsed: EmbedResponse = resp.json().await?;
        parsed.embeddings.into_iter().next().ok_or_else(|| anyhow::anyhow!("embed returned no vectors"))
    }

    /// Semantic search over the vault's Chroma index — same collection the
    /// vault-search MCP server (for Hermes) already queries. Complements
    /// `ObsidianClient::simple_search`'s exact-keyword matching with meaning-based
    /// retrieval: good for "what have I written about X" style questions where
    /// the right words might not be the query's words.
    pub async fn semantic_search(&self, query: &str, n_results: u32) -> anyhow::Result<Vec<SemanticResult>> {
        let vector = self.embed(query).await?;

        let url = format!("{}/collections/{}/query", self.chroma.base_url(), self.chroma.collection_id);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({
                "query_embeddings": [vector],
                "n_results": n_results,
                "include": ["documents", "metadatas", "distances"]
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("chroma query failed: {status}: {body}");
        }
        let parsed: QueryResponse = resp.json().await?;

        let docs = parsed.documents.into_iter().next().unwrap_or_default();
        let metas = parsed.metadatas.into_iter().next().unwrap_or_default();
        let dists = parsed.distances.into_iter().next().unwrap_or_default();

        Ok(docs
            .into_iter()
            .zip(metas)
            .zip(dists)
            .map(|((doc, meta), distance)| {
                let path = meta.get("path").and_then(|v| v.as_str()).unwrap_or("?").to_string();
                let snippet: String = doc.chars().take(400).collect();
                SemanticResult { path, snippet, distance }
            })
            .collect())
    }
}
