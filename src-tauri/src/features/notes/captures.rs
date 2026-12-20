//! Quick captures: one thought, added as a bullet under the day's Captures heading. No model runs. If today's note doesn't exist yet,
//! the capture goes to an Inbox note instead, so nothing typed is lost.

/// The line range of the section's body: after its `## ` heading, up to the next heading or `---` divider.
fn body(lines: &[&str], heading: &str) -> Option<(usize, usize)> {
    let want = format!("## {heading}");
    // the heading may carry a trailing remark ("## Captures *(…)*") but not a longer name ("## Captured")
    let at = lines.iter().position(|l| l.strip_prefix(&want).is_some_and(|r| r.is_empty() || r.starts_with(' ')))?;
    let end = (at + 1..lines.len()).find(|&i| lines[i].starts_with("# ") || lines[i].starts_with("## ") || lines[i].trim_end() == "---").unwrap_or(lines.len());
    Some((at + 1, end))
}

/// The capture as a bullet. Further lines are indented under it, so typed text can never become a heading or a divider.
pub fn bullet(time: &str, text: &str) -> Option<String> {
    let mut parts = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty());
    let mut out = format!("- {time} {}", parts.next()?.trim_start());
    for l in parts {
        out.push_str("\n    ");
        out.push_str(l);
    }
    Some(out)
}

/// `note` with `bullet` added at the end of the section (the section is created at the end of the note if there is none).
pub fn insert(note: &str, heading: &str, bullet: &str) -> String {
    let mut lines: Vec<&str> = note.lines().collect();
    match body(&lines, heading) {
        Some((start, end)) => {
            let after_text = (start..end).rev().find(|&i| !lines[i].trim().is_empty()).map_or(start, |i| i + 1);
            // an empty "-" left by the template is replaced rather than kept above the first capture
            if after_text > start && matches!(lines[after_text - 1].trim(), "-" | "*") {
                lines[after_text - 1] = bullet;
            } else {
                lines.insert(after_text, bullet);
            }
        }
        None => {
            let want = format!("## {heading}");
            let mut out = note.trim_end().to_string();
            out.push_str(&format!("\n\n{want}\n{bullet}\n"));
            return out;
        }
    }
    let mut out = lines.join("\n");
    if note.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// The captures already in the note, one entry per bullet.
pub fn list(note: &str, heading: &str) -> Vec<String> {
    let lines: Vec<&str> = note.lines().collect();
    let Some((start, end)) = body(&lines, heading) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for l in &lines[start..end] {
        if let Some(t) = l.strip_prefix("- ").filter(|t| !t.trim().is_empty()) {
            out.push(t.trim().to_string());
        } else if l.starts_with(' ') && !l.trim().is_empty() {
            if let Some(last) = out.last_mut() {
                last.push('\n');
                last.push_str(l.trim());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# D\n\n## Captures\n*Fleeting thoughts*\n\n---\n\n## End of Day\n**Done:**\n";

    #[test]
    fn adds_at_the_end_of_the_section_and_keeps_every_line() {
        let one = insert(NOTE, "Captures", "- 0900 first");
        assert_eq!(one, "# D\n\n## Captures\n*Fleeting thoughts*\n- 0900 first\n\n---\n\n## End of Day\n**Done:**\n");
        let two = insert(&one, "Captures", "- 0905 second");
        assert!(two.contains("- 0900 first\n- 0905 second\n\n---"));
        assert!(crate::extract::preserves(NOTE, &two));
        assert_eq!(list(&two, "Captures"), ["0900 first", "0905 second"]);
    }

    #[test]
    fn typed_text_cannot_add_headings() {
        let b = bullet("0900", "  an idea\n\n## Tasks\n---").unwrap();
        assert_eq!(b, "- 0900 an idea\n    ## Tasks\n    ---");
        let n = insert(NOTE, "Captures", &b);
        assert_eq!(list(&n, "Captures"), ["0900 an idea\n## Tasks\n---"]);
        assert!(bullet("0900", " \n ").is_none());
    }

    #[test]
    fn handles_a_remark_on_the_heading_a_placeholder_and_a_missing_section() {
        assert!(insert("## Captures *(raw)*\n-\n## Next\n", "Captures", "- 1 x").contains("## Captures *(raw)*\n- 1 x\n## Next"));
        assert_eq!(insert("# D\n## Captured\n", "Captures", "- 1 x"), "# D\n## Captured\n\n## Captures\n- 1 x\n");
    }
}
