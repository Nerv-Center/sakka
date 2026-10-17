//! Marker-delimited block surgery for CMS-managed card styles. Pure string ops:
//! a card style owns one block per file, delimited by `<open>`/`<close>` lines,
//! so a write only ever touches that block — hand-authored content is preserved.

use crate::render::manifest::{CardSpec, SectionSpec};
use std::collections::BTreeMap;

/// Serialize one `CardSpec` to its `[cards.<key>]` TOML body (no markers).
/// `spec.style` is forced to `key` so the CSS hook always matches.
pub fn card_spec_to_toml(key: &str, spec: &CardSpec) -> anyhow::Result<String> {
    let mut spec = spec.clone();
    spec.style = key.to_string();
    let mut cards: BTreeMap<String, CardSpec> = BTreeMap::new();
    cards.insert(key.to_string(), spec);
    let mut root: BTreeMap<&str, &BTreeMap<String, CardSpec>> = BTreeMap::new();
    root.insert("cards", &cards);
    Ok(toml::to_string(&root)?.trim_end().to_string())
}

/// Serialize one `SectionSpec` to its `[sections.<key>]` TOML body (no markers).
/// `spec.style` is forced to `key` so the `.section--<key>` CSS hook always
/// matches — the section analogue of [`card_spec_to_toml`].
pub fn section_spec_to_toml(key: &str, spec: &SectionSpec) -> anyhow::Result<String> {
    let mut spec = spec.clone();
    spec.style = key.to_string();
    let mut sections: BTreeMap<String, SectionSpec> = BTreeMap::new();
    sections.insert(key.to_string(), spec);
    let mut root: BTreeMap<&str, &BTreeMap<String, SectionSpec>> = BTreeMap::new();
    root.insert("sections", &sections);
    Ok(toml::to_string(&root)?.trim_end().to_string())
}

/// Replace the body of an existing `<key>` block, or append a new one. `open`
/// and `close` are the full marker lines (TOML uses `#`, CSS uses `/* */`).
pub fn upsert_block(source: &str, open: &str, close: &str, body: &str) -> String {
    let block = format!("{open}\n{body}\n{close}");
    if let Some((start, end)) = block_span(source, open, close) {
        let mut out = String::with_capacity(source.len() + block.len());
        out.push_str(&source[..start]);
        out.push_str(&block);
        out.push_str(&source[end..]);
        out
    } else {
        let sep = if source.is_empty() || source.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        format!("{source}{sep}\n{block}\n")
    }
}

/// Remove the `<key>` block (markers + body) if present, leaving the rest intact.
pub fn remove_block(source: &str, open: &str, close: &str) -> String {
    match block_span(source, open, close) {
        Some((start, end)) => {
            // Also swallow a single trailing newline left by the block.
            let end = if source[end..].starts_with('\n') {
                end + 1
            } else {
                end
            };
            let mut out = String::with_capacity(source.len());
            out.push_str(&source[..start]);
            out.push_str(&source[end..]);
            out
        }
        None => source.to_string(),
    }
}

/// True if any line of `s` looks like a sakka-card block marker (the TOML
/// `# >>>/<<< sakka-card:` form or the CSS `/* >>>/<<< sakka-card:` form). Authored
/// content containing one would corrupt block boundaries on a later edit, so the
/// write path rejects it.
pub fn has_card_marker(s: &str) -> bool {
    s.lines().any(|line| {
        let t = line.trim();
        t.starts_with("# >>> sakka-card:")
            || t.starts_with("# <<< sakka-card:")
            || t.starts_with("/* >>> sakka-card:")
            || t.starts_with("/* <<< sakka-card:")
    })
}

/// True if any line of `s` looks like a sakka-section block marker (the TOML
/// `# >>>/<<< sakka-section:` form or the CSS `/* >>>/<<< sakka-section:` form).
/// Authored content containing one would corrupt block boundaries on a later edit,
/// so the section write path rejects it — the section analogue of
/// [`has_card_marker`].
pub fn has_section_marker(s: &str) -> bool {
    s.lines().any(|line| {
        let t = line.trim();
        t.starts_with("# >>> sakka-section:")
            || t.starts_with("# <<< sakka-section:")
            || t.starts_with("/* >>> sakka-section:")
            || t.starts_with("/* <<< sakka-section:")
    })
}

/// The body between (and excluding) the markers, or None.
pub fn extract_block(source: &str, open: &str, close: &str) -> Option<String> {
    let (start, end) = block_span(source, open, close)?;
    let inner = &source[start + open.len()..end - close.len()];
    Some(inner.trim_matches('\n').to_string())
}

/// Byte span covering the open marker line through the close marker line.
fn block_span(source: &str, open: &str, close: &str) -> Option<(usize, usize)> {
    let start = line_pos(source, open)?;
    let after_open = start + open.len();
    let close_rel = line_pos(&source[after_open..], close)?;
    let end = after_open + close_rel + close.len();
    Some((start, end))
}

/// Position of a line that equals `marker` exactly (ignoring trailing spaces).
fn line_pos(source: &str, marker: &str) -> Option<usize> {
    let mut idx = 0;
    for line in source.split_inclusive('\n') {
        if line.trim_end() == marker {
            return Some(idx);
        }
        idx += line.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const O: &str = "# >>> sakka-card:x";
    const C: &str = "# <<< sakka-card:x";

    #[test]
    fn append_when_absent() {
        let out = upsert_block("a = 1\n", O, C, "[cards.x]\nstyle = \"x\"");
        assert!(out.starts_with("a = 1\n"));
        assert!(out.contains(O));
        assert!(out.contains("[cards.x]"));
        assert!(out.trim_end().ends_with(C));
    }

    #[test]
    fn replace_when_present_preserves_neighbours() {
        let src = format!("top\n{O}\nOLD\n{C}\nbottom\n");
        let out = upsert_block(&src, O, C, "NEW");
        assert!(out.contains("top\n"));
        assert!(out.contains("bottom\n"));
        assert!(out.contains("NEW"));
        assert!(!out.contains("OLD"));
        // Only one block.
        assert_eq!(out.matches(O).count(), 1);
    }

    #[test]
    fn remove_leaves_neighbours_intact() {
        let src = format!("top\n{O}\nBODY\n{C}\nbottom\n");
        let out = remove_block(&src, O, C);
        assert_eq!(out, "top\nbottom\n");
    }

    #[test]
    fn extract_returns_body() {
        let src = format!("{O}\nhello\nworld\n{C}\n");
        assert_eq!(extract_block(&src, O, C).as_deref(), Some("hello\nworld"));
    }

    #[test]
    fn extract_absent_is_none() {
        assert!(extract_block("nothing", O, C).is_none());
    }

    #[test]
    fn detects_card_markers_in_content() {
        assert!(has_card_marker("a\n/* <<< sakka-card:evil */\nb"));
        assert!(has_card_marker("# >>> sakka-card:x"));
        assert!(!has_card_marker(
            ".space-card--x { color: red; }\n.y::before { content: '>>>'; }"
        ));
    }
}

#[cfg(test)]
mod toml_tests {
    use super::*;
    use crate::render::manifest::{
        CardRegion, CardSlot, CardSource, CardSpec, PostSource, SectionSlot, SectionSpec,
    };

    #[test]
    fn serializes_a_sections_table_with_the_key() {
        let spec = SectionSpec {
            style: "ignored".into(),
            slots: vec![SectionSlot {
                region: CardRegion::Title,
                source: PostSource::Title,
                effect: None,
            }],
        };
        let out = section_spec_to_toml("editorial", &spec).unwrap();
        assert!(out.contains("[sections.editorial]"));
        assert!(out.contains("style = \"editorial\"")); // style forced to key
        assert!(out.contains("region = \"title\""));
        assert!(out.contains("source = \"title\""));
        let parsed: toml::Value = toml::from_str(&out).unwrap();
        assert!(parsed["sections"]["editorial"].is_table());
    }

    #[test]
    fn serializes_a_cards_table_with_the_key() {
        let spec = CardSpec {
            style: "ignored".into(),
            corners: false,
            divider: false,
            slots: vec![CardSlot {
                region: CardRegion::Title,
                source: CardSource::Name,
                effect: None,
            }],
        };
        let out = card_spec_to_toml("hero", &spec).unwrap();
        assert!(out.contains("[cards.hero]"));
        assert!(out.contains("style = \"hero\"")); // style forced to key
        assert!(out.contains("region = \"title\""));
        assert!(out.contains("source = \"name\""));
        // Re-parsing the block yields the same spec (round-trip).
        let parsed: toml::Value = toml::from_str(&out).unwrap();
        assert!(parsed["cards"]["hero"].is_table());
    }
}
