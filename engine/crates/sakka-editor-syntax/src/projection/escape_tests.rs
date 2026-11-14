//! Which typed characters need a backslash, and where, proved through the Typst parser.
//!
//! Each case in `tests/data/literal-escapes.json` is the raw spelling an encoder
//! must produce for some typed text. Parsing it between its prefix and suffix
//! must give one editable node whose literal runs show exactly the display text.
//!
//! Heading content counts as a line start: turning a heading into a paragraph
//! drops the `= ` prefix and keeps the content bytes, so content must already
//! carry the escapes it would need as a paragraph. Leading whitespace at a line
//! start is a `\u{..}` escape: a literal space after a line break joins the break.
use crate::EditorSource;
use crate::projection::{InlineNode, MapKind, Projection, ProjectionNode};
use serde::Deserialize;

const CASES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/data/literal-escapes.json"
);

#[derive(Deserialize)]
struct Case {
    name: String,
    prefix: String,
    suffix: String,
    raw: String,
    display: String,
}

fn project(body: &str) -> Projection {
    EditorSource::open(0, body.into()).unwrap().project()
}

/// The joined literal text of a single editable node, or why there is none.
fn literal_display(projection: &Projection) -> Result<String, String> {
    let [ProjectionNode::Editable { text, details, .. }] = projection.nodes.as_slice() else {
        return Err(format!("not one editable node: {projection:?}"));
    };
    let children = details
        .as_ref()
        .map(|d| d.children.as_slice())
        .unwrap_or(&[]);
    if children.is_empty() {
        return Ok(text.clone());
    }
    let mut joined = String::new();
    for child in children {
        match child {
            InlineNode::Text { text, .. } => joined.push_str(text),
            other => return Err(format!("non-literal inline {other:?}")),
        }
    }
    Ok(joined)
}

#[test]
fn every_escape_case_parses_to_its_display_text() {
    let cases: Vec<Case> = serde_json::from_str(&std::fs::read_to_string(CASES).unwrap()).unwrap();
    assert!(!cases.is_empty(), "{CASES} has no cases");
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let body = format!("{}{}{}", case.prefix, case.raw, case.suffix);
            let projection = project(&body);
            match literal_display(&projection) {
                Ok(shown) if shown == case.display => None,
                Ok(shown) => Some(format!(
                    "{}: {body:?} shows {shown:?}, expected {:?}",
                    case.name, case.display
                )),
                Err(reason) => Some(format!("{}: {body:?}: {reason}", case.name)),
            }
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn smart_quotes_are_identity_text() {
    for body in ["Don't", "\"hi\"", "'a' \"b\""] {
        let projection = project(body);
        let [ProjectionNode::Editable { text, details, .. }] = projection.nodes.as_slice() else {
            panic!("{body}: {projection:?}");
        };
        assert_eq!(text, body);
        let children = details
            .as_ref()
            .map(|d| d.children.as_slice())
            .unwrap_or(&[]);
        match children {
            // No children: one identity run over the whole node.
            [] => {}
            [InlineNode::Text { text, maps, .. }] => {
                assert_eq!(text, body);
                assert!(
                    maps.iter().all(|map| map.kind == MapKind::Identity),
                    "{body}: {maps:?}"
                );
            }
            other => panic!("{body}: {other:?}"),
        }
    }
}
