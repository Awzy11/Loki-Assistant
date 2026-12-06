//! Note edits done by code, not by a model retyping text. A small local model that rewrites a
//! whole note to change two lines drops sections, Loki Activity lines and template scaffolding
//! (routine scorecard 2026-12-06). These functions change exactly one thing and leave every other
//! byte alone, so the model only has to say *what* goes *where*.

/// The `## Heading` lines of a note, in order, as (level, title, line index).
fn headings(lines: &[&str]) -> Vec<(usize, String, usize)> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for (i, l) in lines.iter().enumerate() {
        if l.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let level = l.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && l[level..].starts_with(' ') {
            out.push((level, l[level..].trim().to_string(), i));
        }
    }
    out
}

/// Loose match for a heading title: case and surrounding markup ignored, and a title that starts
/// with the wanted text counts ("Weather" matches "Weather — Springfield, VA (Sat Dec 5)").
fn title_matches(have: &str, want: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches(|c: char| c == '*' || c == '_').trim().to_lowercase();
    let (h, w) = (norm(have), norm(want));
    !w.is_empty() && (h == w || h.starts_with(&w))
}

/// Finds a heading by title, or by a `Parent::Child` path. Returns the line range of its body:
/// from the line after the heading to the next heading of the same or higher level.
fn section_range(lines: &[&str], heading: &str) -> Result<(usize, usize), String> {
    let hs = headings(lines);
    let parts: Vec<&str> = heading.split("::").map(|p| p.trim().trim_start_matches('#').trim()).collect();
    let mut lo = 0usize;
    let mut hi = lines.len();
    let mut found: Option<(usize, usize)> = None; // (index into hs, level)
    for part in &parts {
        let matches: Vec<usize> = hs
            .iter()
            .enumerate()
            .filter(|(_, (_, t, i))| *i >= lo && *i < hi && title_matches(t, part))
            .map(|(k, _)| k)
            .collect();
        // Prefer an exact title over a prefix match when both exist.
        let exact: Vec<usize> = matches.iter().copied().filter(|k| hs[*k].1.trim().eq_ignore_ascii_case(part.trim())).collect();
        let pick = if exact.len() == 1 { exact } else { matches };
        match pick.len() {
            0 => {
                let have: Vec<String> = hs.iter().map(|(l, t, _)| format!("{} {t}", "#".repeat(*l))).collect();
                return Err(format!("no heading \"{part}\" in this note. Headings are: {}", have.join(" | ")));
            }
            1 => {}
            n => return Err(format!("{n} headings match \"{part}\"; use Parent::Child to pick one")),
        }
        let k = pick[0];
        let (level, _, line) = hs[k].clone();
        let end = hs.iter().skip(k + 1).find(|(l, _, _)| *l <= level).map(|(_, _, i)| *i).unwrap_or(lines.len());
        lo = line + 1;
        hi = end.min(hi);
        found = Some((k, level));
    }
    let _ = found.ok_or("empty heading")?;
    Ok((lo, hi))
}

/// How `set_section` changes the body under a heading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SectionMode {
    Replace,
    Append,
    Prepend,
}

impl SectionMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "append" | "add" | "end" => Self::Append,
            "prepend" | "start" | "top" => Self::Prepend,
            _ => Self::Replace,
        }
    }
}

/// Replaces (or adds to) the body under one heading. Sub-headings inside the section are kept
/// unless mode is Replace and the heading is a leaf; Replace never touches the next section,
/// and a trailing `---` divider before the next section is preserved.
pub fn set_section(md: &str, heading: &str, body: &str, mode: SectionMode) -> Result<String, String> {
    let lines: Vec<&str> = md.lines().collect();
    let (start, end) = section_range(&lines, heading)?;
    // Keep a closing `---` divider (and the blank lines around it) with the next section.
    let mut body_end = end;
    while body_end > start && lines[body_end - 1].trim().is_empty() {
        body_end -= 1;
    }
    let keeps_rule = body_end > start && lines[body_end - 1].trim() == "---";
    if keeps_rule {
        body_end -= 1;
        while body_end > start && lines[body_end - 1].trim().is_empty() {
            body_end -= 1;
        }
    }
    // A body may carry its own sub-headings, but never a heading at or above this one's level
    // (that would write into the next section's place).
    let level = lines[start - 1].chars().take_while(|c| *c == '#').count();
    let body_lines: Vec<&str> = body.lines().collect();
    if let Some((l, t, _)) = headings(&body_lines).into_iter().find(|(l, _, _)| *l <= level) {
        return Err(format!("the text includes the heading \"{} {t}\", which belongs outside this section; write each section separately", "#".repeat(l)));
    }
    let body_has_subs = !headings(&body_lines).is_empty();
    // Sub-headings stay: Replace only swaps the text before the first sub-heading — unless the
    // new body brings its own sub-headings, in which case it replaces the whole section.
    let sub = if body_has_subs && mode == SectionMode::Replace { None } else { headings(&lines[start..body_end]).first().map(|(_, _, i)| start + i) };
    let own_end = sub.unwrap_or(body_end);
    let mut own_text_end = own_end;
    while own_text_end > start && lines[own_text_end - 1].trim().is_empty() {
        own_text_end -= 1;
    }
    let new_body: Vec<&str> = body.trim_matches('\n').lines().collect();
    let existing = &lines[start..own_text_end];
    let existing_trimmed: Vec<&str> = {
        let mut s = 0;
        while s < existing.len() && existing[s].trim().is_empty() {
            s += 1;
        }
        existing[s..].to_vec()
    };
    let merged: Vec<&str> = match mode {
        SectionMode::Replace => new_body.clone(),
        SectionMode::Append => existing_trimmed.iter().copied().chain(new_body.iter().copied()).collect(),
        SectionMode::Prepend => new_body.iter().copied().chain(existing_trimmed.iter().copied()).collect(),
    };
    let mut out: Vec<String> = lines[..start].iter().map(|s| s.to_string()).collect();
    out.extend(merged.iter().map(|s| s.to_string()));
    // Everything after the section's own text (blank lines, sub-headings, a `---` divider) stays.
    let tail = &lines[own_text_end..end];
    if !merged.is_empty() && tail.first().is_some_and(|l| !l.trim().is_empty()) {
        out.push(String::new());
    }
    out.extend(tail.iter().map(|s| s.to_string()));
    if end < lines.len() && out.last().is_some_and(|l| !l.trim().is_empty()) {
        out.push(String::new());
    }
    out.extend(lines[end..].iter().map(|s| s.to_string()));
    let mut s = out.join("\n");
    if md.ends_with('\n') {
        s.push('\n');
    }
    Ok(s)
}

/// Sets one field. A YAML frontmatter key (`weight_lbs`) is set in the frontmatter block (a
/// missing key is added at its end); otherwise an inline `**Label:** value` field in the body is
/// filled, keeping everything after it on the line that follows a `·` separator.
/// Scalars only: lists are refused (they need a full rewrite).
pub fn set_field(md: &str, field: &str, value: &str) -> Result<String, String> {
    let field = field.trim().trim_end_matches(':').trim_matches('*').trim();
    if field.is_empty() {
        return Err("field is empty".into());
    }
    if value.contains('\n') {
        return Err("value must be one line; to change a whole block use set_section".into());
    }
    let ends_nl = md.ends_with('\n');
    let mut lines: Vec<String> = md.lines().map(|s| s.to_string()).collect();
    // Frontmatter key.
    if lines.first().is_some_and(|l| l.trim() == "---") {
        if let Some(close) = lines.iter().skip(1).position(|l| l.trim() == "---").map(|p| p + 1) {
            let is_key = |l: &str| l.split_once(':').is_some_and(|(k, _)| k.trim() == field && !l.starts_with(' '));
            if let Some(i) = (1..close).find(|i| is_key(&lines[*i])) {
                if lines.get(i + 1).is_some_and(|n| n.trim_start().starts_with("- ")) {
                    return Err(format!("{field} is a list; lists need a full note rewrite"));
                }
                lines[i] = if value.is_empty() { format!("{field}:") } else { format!("{field}: {value}") };
                return Ok(finish(lines, ends_nl));
            }
            // Not in the frontmatter: is it a body field? If not, add it to the frontmatter.
            let label = format!("**{field}:**");
            if !lines.iter().any(|l| l.to_lowercase().contains(&label.to_lowercase())) {
                lines.insert(close, if value.is_empty() { format!("{field}:") } else { format!("{field}: {value}") });
                return Ok(finish(lines, ends_nl));
            }
        }
    }
    // Inline body field: **Label:** value (· **Next:** …)
    let label_lc = format!("**{}:**", field.to_lowercase());
    let hits: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.to_lowercase().contains(&label_lc)).map(|(i, _)| i).collect();
    match hits.len() {
        0 => Err(format!("no frontmatter key or **{field}:** field in this note")),
        1 => {
            let i = hits[0];
            let line = lines[i].clone();
            let at = line.to_lowercase().find(&label_lc).unwrap();
            let after = at + label_lc.len();
            let rest = &line[after..];
            // Keep later fields on the same line (separated by " · ").
            let tail = rest.find('·').map(|p| {
                let ws = rest[..p].len() - rest[..p].trim_end().len();
                &rest[p - ws..]
            }).unwrap_or("");
            lines[i] = format!("{}{}{}{}", &line[..after], if value.is_empty() { "" } else { " " }, value, tail);
            Ok(finish(lines, ends_nl))
        }
        n => Err(format!("**{field}:** appears {n} times in this note; use set_section on its heading instead")),
    }
}

fn finish(lines: Vec<String>, ends_nl: bool) -> String {
    let mut s = lines.join("\n");
    if ends_nl {
        s.push('\n');
    }
    s
}

/// The note's content between `## Loki Activity` and the next `## ` heading, if any — used to
/// refuse whole-note rewrites that would drop it.
pub fn activity_lines(md: &str) -> usize {
    let lines: Vec<&str> = md.lines().collect();
    section_range(&lines, "Loki Activity").map(|(a, b)| lines[a..b].iter().filter(|l| l.trim_start().starts_with("- ")).count()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\nweight_lbs:\nsleep_h:\ntags:\n  - daily\n---\n\n# 2026-12-05\n**Morning Weight:** ___ lbs  ·  **Waist:** ___ in\n\n## Weather — Springfield, VA (Sat Dec 5)\nOld forecast.\n\n---\n\n## Stoic Forecast\n*hint*\n**Gratitude:** \n**Feeling:** \n\n## Tasks\n### School\n- [ ] a\n### Home\n- [ ] b\n\n## Loki Activity\n- 09:00 wrote x\n";

    #[test]
    fn replaces_one_section_and_keeps_divider() {
        let out = set_section(NOTE, "Weather", "Clear, 40–55°F.", SectionMode::Replace).unwrap();
        assert!(out.contains("## Weather — Springfield, VA (Sat Dec 5)\nClear, 40–55°F.\n\n---\n\n## Stoic Forecast"));
        assert!(!out.contains("Old forecast"));
        assert!(out.contains("- 09:00 wrote x"));
    }

    #[test]
    fn nested_path_and_append() {
        let out = set_section(NOTE, "Tasks::Home", "- [ ] c", SectionMode::Append).unwrap();
        assert!(out.contains("### Home\n- [ ] b\n- [ ] c\n\n## Loki Activity"));
        assert!(out.contains("### School\n- [ ] a\n"));
    }

    #[test]
    fn replace_keeps_subheadings() {
        let out = set_section(NOTE, "Tasks", "Pick two.", SectionMode::Replace).unwrap();
        assert!(out.contains("## Tasks\nPick two.\n\n### School\n- [ ] a"));
    }

    #[test]
    fn structured_body_replaces_whole_section_and_foreign_headings_are_refused() {
        let out = set_section(NOTE, "Tasks", "### School\n- [ ] z", SectionMode::Replace).unwrap();
        assert!(out.contains("## Tasks\n### School\n- [ ] z\n\n## Loki Activity"));
        assert!(!out.contains("### Home"));
        assert!(set_section(NOTE, "Tasks", "- a\n## Captures\nx", SectionMode::Replace).unwrap_err().contains("Captures"));
    }

    #[test]
    fn unknown_heading_lists_headings() {
        let e = set_section(NOTE, "Focus Windows", "x", SectionMode::Replace).unwrap_err();
        assert!(e.contains("## Stoic Forecast"));
    }

    #[test]
    fn frontmatter_and_inline_fields() {
        let out = set_field(NOTE, "weight_lbs", "214.2").unwrap();
        assert!(out.contains("weight_lbs: 214.2\nsleep_h:\n"));
        let out = set_field(&out, "Feeling", "steady").unwrap();
        assert!(out.contains("**Feeling:** steady\n"));
        let out = set_field(&out, "Morning Weight", "214.2 lbs").unwrap();
        assert!(out.contains("**Morning Weight:** 214.2 lbs  ·  **Waist:** ___ in"));
        assert!(set_field(NOTE, "tags", "x").unwrap_err().contains("list"));
        let added = set_field(NOTE, "mits_done", "2").unwrap();
        assert!(added.contains("  - daily\nmits_done: 2\n---"));
    }

    #[test]
    fn counts_activity() {
        assert_eq!(activity_lines(NOTE), 1);
    }
}
