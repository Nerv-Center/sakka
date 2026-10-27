//! Contract tests for parser-proved visual nodes and exact raw mappings.
use crate::{ByteRange, EditorSource, RawEdit};
use serde_json::{Value, json};

fn project(text: &str) -> Value {
    serde_json::to_value(EditorSource::open(7, text.into()).unwrap().project()).unwrap()
}

#[test]
fn headings_and_literal_inline_forms_have_proved_maps() {
    let projection = project(
        "= Title\r\n\r\nword \\#literal *bold* _soft_ #link(\"https://example.com\")[label] `code` #linebreak() end",
    );
    assert_eq!(projection["nodes"][0]["role"], "heading");
    assert_eq!(
        projection["nodes"][0]["contentRange"],
        json!({"from":2,"to":7})
    );
    assert_eq!(
        projection["nodes"][0]["prefixRange"],
        json!({"from":0,"to":2})
    );
    assert_eq!(projection["nodes"][0]["level"], 1);
    let paragraph = projection["nodes"].as_array().unwrap().last().unwrap();
    assert_eq!(
        paragraph["text"],
        "word #literal bold soft label code \n end"
    );
    let children = paragraph["children"].as_array().unwrap();
    assert!(
        children
            .iter()
            .any(|run| run["marks"][0]["kind"] == "strong")
    );
    assert!(
        children
            .iter()
            .any(|run| run["marks"][0]["kind"] == "emphasis")
    );
    assert!(
        children
            .iter()
            .any(|run| run["marks"][0]["href"] == "https://example.com")
    );
    assert!(children.iter().any(|run| run["marks"][0]["kind"] == "code"));
    assert!(children.iter().any(|run| run["kind"] == "break"));
    assert!(
        children
            .iter()
            .flat_map(|run| run["maps"].as_array().into_iter().flatten())
            .any(|map| map["kind"] == "escape")
    );
}

#[test]
fn edits_only_proved_spans_preserve_comments_and_unknown_inline_bytes() {
    let source = "Before /* retain 😀 */ word #unknown(\"x\", [y]) after\r\n\rTail\n";
    let projection = project(source);
    let node = &projection["nodes"][0];
    assert_eq!(node["text"], "Before  word \u{fffc} after");
    assert_eq!(node["trivia"][0], json!({"from":7,"to":24}));
    let children = node["children"].as_array().unwrap();
    let opaque = children.iter().find(|run| run["kind"] == "opaque").unwrap();
    let from = opaque["range"]["from"].as_u64().unwrap() as usize;
    let to = opaque["range"]["to"].as_u64().unwrap() as usize;
    assert_eq!(&source[from..to], "#unknown(\"x\", [y])");
    assert_eq!(node["capabilities"], json!(["replace"]));
    let start = source.find("word").unwrap();
    let mut document = EditorSource::open(7, source.into()).unwrap();
    let actual = document
        .apply(
            7,
            8,
            &[RawEdit {
                range: ByteRange {
                    from: start,
                    to: start + 4,
                },
                expected: "word".into(),
                insert: "changed".into(),
            }],
        )
        .unwrap();
    assert_eq!(&document.text()[..start], &source[..start]);
    assert_eq!(&document.text()[start + 7..], &source[start + 4..]);
    assert_eq!(
        actual,
        EditorSource::open(8, document.text().into())
            .unwrap()
            .project()
    );
}

#[test]
fn source_newline_maps_to_one_space_without_normalizing_raw_bytes() {
    let projection = project("one\r\n😀e\u{301} two");
    let node = &projection["nodes"][0];
    assert_eq!(node["text"], "one 😀e\u{301} two");
    assert_eq!(
        node["children"][0]["maps"][1],
        json!({"kind":"space","range":{"from":3,"to":5},"display":{"from":3,"to":4}})
    );
}

#[test]
fn simple_lists_quotes_and_rules_keep_unsupported_tables_opaque() {
    for (text, role) in [
        ("- one", "listItem"),
        ("+ two", "listItem"),
        ("#quote[hello]", "quote"),
        ("#line(length: 100%)", "rule"),
    ] {
        let projection = project(text);
        assert_eq!(projection["nodes"][0]["role"], role, "{text}");
    }
    for text in [
        "#table(columns: 2, ..rows)",
        "#quote(..parts)",
        "#line(length: width)",
        "==== Deep",
        "```\nraw\n```",
        "$x + y$",
        "#set text(red)",
        "#show heading: it => it",
        "#import \"x.typ\": *",
        "#let broken = (",
    ] {
        let projection = project(text);
        assert_eq!(projection["nodes"][0]["kind"], "opaque", "{text}");
        let doc = EditorSource::open(7, text.into()).unwrap();
        assert_eq!(doc.text(), text);
    }
}

#[test]
fn unsafe_and_computed_links_stay_atomic() {
    for expression in [
        "#link(\"javascript:alert(1)\")[click]",
        "#link(target)[click]",
        "#link(\"https://example.com\", ..args)[click]",
    ] {
        let projection = project(&format!("left {expression} right"));
        let paragraph = &projection["nodes"][0];
        assert_eq!(paragraph["text"], "left \u{fffc} right");
        assert_eq!(
            paragraph["children"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|node| node["kind"] == "opaque")
                .count(),
            1
        );
    }
}

#[test]
fn empty_proved_content_stays_available_for_typing() {
    for source in ["= ", "- ", "#quote[]", " "] {
        let projection = project(source);
        assert_eq!(projection["nodes"][0]["kind"], "editable", "{source}");
    }
}

#[test]
fn boundary_parbreaks_preserve_empty_writing_carets() {
    for source in ["a\n\n", "a\r\n\r\n", "\n\na", "\r\n\r\na", "\n\n"] {
        let document = EditorSource::open(7, source.into()).unwrap();
        let projection = serde_json::to_value(document.project()).unwrap();
        let nodes = projection["nodes"].as_array().unwrap();
        if source.starts_with(['\r', '\n']) {
            assert_eq!(
                nodes.first().unwrap(),
                &json!({
                    "kind": "editable", "range": {"from": 0, "to": 0}, "text": ""
                }),
                "leading caret in {source:?}"
            );
        }
        if source.ends_with(['\r', '\n']) {
            let end = source.len();
            assert_eq!(
                nodes.last().unwrap(),
                &json!({
                    "kind": "editable", "range": {"from": end, "to": end}, "text": ""
                }),
                "trailing caret in {source:?}"
            );
        }
        assert_eq!(document.text(), source);
        assert_eq!(projection["byteLength"], source.len());
    }
    for source in ["a\n", "\na", "`a\n\nb`", "#custom[\n\n]"] {
        assert!(
            !project(source)["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["kind"] == "editable"
                    && node["text"] == ""
                    && node["range"]["from"] == node["range"]["to"]),
            "only a top-level CST paragraph break creates a caret: {source:?}"
        );
    }
}

#[test]
fn emitted_literal_encoding_matches_the_display_mapping_contract() {
    let projection = project("hello\\#😀\\*");
    assert_eq!(
        projection["nodes"][0]["children"],
        json!([{
            "kind":"text", "range":{"from":0,"to":13}, "text":"hello#😀*", "marks":[], "maps":[
                {"kind":"identity", "range":{"from":0,"to":5}, "display":{"from":0,"to":5}},
                {"kind":"escape", "range":{"from":5,"to":7}, "display":{"from":5,"to":6}},
                {"kind":"identity", "range":{"from":7,"to":11}, "display":{"from":6,"to":8}},
                {"kind":"escape", "range":{"from":11,"to":13}, "display":{"from":8,"to":9}}
            ]
        }])
    );
    for (source, display) in [
        ("a \\-- b", "a -- b"),
        ("a\\u{20} b", "a  b"),
        ("-\\u{31}", "-1"),
        ("=\\u{20}", "= "),
    ] {
        assert_eq!(project(source)["nodes"][0]["text"], display);
    }
}

#[test]
fn complex_mapping_budget_returns_source_without_losing_the_body() {
    let source = "\\#".repeat(20_000);
    let document = EditorSource::open(1, source.clone()).unwrap();
    assert_eq!(document.project().mode, crate::ProjectionMode::Source);
    assert!(document.project().nodes.is_empty());
    assert_eq!(document.text(), source);
}

#[test]
fn sequential_literal_edits_match_fresh_projection_at_every_revision() {
    let mut document = EditorSource::open(0, "hello".into()).unwrap();
    for (index, (at, insert)) in [(5, "\\#"), (7, "😀"), (11, "\\*")].into_iter().enumerate() {
        let before = index as u64;
        let projection = document
            .apply(
                before,
                before + 1,
                &[RawEdit {
                    range: ByteRange { from: at, to: at },
                    expected: String::new(),
                    insert: insert.into(),
                }],
            )
            .unwrap();
        let fresh = EditorSource::open(before + 1, document.text().into())
            .unwrap()
            .project();
        assert_eq!(projection, fresh);
    }
    assert_eq!(document.text(), "hello\\#😀\\*");
}

#[test]
fn unrelated_bindings_keep_known_calls_but_shadowed_calls_are_opaque() {
    for declaration in [
        "#let custom(x) = [#x]",
        "#import \"sakka.typ\": media",
        "#import \"helper.typ\" as helper",
    ] {
        let projection = project(&format!(
            "{declaration}\n\n#link(\"https://example.com\")[label]"
        ));
        let node = projection["nodes"].as_array().unwrap().last().unwrap();
        assert_eq!(node["text"], "label", "{declaration}");
        assert_eq!(node["children"][0]["marks"][0]["kind"], "link");
    }
    for declaration in [
        "#let link(x) = [#x]",
        "#import \"x.typ\": *",
        "#import \"x.typ\": custom as link",
    ] {
        let projection = project(&format!(
            "{declaration}\n\n#link(\"https://example.com\")[label]"
        ));
        assert_eq!(
            projection["nodes"].as_array().unwrap().last().unwrap()["kind"],
            "opaque"
        );
    }
    let nested = project("#quote[#let link(x) = x\n#link(\"https://example.com\")[label]]");
    assert_eq!(nested["nodes"][0]["kind"], "opaque");
}
