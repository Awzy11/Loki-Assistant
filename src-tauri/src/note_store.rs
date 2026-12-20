//! Where a feature keeps its notes (plan: "NoteStore"). Two implementations:
//!
//! - [`ObsidianClient`]: the owner's vault through the Local REST API. The owner's Loki passes
//!   `&core.obsidian`, so nothing about its behaviour changes.
//! - [`FolderStore`]: plain Markdown files in a folder, for a standalone tool
//!   (`ToolHome::notes()` puts it in the tool's own data folder).
//!
//! Paths are vault-style: relative, `/`-separated. Listing a folder returns its entries relative to
//! that folder, sub-folders with a trailing `/` (the REST API's convention, which features rely on).

use crate::obsidian::ObsidianClient;
use async_trait::async_trait;
use std::path::{Component, Path, PathBuf};

#[async_trait]
pub trait NoteStore: Send + Sync {
    /// Entries in `dir` (the root when `None`), sub-folders ending in `/`.
    async fn list_files(&self, dir: Option<&str>) -> anyhow::Result<Vec<String>>;
    async fn read_file(&self, path: &str) -> anyhow::Result<String>;
    /// Replaces the whole note, creating it (and its folders) if needed.
    async fn put_content(&self, path: &str, content: &str) -> anyhow::Result<()>;
    /// Adds to the end of the note, creating it if needed.
    async fn append_content(&self, path: &str, content: &str) -> anyhow::Result<()>;
    async fn delete_file(&self, path: &str) -> anyhow::Result<()>;
}

#[async_trait]
impl NoteStore for ObsidianClient {
    async fn list_files(&self, dir: Option<&str>) -> anyhow::Result<Vec<String>> {
        ObsidianClient::list_files(self, dir).await
    }
    async fn read_file(&self, path: &str) -> anyhow::Result<String> {
        ObsidianClient::read_file(self, path).await
    }
    async fn put_content(&self, path: &str, content: &str) -> anyhow::Result<()> {
        ObsidianClient::put_content(self, path, content).await
    }
    async fn append_content(&self, path: &str, content: &str) -> anyhow::Result<()> {
        ObsidianClient::append_content(self, path, content).await
    }
    async fn delete_file(&self, path: &str) -> anyhow::Result<()> {
        ObsidianClient::delete_file(self, path).await
    }
}

/// Notes as plain files under one folder. Paths that would leave the folder are refused.
#[derive(Debug, Clone)]
pub struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, path: &str) -> anyhow::Result<PathBuf> {
        let rel = Path::new(path.trim_matches('/'));
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            anyhow::bail!("not a note path: {path:?}");
        }
        Ok(self.root.join(rel))
    }
}

#[async_trait]
impl NoteStore for FolderStore {
    async fn list_files(&self, dir: Option<&str>) -> anyhow::Result<Vec<String>> {
        let d = match dir {
            Some(p) if !p.trim_matches('/').is_empty() => self.resolve(p)?,
            _ => self.root.clone(),
        };
        let mut out = Vec::new();
        let mut rd = tokio::fs::read_dir(&d).await.map_err(|e| anyhow::anyhow!("list_files({dir:?}) failed: {e}"))?;
        while let Some(e) = rd.next_entry().await? {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            out.push(if e.file_type().await?.is_dir() { format!("{name}/") } else { name });
        }
        out.sort();
        Ok(out)
    }

    async fn read_file(&self, path: &str) -> anyhow::Result<String> {
        let p = self.resolve(path)?;
        tokio::fs::read_to_string(&p).await.map_err(|e| anyhow::anyhow!("read_file({path}) failed: {e}"))
    }

    async fn put_content(&self, path: &str, content: &str) -> anyhow::Result<()> {
        let p = self.resolve(path)?;
        if let Some(parent) = p.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        // Write then rename, so a crash never leaves half a note.
        let tmp = p.with_extension("md.tmp");
        tokio::fs::write(&tmp, content).await?;
        tokio::fs::rename(&tmp, &p).await?;
        Ok(())
    }

    async fn append_content(&self, path: &str, content: &str) -> anyhow::Result<()> {
        use tokio::io::AsyncWriteExt;
        let p = self.resolve(path)?;
        if let Some(parent) = p.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let mut f = tokio::fs::OpenOptions::new().create(true).append(true).open(&p).await?;
        f.write_all(content.as_bytes()).await?;
        Ok(())
    }

    async fn delete_file(&self, path: &str) -> anyhow::Result<()> {
        let p = self.resolve(path)?;
        tokio::fs::remove_file(&p).await.map_err(|e| anyhow::anyhow!("delete_file({path}) failed: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("loki-note-store-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn folder_store_reads_writes_and_lists_like_the_vault() {
        let root = tmp();
        let s = FolderStore::new(root.clone());
        s.put_content("15 - Training/2026-12-20 — Pull Day.md", "# Pull\n").await.unwrap();
        s.append_content("15 - Training/2026-12-20 — Pull Day.md", "- row\n").await.unwrap();
        s.put_content("15 - Training/Programs/P.md", "x").await.unwrap();
        assert_eq!(s.read_file("15 - Training/2026-12-20 — Pull Day.md").await.unwrap(), "# Pull\n- row\n");
        assert_eq!(s.list_files(Some("15 - Training")).await.unwrap(), ["2026-12-20 — Pull Day.md", "Programs/"]);
        assert_eq!(s.list_files(None).await.unwrap(), ["15 - Training/"]);
        s.delete_file("15 - Training/Programs/P.md").await.unwrap();
        assert!(s.read_file("15 - Training/Programs/P.md").await.is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn folder_store_refuses_paths_outside_its_folder() {
        let root = tmp();
        let s = FolderStore::new(root.join("notes"));
        for bad in ["../x.md", "a/../../x.md", "./x.md"] {
            assert!(s.put_content(bad, "x").await.is_err(), "{bad}");
            assert!(s.read_file(bad).await.is_err(), "{bad}");
        }
        assert!(!root.join("x.md").exists());
        // A leading slash is a vault-style path, kept inside the folder.
        s.put_content("/etc/n.md", "x").await.unwrap();
        assert!(root.join("notes/etc/n.md").exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
