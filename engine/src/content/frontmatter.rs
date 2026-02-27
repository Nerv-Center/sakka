use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

fn default_content_type() -> String {
    "post".to_string()
}

fn is_default_type(s: &str) -> bool {
    s == "post"
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Frontmatter {
    pub title: String,
    pub date: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(
        default = "default_content_type",
        rename = "type",
        skip_serializing_if = "is_default_type"
    )]
    pub content_type: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

pub fn parse_frontmatter(raw: &str) -> Result<(Frontmatter, String)> {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with("---") {
        return Err(anyhow!("No frontmatter found (expected --- delimiter)"));
    }

    let after_first = &trimmed[3..];
    let after_first = after_first.strip_prefix('\n').unwrap_or(after_first);

    let end = after_first
        .find("\n---")
        .ok_or_else(|| anyhow!("No closing --- delimiter found"))?;

    let frontmatter_str = &after_first[..end];
    let body = &after_first[end + 4..];
    let body = body.trim_start_matches('\n');

    let frontmatter: Frontmatter = toml::from_str(frontmatter_str)?;
    Ok((frontmatter, body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_frontmatter() {
        let raw = r#"---
title = "Test Post"
date = "2026-02-15"
tags = ["rust", "blog"]
summary = "A test post"
---

= Test Post

Hello world!"#;

        let (fm, body) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.title, "Test Post");
        assert_eq!(fm.date, "2026-02-15");
        assert_eq!(fm.tags, vec!["rust", "blog"]);
        assert_eq!(fm.summary.as_deref(), Some("A test post"));
        assert!(!fm.draft);
        assert!(body.starts_with("= Test Post"), "body should not have leading newlines: {:?}", &body[..20.min(body.len())]);
    }

    #[test]
    fn test_no_frontmatter() {
        let raw = "= Just Content\n\nNo frontmatter here.";
        assert!(parse_frontmatter(raw).is_err());
    }

    #[test]
    fn test_draft_default() {
        let raw = "---\ntitle = \"Draft\"\ndate = \"2026-01-01\"\n---\nContent";
        let (fm, body) = parse_frontmatter(raw).unwrap();
        assert!(!fm.draft);
        assert!(fm.tags.is_empty());
        assert_eq!(body, "Content");
    }

    #[test]
    fn test_new_fields_default() {
        let raw = "---\ntitle = \"Basic\"\ndate = \"2026-01-01\"\n---\nContent";
        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.content_type, "post");
        assert!(fm.refs.is_empty());
        assert!(fm.series.is_none());
        assert!(fm.episode.is_none());
    }

    #[test]
    fn test_page_type_with_refs() {
        let raw = r#"---
title = "Goku"
date = "2026-02-20"
type = "page"
refs = ["episodes/ep-001", "episodes/ep-002"]
---

= Goku

Character page."#;

        let (fm, body) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.content_type, "page");
        assert_eq!(fm.refs, vec!["episodes/ep-001", "episodes/ep-002"]);
        assert!(body.starts_with("= Goku"), "body should not have leading newlines");
    }

    #[test]
    fn test_roundtrip_no_blank_line_accumulation() {
        // Regression: each save was adding an extra blank line at the top
        let raw = "---\ntitle = \"RT\"\ndate = \"2026-01-01\"\n---\n\n= Hello\n\nWorld.";
        let (fm, body) = parse_frontmatter(raw).unwrap();
        assert_eq!(body, "= Hello\n\nWorld.");

        // Simulate serialize → re-parse cycle
        let serialized = format!("---\ntitle = \"{}\"\ndate = \"{}\"\n---\n\n{}", fm.title, fm.date, body);
        let (_, body2) = parse_frontmatter(&serialized).unwrap();
        assert_eq!(body, body2, "body should be identical after round-trip");
    }

    #[test]
    fn test_multiple_blank_lines_after_frontmatter() {
        // Even if a file has extra blank lines, body should start clean
        let raw = "---\ntitle = \"X\"\ndate = \"2026-01-01\"\n---\n\n\n\n= Body";
        let (_, body) = parse_frontmatter(raw).unwrap();
        assert!(body.starts_with("= Body"), "should strip all leading newlines from body");
    }

    #[test]
    fn test_series_and_episode() {
        let raw = r#"---
title = "Episode 1: Raditz"
date = "2026-02-20"
tags = ["dbz", "saiyan"]
series = "dbz-saga"
episode = 1
refs = ["characters/goku"]
---

Content."#;

        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.series.as_deref(), Some("dbz-saga"));
        assert_eq!(fm.episode, Some(1));
        assert_eq!(fm.refs, vec!["characters/goku"]);
        assert_eq!(fm.content_type, "post");
    }
}
