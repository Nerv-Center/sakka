//! Source-boundary proofs for continuing visual writing with Enter.
use crate::EditorSource;
use serde_json::{Value, json};

fn project(body: &str) -> Value {
    serde_json::to_value(EditorSource::open(0, body.into()).unwrap().project()).unwrap()
}

#[test]
fn simple_lists_and_quotes_allow_proved_paragraph_commands() {
    for body in [
        "- item",
        "+ item",
        "7. item",
        "#quote[words]",
        "#quote([words])",
    ] {
        let value = project(body);
        assert!(
            value["nodes"][0]["capabilities"]
                .as_array()
                .unwrap()
                .contains(&json!("paragraph")),
            "{body}: {value}"
        );
    }
    for body in ["- a /*keep*/ b", "#quote[a #custom() b]"] {
        assert_eq!(
            project(body)["nodes"][0]["capabilities"],
            json!(["replace"])
        );
    }
}

#[test]
fn empty_marker_carets_follow_the_cst_horizontal_prefix_space() {
    for (body, marker_end, caret) in [
        ("- ab\n- ", 5, 7),
        ("7. ab\n8. ", 6, 9),
        ("= \r\n\r\nab", 0, 2),
        ("- \n- ab", 0, 2),
    ] {
        let value = project(body);
        let node = value["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["range"]["from"] == marker_end)
            .unwrap();
        assert_eq!(
            node["contentRange"],
            json!({"from":caret,"to":caret}),
            "{body}: {value}"
        );
        assert_eq!(node["range"]["to"], caret, "{body}: {value}");
        assert_eq!(
            node["prefixRange"],
            json!({"from":marker_end,"to":caret}),
            "{body}: {value}"
        );
    }
}

#[test]
fn closed_and_reopened_wrappers_keep_each_paragraph_supported() {
    for (body, first_role, second_role, first_text, second_text) in [
        ("= ab\n\n", "heading", "", "ab", ""),
        ("= a\n\nb", "heading", "", "a", "b"),
        ("#quote[ab]\n\n", "quote", "", "ab", ""),
        ("#quote([a])\n\n#quote([b])", "quote", "quote", "a", "b"),
        ("*a*\r\n\r\n*😀b*", "", "", "a", "😀b"),
        ("_a_\n\n_😀b_", "", "", "a", "😀b"),
        ("`a`\n\n`😀b`", "", "", "a", "😀b"),
        (
            "#link(\"https://example.test\")[a]\n\n#link(\"https://example.test\")[😀b]",
            "",
            "",
            "a",
            "😀b",
        ),
        ("*a _b_*\n\n*_c_ d*", "", "", "a b", "c d"),
    ] {
        let value = project(body);
        assert_eq!(value["diagnostics"], json!([]), "{body}: {value}");
        let nodes: Vec<_> = value["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node["kind"] == "editable")
            .collect();
        assert_eq!(nodes.len(), 2, "{body}: {value}");
        for (node, role, text) in [
            (nodes[0], first_role, first_text),
            (nodes[1], second_role, second_text),
        ] {
            assert_eq!(node["role"].as_str().unwrap_or(""), role, "{body}");
            assert_eq!(node["text"], text, "{body}");
            assert!(
                !node["children"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|child| child["kind"] == "opaque"),
                "{body}: {value}"
            );
        }
    }
}

#[test]
fn cst_parbreaks_retain_interior_empty_paragraph_carets() {
    for (body, caret) in [
        ("a\n\n\n\nb", 3),
        ("a\r\n\r\n\r\n\r\nb", 5),
        ("- a\n\n\n- c", 5),
    ] {
        let value = project(body);
        assert!(
            value["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["kind"] == "editable"
                    && node["text"] == ""
                    && node["range"] == json!({"from":caret,"to":caret})),
            "{body:?}: {value}"
        );
        let mut end = 0;
        for node in value["nodes"].as_array().unwrap() {
            assert_eq!(node["range"]["from"], end);
            end = node["range"]["to"].as_u64().unwrap();
        }
        assert_eq!(end, body.len() as u64);
    }
}

#[test]
fn repeated_blank_writing_carets_share_the_projection_budget() {
    let body = format!("a{}b", "\n".repeat(40_000));
    let value = project(&body);
    assert_eq!(value["mode"], "source");
    assert_eq!(value["nodes"], json!([]));
    assert_eq!(value["byteLength"], body.len());
}
