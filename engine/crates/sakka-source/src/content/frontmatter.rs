//! Reading and writing a post file's TOML front matter as typed settings.

use std::path::Path;

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};

use super::post_visibility::PostVisibility;

fn default_content_type() -> String {
    "post".to_string()
}

fn is_default_type(s: &str) -> bool {
    s == "post"
}

fn is_public(visibility: &PostVisibility) -> bool {
    *visibility == PostVisibility::Public
}

fn is_false(b: &bool) -> bool {
    !b
}

/// The settings at the top of a post file, between the two `---` lines.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Frontmatter {
    /// The post's title.
    pub title: String,
    /// The post's date as written in the file.
    pub date: String,
    /// Tag names, in the order written.
    #[serde(default)]
    pub tags: Vec<String>,
    /// A short description of the post.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Authored public credit. Independent of accounts and edit history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byline: Option<String>,
    /// A draft is not published.
    #[serde(default)]
    pub draft: bool,
    /// The file's `type` key; `post` when the file has none.
    #[serde(
        default = "default_content_type",
        rename = "type",
        skip_serializing_if = "is_default_type"
    )]
    pub content_type: String,
    /// Posts this post refers to, each as `space/category/slug`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    /// Slug of the series the post belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    /// The post's number within its series.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode: Option<u32>,
    /// When the post was moved to the trash, as RFC 3339 UTC; `None` outside the trash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
    /// When a scheduled post is published; until then it is treated as a draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish_at: Option<String>,
    /// Read leniently: an empty or unknown value is private.
    #[serde(
        default,
        deserialize_with = "PostVisibility::deserialize_stored",
        skip_serializing_if = "is_public"
    )]
    pub visibility: PostVisibility,
    /// Sticky posts come first in post lists.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sticky: bool,
    /// Wiki hierarchy: category of the parent page (within this space).
    /// NULL = top-level OR legacy frontmatter that predates the cross-category
    /// extension (in which case `parent_slug` is interpreted as same-category).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_category: Option<String>,
    /// Wiki hierarchy: slug of the parent page within parent_category (or the
    /// current row's category when parent_category is NULL — legacy compat).
    /// Reads from either `parent_slug =` or the legacy `parent =` key.
    #[serde(skip_serializing_if = "Option::is_none", alias = "parent")]
    pub parent_slug: Option<String>,
    /// Content license (e.g. "CC-BY-4.0"). None = use site default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Cover image filename from media library (for og:image background).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

impl Frontmatter {
    /// Serialize frontmatter + body into a `---\n...\n---\n\n{body}` string.
    pub fn serialize_with_body(&self, body: &str) -> Result<String, toml::ser::Error> {
        let fm_toml = toml::to_string_pretty(self)?;
        Ok(format!("---\n{}---\n\n{}", fm_toml, body))
    }
}

/// Split a post file into its front matter and its body. Fails when the file
/// has no front matter or the front matter is not valid TOML for [`Frontmatter`].
pub fn parse_frontmatter(raw: &str) -> Result<(Frontmatter, String)> {
    let (frontmatter_toml, body) = split_frontmatter(raw)?;
    let frontmatter: Frontmatter = toml::from_str(frontmatter_toml)?;
    Ok((frontmatter, body.to_string()))
}

/// [`parse_frontmatter`] for the post file at `path`, warning on stderr when
/// the file's visibility is not public, unlisted or private, since the post
/// is then treated as private.
pub fn parse_frontmatter_file(raw: &str, path: &Path) -> Result<(Frontmatter, String)> {
    let (frontmatter_toml, body) = split_frontmatter(raw)?;
    let frontmatter: Frontmatter = toml::from_str(frontmatter_toml)?;
    // Only a post that reads as private can hold an unrecognized value, so a
    // public post's frontmatter is still parsed once.
    if frontmatter.visibility == PostVisibility::Private
        && let Some(written) = unrecognized_visibility(frontmatter_toml)
    {
        eprintln!(
            "  warning: {}: visibility {written:?} is not public, unlisted or private; treating the post as private",
            path.display()
        );
    }
    Ok((frontmatter, body.to_string()))
}

/// The visibility the frontmatter names when it is none of the three values.
fn unrecognized_visibility(frontmatter_toml: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Written {
        visibility: Option<String>,
    }
    let written = toml::from_str::<Written>(frontmatter_toml)
        .ok()?
        .visibility?;
    PostVisibility::recognize(&written)
        .is_none()
        .then_some(written)
}

/// Split a post file into its TOML frontmatter and its body.
fn split_frontmatter(raw: &str) -> Result<(&str, &str)> {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with("---") {
        return Err(anyhow!("No frontmatter found (expected --- delimiter)"));
    }

    let after_first = &trimmed[3..];
    let after_first = after_first
        .strip_prefix("\r\n")
        .or_else(|| after_first.strip_prefix('\n'))
        .unwrap_or(after_first);

    let end = after_first
        .find("\n---")
        .ok_or_else(|| anyhow!("No closing --- delimiter found"))?;

    // Retain the complete line ending before the closing delimiter. Removing
    // only its LF leaves a bare CR, which is invalid in TOML.
    let frontmatter_str = &after_first[..=end];
    let mut body = &after_first[end + 4..];
    while let Some(rest) = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
    {
        body = rest;
    }

    Ok((frontmatter_str, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_line_endings_parse_without_changing_the_article_body() {
        for ending in ["\n", "\r\n"] {
            let body = format!("= Heading{ending}{ending}Article text{ending}");
            let raw = format!(
                "---{ending}title = \"Windows post\"{ending}date = \"2026-10-17\"{ending}summary = \"Summary\"{ending}---{ending}{ending}{body}"
            );
            let (frontmatter, actual_body) = parse_frontmatter(&raw).unwrap();
            assert_eq!(frontmatter.title, "Windows post");
            assert_eq!(actual_body, body);
        }
    }

    #[test]
    fn authored_byline_survives_read_and_write() {
        let raw =
            "---\ntitle = \"News\"\ndate = \"2026-10-12\"\nbyline = \"Shanghai Alice\"\n---\nBody";
        let (fm, body) = parse_frontmatter(raw).unwrap();
        let saved = fm.serialize_with_body(&body).unwrap();
        assert!(saved.contains("byline = \"Shanghai Alice\""));
        assert!(!saved.contains("email"));
    }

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
        assert!(
            body.starts_with("= Test Post"),
            "body should not have leading newlines: {:?}",
            &body[..20.min(body.len())]
        );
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
        assert!(fm.publish_at.is_none());
        assert_eq!(fm.visibility, PostVisibility::Public);
        assert!(!fm.sticky);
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
        assert!(
            body.starts_with("= Goku"),
            "body should not have leading newlines"
        );
    }

    #[test]
    fn test_roundtrip_no_blank_line_accumulation() {
        // Regression: each save was adding an extra blank line at the top
        let raw = "---\ntitle = \"RT\"\ndate = \"2026-01-01\"\n---\n\n= Hello\n\nWorld.";
        let (fm, body) = parse_frontmatter(raw).unwrap();
        assert_eq!(body, "= Hello\n\nWorld.");

        // Simulate serialize → re-parse cycle
        let serialized = format!(
            "---\ntitle = \"{}\"\ndate = \"{}\"\n---\n\n{}",
            fm.title, fm.date, body
        );
        let (_, body2) = parse_frontmatter(&serialized).unwrap();
        assert_eq!(body, body2, "body should be identical after round-trip");
    }

    #[test]
    fn test_multiple_blank_lines_after_frontmatter() {
        // Even if a file has extra blank lines, body should start clean
        let raw = "---\ntitle = \"X\"\ndate = \"2026-01-01\"\n---\n\n\n\n= Body";
        let (_, body) = parse_frontmatter(raw).unwrap();
        assert!(
            body.starts_with("= Body"),
            "should strip all leading newlines from body"
        );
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

    #[test]
    fn test_publish_at_round_trip() {
        let raw = r#"---
title = "Scheduled"
date = "2026-03-15"
publish_at = "2026-03-15T10:00:00Z"
---

Content"#;
        let (fm, body) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.publish_at.as_deref(), Some("2026-03-15T10:00:00Z"));

        let serialized = fm.serialize_with_body(&body).unwrap();
        assert!(
            serialized.contains("publish_at"),
            "publish_at should appear in TOML"
        );
        let (fm2, _) = parse_frontmatter(&serialized).unwrap();
        assert_eq!(fm2.publish_at, fm.publish_at);
    }

    #[test]
    fn test_visibility_unlisted() {
        let raw = r#"---
title = "Hidden"
date = "2026-01-01"
visibility = "unlisted"
---

Content"#;
        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.visibility, PostVisibility::Unlisted);
    }

    fn with_visibility(value: &str) -> String {
        format!("---\ntitle = \"T\"\ndate = \"2026-01-01\"\nvisibility = \"{value}\"\n---\nBody")
    }

    #[test]
    fn empty_or_unknown_visibility_reads_as_private() {
        for value in ["", "members", "privat", " public"] {
            let (fm, _) = parse_frontmatter(&with_visibility(value)).unwrap();
            assert_eq!(fm.visibility.as_str(), "private", "visibility {value:?}");
        }
    }

    #[test]
    fn visibility_is_read_regardless_of_case() {
        for (value, expected) in [
            ("Public", "public"),
            ("UNLISTED", "unlisted"),
            ("Private", "private"),
        ] {
            let (fm, _) = parse_frontmatter(&with_visibility(value)).unwrap();
            assert_eq!(fm.visibility.as_str(), expected, "visibility {value:?}");
        }
    }

    #[test]
    fn only_a_visibility_outside_the_three_values_is_reported() {
        for (value, reported) in [
            ("", true),
            ("members", true),
            ("Private", false),
            ("private", false),
        ] {
            let raw = with_visibility(value);
            let (frontmatter_toml, _) = split_frontmatter(&raw).unwrap();
            assert_eq!(
                unrecognized_visibility(frontmatter_toml).is_some(),
                reported,
                "{value:?}"
            );
            let (fm, _) = parse_frontmatter_file(&raw, Path::new("post.typ")).unwrap();
            assert_eq!(fm.visibility, PostVisibility::from_stored(value));
        }
        assert_eq!(
            unrecognized_visibility("title = \"T\"\ndate = \"2026-01-01\"\n"),
            None
        );
    }

    #[test]
    fn rewriting_a_post_stores_its_visibility_as_read() {
        let (fm, body) = parse_frontmatter(&with_visibility("")).unwrap();
        let saved = fm.serialize_with_body(&body).unwrap();
        assert!(saved.contains("visibility = \"private\""), "{saved}");
    }

    #[test]
    fn test_sticky_true() {
        let raw = r#"---
title = "Pinned"
date = "2026-01-01"
sticky = true
---

Content"#;
        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert!(fm.sticky);
    }

    #[test]
    fn test_defaults_not_serialized() {
        let fm = Frontmatter {
            title: "Test".to_string(),
            date: "2026-01-01".to_string(),
            tags: vec![],
            summary: None,
            draft: false,
            content_type: "post".to_string(),
            refs: vec![],
            series: None,
            episode: None,
            deleted_at: None,
            publish_at: None,
            visibility: PostVisibility::Public,
            sticky: false,
            parent_category: None,
            parent_slug: None,
            license: None,
            cover: None,
            byline: None,
        };
        let serialized = fm.serialize_with_body("Body").unwrap();
        assert!(
            !serialized.contains("publish_at"),
            "publish_at=None should not appear"
        );
        assert!(
            !serialized.contains("visibility"),
            "visibility=public should not appear"
        );
        assert!(
            !serialized.contains("sticky"),
            "sticky=false should not appear"
        );
        assert!(
            !serialized.contains("parent_slug"),
            "parent_slug=None should not appear"
        );
        assert!(
            !serialized.contains("parent_category"),
            "parent_category=None should not appear"
        );
        assert!(
            !serialized.contains("license"),
            "license=None should not appear"
        );
        assert!(
            !serialized.contains("cover"),
            "cover=None should not appear"
        );
    }

    #[test]
    fn test_parent_round_trip() {
        // Legacy `parent =` key is read via serde alias into parent_slug.
        // On serialization it is written as `parent_slug =` (canonical key).
        let raw = r#"---
title = "Child Page"
date = "2026-01-01"
parent = "overview"
---

Content"#;
        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.parent_slug.as_deref(), Some("overview"));

        let serialized = fm.serialize_with_body("Content").unwrap();
        assert!(
            serialized.contains("parent_slug"),
            "parent_slug should appear in TOML after rename"
        );
        let (fm2, _) = parse_frontmatter(&serialized).unwrap();
        assert_eq!(fm2.parent_slug, fm.parent_slug);
    }

    #[test]
    fn test_non_defaults_serialized() {
        let fm = Frontmatter {
            title: "Test".to_string(),
            date: "2026-01-01".to_string(),
            tags: vec![],
            summary: None,
            draft: false,
            content_type: "post".to_string(),
            refs: vec![],
            series: None,
            episode: None,
            deleted_at: None,
            publish_at: Some("2026-06-01T12:00:00Z".to_string()),
            visibility: PostVisibility::Unlisted,
            sticky: true,
            parent_category: None,
            parent_slug: None,
            license: None,
            cover: None,
            byline: None,
        };
        let serialized = fm.serialize_with_body("Body").unwrap();
        assert!(
            serialized.contains("publish_at"),
            "publish_at should appear"
        );
        assert!(
            serialized.contains("visibility"),
            "visibility should appear"
        );
        assert!(serialized.contains("sticky"), "sticky should appear");
    }

    #[test]
    fn test_cover_round_trip() {
        let raw = r#"---
title = "With Cover"
date = "2026-01-01"
cover = "hero.jpg"
---

Content"#;
        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert_eq!(fm.cover.as_deref(), Some("hero.jpg"));

        let serialized = fm.serialize_with_body("Content").unwrap();
        assert!(serialized.contains("cover"), "cover should appear in TOML");
        let (fm2, _) = parse_frontmatter(&serialized).unwrap();
        assert_eq!(fm2.cover, fm.cover);
    }

    #[test]
    fn test_cover_defaults_to_none() {
        let raw = "---\ntitle = \"Basic\"\ndate = \"2026-01-01\"\n---\nContent";
        let (fm, _) = parse_frontmatter(raw).unwrap();
        assert!(fm.cover.is_none());
    }

    #[test]
    fn test_parent_category_and_slug_round_trip() {
        let raw = r#"---
title = "Sessions"
date = "2026-05-23"
parent_category = "reference"
parent_slug = "api"
---

Body here.
"#;
        let (fm, _body) = parse_frontmatter(raw).expect("parse");
        assert_eq!(fm.parent_category.as_deref(), Some("reference"));
        assert_eq!(fm.parent_slug.as_deref(), Some("api"));

        let serialized = fm.serialize_with_body("Body here.").expect("serialize");
        assert!(serialized.contains("parent_category = \"reference\""));
        assert!(serialized.contains("parent_slug = \"api\""));
    }

    #[test]
    fn test_legacy_parent_alias() {
        // Backward compat: files written before parent categories existed used
        // `parent = "..."` for the slug, with no category (parent assumed same
        // category). Serde alias
        // lets us still read those.
        let raw = r#"---
title = "Old Style"
date = "2026-04-01"
parent = "overview"
---

Body.
"#;
        let (fm, _body) = parse_frontmatter(raw).expect("parse");
        assert_eq!(fm.parent_slug.as_deref(), Some("overview"));
        assert_eq!(fm.parent_category, None); // legacy didn't carry category
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn parse_frontmatter_never_panics(s in "\\PC*") {
                let _ = parse_frontmatter(&s);
            }

            #[test]
            fn valid_frontmatter_roundtrips(title in "[a-zA-Z0-9 ]{1,30}", body in "[a-zA-Z0-9 \n]{0,100}") {
                let raw = format!("---\ntitle = \"{}\"\ndate = \"2026-01-01\"\n---\n{}", title, body);
                let result = parse_frontmatter(&raw);
                prop_assert!(result.is_ok(), "parse failed: {:?}", result.err());
                let (fm, _) = result.unwrap();
                prop_assert_eq!(fm.title, title);
            }

            #[test]
            fn no_delimiters_returns_error(s in "[a-zA-Z0-9 ]{0,100}") {
                // Input without --- should always fail
                prop_assert!(parse_frontmatter(&s).is_err());
            }
        }
    }
}
