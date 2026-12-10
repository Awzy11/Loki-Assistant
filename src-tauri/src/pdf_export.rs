//! Vault note -> PDF handout. Front matter is dropped, Obsidian links become plain text, and pandoc
//! renders through WeasyPrint with the stylesheet Odin used for its handouts (assets/pdf.css).

use std::process::Stdio;
use tokio::io::AsyncWriteExt;

const CSS: &str = include_str!("../assets/pdf.css");

/// Strips front matter and turns `[[target|label]]` / `[[target]]` / `![[embed]]` into plain text.
pub fn clean(note: &str) -> String {
    let body = match note.strip_prefix("---\n").and_then(|r| r.split_once("\n---\n")) {
        Some((_, rest)) => rest,
        None => note,
    };
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(i) = rest.find("[[") {
        let Some(j) = rest[i..].find("]]") else { break };
        let before = &rest[..i];
        out.push_str(before.strip_suffix('!').unwrap_or(before));
        let inner = &rest[i + 2..i + j];
        let shown = inner.split_once('|').map(|(_, l)| l).unwrap_or(inner);
        out.push_str(shown.split('#').next().unwrap_or(shown));
        rest = &rest[i + j + 2..];
    }
    out.push_str(rest);
    out
}

pub async fn render(note: &str) -> Result<Vec<u8>, String> {
    let dir = std::env::temp_dir().join(format!("loki-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let css = dir.join("pdf.css");
    std::fs::write(&css, CSS).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{}.pdf", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    let mut child = tokio::process::Command::new("pandoc")
        .args(["-f", "markdown", "-t", "pdf", "--pdf-engine=weasyprint", "--metadata", "pagetitle=Loki"])
        .arg(format!("--css={}", css.display()))
        .arg("-o").arg(&out)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("couldn't start pandoc: {e}"))?;
    child.stdin.take().ok_or("no stdin")?.write_all(clean(note).as_bytes()).await.map_err(|e| e.to_string())?;
    let done = tokio::time::timeout(std::time::Duration::from_secs(180), child.wait_with_output()).await
        .map_err(|_| "the PDF took longer than 3 minutes".to_string())?.map_err(|e| e.to_string())?;
    if !done.status.success() {
        return Err(format!("pandoc failed: {}", String::from_utf8_lossy(&done.stderr).chars().take(300).collect::<String>()));
    }
    let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn drops_front_matter_and_flattens_links() {
        let n = "---\ntags: [a]\n---\n# T\nSee [[Some Note|this]] and [[Other#Part]] ![[pic.png]].";
        assert_eq!(super::clean(n), "# T\nSee this and Other pic.png.");
    }
}
