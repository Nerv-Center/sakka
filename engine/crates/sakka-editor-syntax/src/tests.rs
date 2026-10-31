use super::*;
use typst_syntax::SyntaxNode;

fn rejoin_leaves(node: &SyntaxNode, out: &mut String) {
    if node.children().len() == 0 {
        out.push_str(&node.leaf_text());
    } else {
        for child in node.children() {
            rejoin_leaves(child, out);
        }
    }
}

#[test]
fn opening_preserves_exact_source_and_syntax_leaves() {
    // Dropping comments, normalizing EOLs/Unicode, or replacing arbitrary code
    // would corrupt source that is not represented by a visual editor.
    let fixtures = [
        "= Title\r\nHello 👩‍💻 e\u{301}!\rSecond line\n\n#let custom(x) = [#x] // keep\r\n#custom(7)",
        "#let broken = (\r\n[unterminated *still source",
        "Text \\#literal and *strong*\n/* retained comment */\r\n",
    ];
    for original in fixtures {
        let doc = EditorSource::open(3, original.to_owned()).unwrap();
        assert_eq!(doc.text().as_bytes(), original.as_bytes());
        assert_eq!(doc.revision(), 3);
        let mut joined = String::new();
        rejoin_leaves(doc.source.parsed().unwrap().root(), &mut joined);
        assert_eq!(joined, original);
    }
}

fn edit(from: usize, to: usize, expected: &str, insert: &str) -> RawEdit {
    RawEdit {
        range: ByteRange { from, to },
        expected: expected.into(),
        insert: insert.into(),
    }
}

fn syntax_spans(node: &SyntaxNode, offset: usize, out: &mut Vec<(String, usize, usize)>) {
    out.push((format!("{:?}", node.kind()), offset, offset + node.len()));
    let mut child_offset = offset;
    for child in node.children() {
        syntax_spans(child, child_offset, out);
        child_offset += child.len();
    }
}

#[test]
fn batch_uses_one_base_and_incremental_tree_matches_fresh_parse() {
    let original = "Hello 👩‍💻\r\nkeep #custom(9)";
    let mut doc = EditorSource::open(1, original.into()).unwrap();
    let projection = doc
        .apply(1, 2, &[edit(0, 5, "Hello", "Hi"), edit(32, 33, "9", "10")])
        .unwrap();
    assert_eq!(doc.text(), "Hi 👩‍💻\r\nkeep #custom(10)");
    assert_eq!(projection.revision, 2);
    let fresh = Source::detached("Hi 👩‍💻\r\nkeep #custom(10)");
    let mut actual = vec![];
    let mut expected = vec![];
    syntax_spans(doc.source.parsed().unwrap().root(), 0, &mut actual);
    syntax_spans(fresh.root(), 0, &mut expected);
    assert_eq!(actual, expected);
}

#[test]
fn rejected_later_edit_cannot_mutate_an_earlier_valid_edit() {
    let mut doc = EditorSource::open(1, "Hello world".into()).unwrap();
    assert_eq!(
        doc.apply(
            1,
            2,
            &[edit(0, 5, "Hello", "Hi"), edit(6, 11, "wrong", "bye")]
        ),
        Err(ParseError::SourceMismatch)
    );
    assert_eq!(doc.text(), "Hello world");
    assert_eq!(doc.revision(), 1);
}

#[test]
fn stale_nonadvancing_and_unsafe_revisions_leave_source_unchanged() {
    let mut doc = EditorSource::open(2, "safe".into()).unwrap();
    assert_eq!(doc.apply(1, 3, &[]), Err(ParseError::StaleRevision));
    assert_eq!(doc.apply(2, 2, &[]), Err(ParseError::InvalidRevision));
    assert_eq!(
        doc.apply(2, 9_007_199_254_740_992, &[]),
        Err(ParseError::InvalidRevision)
    );
    assert_eq!(doc.text(), "safe");
    assert_eq!(doc.revision(), 2);
    assert!(matches!(
        EditorSource::open(9_007_199_254_740_992, "safe".into()),
        Err(ParseError::InvalidRevision)
    ));
}

#[test]
fn invalid_ranges_and_overlaps_are_atomic() {
    let mut doc = EditorSource::open(1, "a😀\r\né".into()).unwrap();
    for (from, to) in [(2, 5), (5, 6), (6, 7), (0, 99), (7, 1)] {
        assert_eq!(
            doc.apply(1, 2, &[edit(from, to, "", "x")]),
            Err(ParseError::InvalidBoundary)
        );
        assert_eq!(doc.text(), "a😀\r\né");
    }
    let mut ascii = EditorSource::open(1, "abcd".into()).unwrap();
    assert_eq!(
        ascii.apply(1, 2, &[edit(0, 3, "abc", "x"), edit(2, 4, "cd", "y")]),
        Err(ParseError::InvalidEdits)
    );
    assert_eq!(
        ascii.apply(1, 2, &[edit(1, 1, "", "x"), edit(1, 1, "", "y")]),
        Err(ParseError::InvalidEdits)
    );
    assert_eq!(ascii.text(), "abcd");
}

#[test]
fn coordinate_conversions_reject_interior_surrogates_and_crlf() {
    let doc = EditorSource::open(1, "a😀\r\né".into()).unwrap();
    for (byte, utf16) in [(0, 0), (1, 1), (5, 3), (7, 5), (9, 6)] {
        assert_eq!(doc.byte_to_utf16(byte), Some(utf16));
        assert_eq!(doc.utf16_to_byte(utf16), Some(byte));
    }
    for byte in [2, 3, 4, 6, 10] {
        assert_eq!(doc.byte_to_utf16(byte), None);
    }
    for utf16 in [2, 4, 7] {
        assert_eq!(doc.utf16_to_byte(utf16), None);
    }
}

#[test]
fn malformed_and_custom_typst_remain_source_with_honest_projection() {
    let original = "Hello\n\n#let broken = (";
    let doc = EditorSource::open(4, original.into()).unwrap();
    assert_eq!(doc.text(), original);
    let projection = doc.project();
    assert_eq!(projection.revision, 4);
    assert!(!projection.diagnostics.is_empty());
    assert!(projection.nodes.iter().any(
        |node| matches!(node, ProjectionNode::Editable { text, .. } if text.contains("Hello"))
    ));
    assert!(
        projection
            .nodes
            .iter()
            .any(|node| matches!(node, ProjectionNode::Opaque { .. }))
    );
}

#[test]
fn open_enforces_utf8_byte_budget_before_parsing() {
    assert!(matches!(
        EditorSource::open(1, "x".repeat(4 * 1024 * 1024 + 1)),
        Err(ParseError::Limit)
    ));
}

#[test]
fn large_source_stays_editable_without_a_visual_tree_and_can_shrink_back() {
    let body = "a".repeat(1024 * 1024 + 1);
    let mut doc = EditorSource::open(1, body.clone()).unwrap();
    assert_eq!(doc.project().mode, ProjectionMode::Source);
    assert!(doc.project().nodes.is_empty());
    assert_eq!(doc.text(), body);
    assert_eq!(doc.byte_to_utf16(body.len()), Some(body.len()));
    let projection = doc.apply(1, 2, &[edit(0, 1, "a", "")]).unwrap();
    assert_eq!(projection.mode, ProjectionMode::Visual);
    assert_eq!(doc.text().len(), 1024 * 1024);
    let projection = doc.apply(2, 3, &[edit(0, 0, "", "b")]).unwrap();
    assert_eq!(projection.mode, ProjectionMode::Source);
    assert!(doc.text().starts_with('b'));
}

#[test]
fn oversized_edit_is_rejected_before_mutation() {
    let mut doc = EditorSource::open(1, "keep".into()).unwrap();
    assert_eq!(
        doc.apply(1, 2, &[edit(4, 4, "", &"x".repeat(4 * 1024 * 1024))]),
        Err(ParseError::Limit)
    );
    assert_eq!(doc.text(), "keep");
    assert_eq!(doc.revision(), 1);
}

#[test]
fn programmable_projection_groups_unsupported_source_instead_of_amplifying_tokens() {
    let text = "#let f(x) = [#x]\n#f(42)\n\n#let g(x) = [#x]\n#g(7)\n";
    let doc = EditorSource::open(1, text.into()).unwrap();
    let projection = doc.project();
    assert_eq!(projection.nodes.len(), 1);
    assert!(
        matches!(&projection.nodes[0], ProjectionNode::Opaque { range, .. }
        if range.from == 0 && range.to == text.len())
    );
    assert_eq!(doc.text(), text);
}
