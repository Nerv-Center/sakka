/// Extract a context snippet around a `[[target_slug]]` (or `[[target_slug|...]]`)
/// reference in source text. Returns at most `radius` chars on each side. Adds
/// `…` ellipsis when truncated. Collapses whitespace. Returns None when the
/// target slug isn't found.
pub fn extract_context_snippet(source: &str, target_slug: &str, radius: usize) -> Option<String> {
    let pattern = format!("[[{target_slug}");
    let pos = source.find(&pattern)?;

    // Ensure what follows the slug is either `]]` or `|...]]` (not just a prefix match).
    // This prevents searching "rust" from matching `[[rust-syntax]]`.
    let rest = &source[pos + pattern.len()..];
    let link_end = if rest.starts_with("]]") {
        pos + pattern.len() + 2
    } else if rest.starts_with('|') {
        let close = rest.find("]]")?;
        pos + pattern.len() + close + 2
    } else {
        return None;
    };

    // Clamp start/end to valid char boundaries to avoid slicing in the middle
    // of a multi-byte UTF-8 sequence.
    let raw_start = pos.saturating_sub(radius);
    let raw_end = (link_end + radius).min(source.len());

    let snippet_start = floor_char_boundary(source, raw_start);
    let snippet_end = ceil_char_boundary(source, raw_end);

    let mut s = source[snippet_start..snippet_end].to_string();
    if snippet_start > 0 {
        s = format!("…{s}");
    }
    if snippet_end < source.len() {
        s = format!("{s}…");
    }

    // Collapse all whitespace (newlines, tabs, multiple spaces) to single spaces.
    Some(s.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Return the largest byte index ≤ `pos` that lies on a char boundary.
fn floor_char_boundary(s: &str, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    // Walk backwards until we land on a char boundary.
    let mut i = pos;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Return the smallest byte index ≥ `pos` that lies on a char boundary.
fn ceil_char_boundary(s: &str, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let mut i = pos;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_snippet() {
        let source = "Some leading text [[rust]] and trailing content here.";
        // Use a large radius so we capture context on both sides
        let result = extract_context_snippet(source, "rust", 20);
        assert!(result.is_some());
        let s = result.unwrap();
        assert!(
            s.contains("[[rust]]"),
            "snippet should contain the wikilink: {s}"
        );
        assert!(
            s.contains("text"),
            "should include some leading context: {s}"
        );
        assert!(
            s.contains("trailing"),
            "should include some trailing context: {s}"
        );
    }

    #[test]
    fn snippet_with_custom_display_text() {
        let source = "Before [[slug|Custom Display]] after";
        let result = extract_context_snippet(source, "slug", 80);
        assert!(result.is_some());
        let s = result.unwrap();
        assert!(
            s.contains("[[slug|Custom Display]]"),
            "should find wikilink with display text: {s}"
        );
    }

    #[test]
    fn missing_target_returns_none() {
        let source = "This text has no relevant wikilinks.";
        assert!(extract_context_snippet(source, "nonexistent", 80).is_none());
    }

    #[test]
    fn snippet_at_start_of_source_no_leading_ellipsis() {
        let source = "[[slug]] is the first thing.";
        let result = extract_context_snippet(source, "slug", 80);
        assert!(result.is_some());
        let s = result.unwrap();
        assert!(
            !s.starts_with('…'),
            "no leading ellipsis when at start: {s}"
        );
    }

    #[test]
    fn snippet_at_end_of_source_no_trailing_ellipsis() {
        let source = "Some content then [[slug]]";
        let result = extract_context_snippet(source, "slug", 80);
        assert!(result.is_some());
        let s = result.unwrap();
        assert!(!s.ends_with('…'), "no trailing ellipsis when at end: {s}");
    }

    #[test]
    fn snippet_collapses_whitespace() {
        let source = "First line\n\nSecond line\n[[slug]]\n\nThird line";
        let result = extract_context_snippet(source, "slug", 20);
        assert!(result.is_some());
        let s = result.unwrap();
        // Should not contain newlines, consecutive spaces normalised
        assert!(!s.contains('\n'), "newlines should be collapsed: {s}");
        assert!(!s.contains("  "), "double spaces should be collapsed: {s}");
    }

    #[test]
    fn prefix_only_match_is_rejected() {
        // Searching for "rust" should NOT match [[rust-syntax]]
        let source = "See [[rust-syntax]] for details.";
        assert!(
            extract_context_snippet(source, "rust", 80).is_none(),
            "prefix-only match should return None"
        );
    }

    #[test]
    fn utf8_boundaries_do_not_panic() {
        // source contains multi-byte chars near the wikilink
        let source = "… émoji content [[slug]] suffix with café";
        let result = extract_context_snippet(source, "slug", 5);
        // Just ensure it doesn't panic and returns something
        assert!(result.is_some());
    }

    #[test]
    fn exact_radius_truncation_adds_ellipsis() {
        // With a tiny radius the snippet is truncated on both sides
        let source = "aaaaaaaaaaaaaaaaaaa [[slug]] bbbbbbbbbbbbbbbbbbb";
        let result = extract_context_snippet(source, "slug", 3);
        assert!(result.is_some());
        let s = result.unwrap();
        // Both sides should be truncated
        assert!(s.starts_with('…'), "should have leading ellipsis: {s}");
        assert!(s.ends_with('…'), "should have trailing ellipsis: {s}");
    }
}
