//! Literal and exact source-table contracts against the pinned CST.
use crate::EditorSource;
use serde_json::{Value, json};

const ID: &str = "11111111-2222-4333-8444-555555555555";
fn project(source: &str) -> Value {
    let document = EditorSource::open(0, source.into()).unwrap();
    assert_eq!(document.text(), source);
    serde_json::to_value(document.project()).unwrap()
}
fn first_table(source: &str) -> Value {
    let projection = project(source);
    assert_eq!(projection["mode"], "visual");
    let node = &projection["nodes"][0];
    assert_eq!(
        node["role"],
        "table",
        "{}",
        source.chars().take(120).collect::<String>()
    );
    node["table"].clone()
}
fn guarded(id: &str) -> String {
    let path = format!("/sakka-data/{id}.csv");
    format!(
        "#table(columns: 2, ..if csv(\"{path}\").len() > 0 {{ (table.header(..csv(\"{path}\").first()), ..csv(\"{path}\").slice(1).flatten()) }} else {{ () }})"
    )
}

#[test]
fn literal_table_cells_have_exact_cst_ranges_and_one_header_owner() {
    let source = "#table(\r\n columns: 2, stroke: none, // keep\r\n table.header([Name], [Value]),\r\n [*A*], [\\#😀#linebreak()0012],\r\n)";
    let table = first_table(source);
    assert_eq!(table["kind"], "literal");
    assert_eq!(table["columns"], 2);
    assert_eq!(table["cells"].as_array().unwrap().len(), 4);
    assert_eq!(table["cells"][0]["text"], "Name");
    assert_eq!(
        table["cells"][2]["children"][0]["marks"][0]["kind"],
        "strong"
    );
    assert_eq!(table["cells"][3]["text"], "#😀\n0012");
    assert!(table["header"].is_object());
    assert!(table["header"].get("cells").is_none());
    assert_eq!(table["presentation"][0]["name"], "stroke");
    assert_eq!(table["presentation"][0]["value"], json!({"kind":"none"}));
    let comment = &table["trivia"][0];
    assert_eq!(
        &source
            [comment["from"].as_u64().unwrap() as usize..comment["to"].as_u64().unwrap() as usize],
        "// keep"
    );
    for cell in table["cells"].as_array().unwrap() {
        let range = &cell["range"];
        let raw = &source
            [range["from"].as_u64().unwrap() as usize..range["to"].as_u64().unwrap() as usize];
        assert!(raw.starts_with('[') && raw.ends_with(']'));
        if let Some(comma) = cell.get("comma") {
            assert_eq!(
                &source[comma["from"].as_u64().unwrap() as usize
                    ..comma["to"].as_u64().unwrap() as usize],
                ","
            );
        }
    }
}

#[test]
fn empty_and_rich_literal_cells_remain_strings() {
    let table = first_table(
        "#table(columns: 3, [], [_0012_], [#link(\"https://example.test\")[=SUM(A1)]])",
    );
    assert_eq!(table["cells"][0]["text"], "");
    assert_eq!(table["cells"][1]["text"], "0012");
    assert_eq!(table["cells"][2]["text"], "=SUM(A1)");
    assert_eq!(table["cells"][2]["children"][0]["marks"][0]["kind"], "link");
}

#[test]
fn unsupported_table_layouts_are_opaque_without_source_loss() {
    for source in [
        "#table(columns: n, [a])",
        "#table(columns: 2, [a])",
        "#table(columns: 1, ..rows)",
        "#table(columns: 1, table.cell(colspan: 2)[a])",
        "#table(columns: 1, [#calc(1)])",
        "#table(columns: 1, table.footer([a]))",
        "#table(columns: 1, fill: x => x, [a])",
        "#table(columns: 1, rows: (1fr,), [a])",
        "#table(columns: 1, [a], table.header([b]))",
        "#table(columns: 2, table.header([a]), [b])",
        "#table(columns: 1, [a], columns: 1)",
    ] {
        assert!(
            project(source)["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node["kind"] == "opaque"),
            "{source}"
        );
    }
}

#[test]
fn synced_tables_require_exact_same_path_guard_and_unshadowed_builtins() {
    let simple = format!("#table(columns: 2, ..csv(\"/sakka-data/{ID}.csv\").flatten())");
    let plain = first_table(&simple);
    assert_eq!(plain["kind"], "synced");
    assert_eq!(plain["bindingId"], ID);
    assert_eq!(plain["header"], false);
    let source = guarded(ID);
    let header = first_table(&source);
    assert_eq!(header["kind"], "synced");
    assert_eq!(header["bindingId"], ID);
    assert_eq!(header["header"], true);
    for altered in [
        source.replace(" > 0", " >= 0"),
        source.replace("slice(1)", "slice(2)"),
        source.replacen(ID, "11111111-2222-4333-8444-666666666666", 1),
        source.replace("else { () }", "else { ([evil],) }"),
        format!(
            "#table(columns: 2, table.header(..csv(\"/sakka-data/{ID}.csv\").first()), ..csv(\"/sakka-data/{ID}.csv\").slice(1).flatten())"
        ),
        simple.replace("/sakka-data/", "https://example.test/"),
    ] {
        assert!(
            project(&altered)["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node["kind"] == "opaque"),
            "{altered}"
        );
    }
    for name in ["table", "csv"] {
        let shadowed = project(&format!("#let {name} = none\n\n{source}"));
        assert!(
            shadowed["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node.get("table").is_none())
        );
    }
}

#[test]
fn only_the_exact_striped_preset_has_a_local_style_adapter() {
    let source = "#table(columns: 1, stroke: 0.5pt + luma(78%), fill: (x, y) => if calc.odd(y) { luma(96%) }, [a])";
    let table = first_table(source);
    assert_eq!(
        table["presentation"][0]["value"],
        json!({"kind":"gridStroke"})
    );
    assert_eq!(table["presentation"][1]["value"], json!({"kind":"striped"}));
    for changed in [
        source.replace("odd(y)", "odd(x)"),
        source.replace("96%", "90%"),
        format!("#let calc = none\n\n{source}"),
        format!("#let luma = none\n\n{source}"),
    ] {
        assert!(
            project(&changed)["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node.get("table").is_none()),
            "{changed}"
        );
    }
}

#[test]
fn literal_table_limits_are_bounded_without_truncation() {
    let source = format!("#table(columns: 20, {})", "[x],".repeat(20_000));
    assert_eq!(
        first_table(&source)["cells"].as_array().unwrap().len(),
        20_000
    );
    for source in [
        format!("#table(columns: 20, {})", "[x],".repeat(20_020)),
        format!("#table(columns: 65, {})", "[x],".repeat(65)),
        format!("#table(columns: 1, [{}])", "x".repeat(16_385)),
    ] {
        assert!(
            project(&source)["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node.get("table").is_none())
        );
    }
}

#[test]
fn table_import_requires_unshadowed_builtin_proof_at_eof() {
    for text in [
        "",
        "plain text",
        "#unknown(1)\n\nText",
        "#let unrelated = 1\n\nText",
        "#{ let table = x => x; [] }",
        "#[#let link = x => x]",
        "#[#let linebreak = () => []]",
    ] {
        let value = project(text);
        assert_eq!(
            value
                .get("canAppendTable")
                .and_then(serde_json::Value::as_bool),
            Some(true),
            "{text}"
        );
    }
    for text in [
        "#let table = x => x",
        "#let link = x => x",
        "#let linebreak = () => []",
        "#import \"module.typ\": *",
        "#let value = (",
    ] {
        let value = project(text);
        assert!(
            !value
                .get("canAppendTable")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            "{text}"
        );
    }
}

#[test]
fn authored_table_cells_keep_spaces_marks_comments_and_constant_spelling() {
    let source = "#table(\r\n // Imported: {\"label\":\"data.csv\"}\r\n columns: 0x2,\r\n table.header([*A*], [_B_]),\r\n [a\\u{20}\\u{20}b], [*\\u{20}padded\\u{20}*],\r\n [#link(\"https://example.com/q?a=1&b=2\")[link]#linebreak()😀], [`=SUM(A1)`],\r\n fill: luma(/* retained */96%),\r\n)";
    let table = first_table(source);
    assert_eq!(table["columns"], 2);
    assert_eq!(table["cells"][2]["text"], "a  b");
    assert_eq!(table["cells"][3]["text"], " padded ");
    assert_eq!(table["cells"][4]["text"], "link\n😀");
    assert_eq!(table["cells"][5]["text"], "=SUM(A1)");
    let comments = table["trivia"].as_array().unwrap();
    assert!(comments.iter().any(|range| &source
        [range["from"].as_u64().unwrap() as usize..range["to"].as_u64().unwrap() as usize]
        == "/* retained */"));
}

#[test]
fn table_insertion_proof_stops_at_the_first_top_level_shadowing_expression() {
    for source in [
        "Before\r\n\r\n#let table = x => x\n\nAfter",
        "🙂 Before\n\n#import \"module.typ\": *\n\nAfter",
        "Before #let link = x => x\nAfter",
    ] {
        let value = project(source);
        assert_eq!(
            value["tableInsertionEnd"].as_u64(),
            Some(source.find('#').unwrap() as u64),
            "{source}"
        );
        assert!(!value["canAppendTable"].as_bool().unwrap_or(false));
    }
    for source in [
        "",
        "Before\n\nAfter",
        "#[#let table = x => x]\n\nAfter",
        "#let unrelated = 1\n\nAfter",
    ] {
        assert_eq!(
            project(source)["tableInsertionEnd"].as_u64(),
            Some(source.len() as u64),
            "{source}"
        );
    }
    assert!(
        project("Before\n\n#let broken = (")
            .get("tableInsertionEnd")
            .is_none()
    );
}
