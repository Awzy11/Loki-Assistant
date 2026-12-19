//! Shared files (2026-12-10): what Loki makes or picks out for the chat (a generated CSV or page, a vault image, a
//! PDF on the server) is copied here and served at a keyed link, so the chat can show it inline (images) or as a
//! file card. The link carries its own key because an `<img>` or download link can't send the API token, the same
//! scheme as the daily brief's audio. Files expire after `KEEP_DAYS`; anything worth keeping goes to the vault/NAS.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const KEEP_DAYS: u64 = 14;
/// Largest file Loki will copy into the share store.
pub const MAX_BYTES: usize = 100 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct FileRef {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub created: u64,
    pub key: String,
}

impl FileRef {
    /// The served address, relative to Loki (the chat only displays images from Loki itself).
    pub fn url(&self) -> String {
        format!("/api/v1/files/{}/{}?k={}", self.id, urlencoding(&self.name), self.key)
    }
    /// What a model puts in its reply: an image renders inline, anything else as a file card.
    pub fn markdown(&self) -> String {
        if self.mime.starts_with("image/") {
            format!("![{}]({})", self.name, self.url())
        } else {
            format!("[{}]({})", self.name, self.url())
        }
    }
}

fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn root() -> Option<PathBuf> {
    crate::paths::data_dir().map(|d| d.join("loki").join("files"))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A plain file name: no folders, no leading dot, nothing a shell or URL would trip on.
pub fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = base.chars().map(|c| if c.is_alphanumeric() || " ._-()".contains(c) { c } else { '_' }).collect();
    let s = s.trim().trim_start_matches('.').to_string();
    if s.is_empty() { "file".into() } else { s.chars().take(120).collect() }
}

pub fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "csv" => "text/csv",
        "md" => "text/markdown",
        "txt" | "log" => "text/plain",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Stores `bytes` as a new shared file.
pub fn save(name: &str, bytes: &[u8]) -> anyhow::Result<FileRef> {
    if bytes.len() > MAX_BYTES {
        anyhow::bail!("file is {} MB; the limit is {} MB", bytes.len() / 1_048_576, MAX_BYTES / 1_048_576);
    }
    let name = clean_name(name);
    let f = FileRef {
        id: format!("{:x}-{:08x}", now(), rand::random::<u32>()),
        mime: mime_of(&name).to_string(),
        size: bytes.len() as u64,
        created: now(),
        key: format!("{:032x}", rand::random::<u128>()),
        name,
    };
    let dir = root().ok_or_else(|| anyhow::anyhow!("no data directory"))?.join(&f.id);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("data"), bytes)?;
    std::fs::write(dir.join("meta.json"), serde_json::to_vec(&f)?)?;
    Ok(f)
}

/// The file and its bytes, if `key` matches.
pub fn open(id: &str, key: &str) -> Option<(FileRef, Vec<u8>)> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let dir = root()?.join(id);
    let f: FileRef = serde_json::from_slice(&std::fs::read(dir.join("meta.json")).ok()?).ok()?;
    if f.key.is_empty() || f.key != key {
        return None;
    }
    let bytes = std::fs::read(dir.join("data")).ok()?;
    Some((f, bytes))
}

/// Paths on this machine that may never be shared, however a model asks: keys, tokens, configs, browser profiles.
pub fn forbidden(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase();
    const BAD: [&str; 14] = ["/.ssh", "/.gnupg", "/.config/loki", "/.claude", "/.aws", "/.docker", "/.kube", "/.netrc", "/.mozilla", "/.pki", "/.password-store", "/keyrings", "/etc/", "/proc/"];
    BAD.iter().any(|b| s.contains(b))
        || s.contains("secret")
        || s.contains("token")
        || s.contains("credential")
        || s.contains("password")
        || s.contains("private")
        || s.ends_with(".money.json")
        || s.contains("finance-notified")
        || s.ends_with(".env")
        || s.contains("/.env")
        || s.ends_with(".pem")
        || s.ends_with(".key")
        || s.ends_with("id_rsa")
        || s.ends_with("id_ed25519")
}

/// Copies a file from this machine's home folder into the share store. Anything outside home, or matching
/// `forbidden`, is refused; symlinks are resolved first so a link can't point around the rule.
pub fn share_local(path: &str) -> anyhow::Result<FileRef> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("no home folder"))?;
    let p = PathBuf::from(path.replacen('~', &home.to_string_lossy(), 1));
    let real = std::fs::canonicalize(&p).map_err(|e| anyhow::anyhow!("can't open {path}: {e}"))?;
    if !real.starts_with(&home) {
        anyhow::bail!("only files under the home folder can be shared");
    }
    if forbidden(&real) {
        anyhow::bail!("refused: {path} looks like keys, tokens or configuration, which are never shared");
    }
    let meta = std::fs::metadata(&real)?;
    if !meta.is_file() {
        anyhow::bail!("{path} isn't a file");
    }
    if meta.len() as usize > MAX_BYTES {
        anyhow::bail!("{path} is {} MB; the limit is {} MB", meta.len() / 1_048_576, MAX_BYTES / 1_048_576);
    }
    save(&real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), &std::fs::read(&real)?)
}

/// Deletes shared files older than `KEEP_DAYS`; runs at startup and then daily.
pub fn spawn_cleanup() {
    tokio::spawn(async {
        loop {
            if let Some(dir) = root() {
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    let cutoff = now().saturating_sub(KEEP_DAYS * 86_400);
                    for e in entries.flatten() {
                        let old = std::fs::read(e.path().join("meta.json")).ok().and_then(|b| serde_json::from_slice::<FileRef>(&b).ok()).map(|f| f.created < cutoff).unwrap_or(false);
                        if old {
                            let _ = std::fs::remove_dir_all(e.path());
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(86_400)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_mimes_and_markdown() {
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name(".bashrc"), "bashrc");
        assert_eq!(clean_name("Q4 plan (v2).pdf"), "Q4 plan (v2).pdf");
        assert_eq!(mime_of("a.PNG"), "image/png");
        let f = FileRef { id: "abc-1".into(), name: "chart one.png".into(), mime: "image/png".into(), key: "k".into(), ..Default::default() };
        assert_eq!(f.markdown(), "![chart one.png](/api/v1/files/abc-1/chart%20one.png?k=k)");
        let g = FileRef { name: "data.csv".into(), mime: "text/csv".into(), ..f };
        assert!(g.markdown().starts_with("[data.csv]("));
    }

    #[test]
    fn secrets_are_never_shareable() {
        for p in ["/home/a/.ssh/id_ed25519", "/home/a/.config/loki/api_token", "/home/a/proj/.env", "/home/a/my-secrets.txt", "/home/a/server.pem", "/home/a/.claude.json"] {
            assert!(forbidden(Path::new(p)), "{p}");
        }
        assert!(!forbidden(Path::new("/home/a/Pictures/chart.png")));
    }

    #[test]
    fn open_rejects_bad_ids() {
        assert!(open("../x", "k").is_none());
        assert!(open("", "k").is_none());
    }
}
