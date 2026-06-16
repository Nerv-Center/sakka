//! Marker-delimited block surgery for CMS-managed card styles. Pure string ops:
//! a card style owns one block per file, delimited by `<open>`/`<close>` lines,
//! so a write only ever touches that block — hand-authored content is preserved.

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
        let sep = if source.is_empty() || source.ends_with('\n') { "" } else { "\n" };
        format!("{source}{sep}\n{block}\n")
    }
}

/// Remove the `<key>` block (markers + body) if present, leaving the rest intact.
pub fn remove_block(source: &str, open: &str, close: &str) -> String {
    match block_span(source, open, close) {
        Some((start, end)) => {
            // Also swallow a single trailing newline left by the block.
            let end = if source[end..].starts_with('\n') { end + 1 } else { end };
            let mut out = String::with_capacity(source.len());
            out.push_str(&source[..start]);
            out.push_str(&source[end..]);
            out
        }
        None => source.to_string(),
    }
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
}
