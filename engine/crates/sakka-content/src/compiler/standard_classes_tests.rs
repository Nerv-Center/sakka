//! Helpers write the documented class names beside the old ones. Old names
//! stay because the scripts, saved custom CSS and the editor preview use them.

use crate::compiler::typst_compiler::compile_typst;

fn compile(body: &str) -> String {
    let source = format!("#import \"sakka.typ\": spoiler, compare, media\n{body}\n");
    compile_typst(&source, &[], "{}", "/media").unwrap()
}

#[test]
fn block_spoiler_keeps_legacy_classes_beside_standard_ones() {
    let html = compile("#spoiler[Hidden]");
    for class in [
        r#"class="sakka-spoiler sakka-spoiler--blur""#,
        r#"class="sp-toggle sakka-spoiler-toggle""#,
        r#"class="sp-wrap sakka-spoiler-wrap""#,
        r#"class="sp-blur""#,
        r#"class="sp-body sakka-spoiler-body""#,
        r#"class="sp-btn sakka-spoiler-button""#,
        r#"class="sp-btn-label sakka-spoiler-button-label""#,
        r#"class="sp-rehide sakka-spoiler-rehide""#,
    ] {
        assert!(html.contains(class), "{class} missing: {html}");
    }
}

#[test]
fn spoiler_variant_classes_only_come_from_the_registry() {
    for style in ["mosaic", "censored"] {
        let html = compile(&format!("#spoiler(style: \"{style}\")[Hidden]"));
        assert!(html.contains(&format!("sakka-spoiler--{style}")), "{html}");
        assert!(html.contains(&format!("class=\"sp-{style}\"")), "{html}");
    }
    for style in ["block", "unknown"] {
        let html = compile(&format!("#spoiler(style: \"{style}\")[Hidden]"));
        assert!(html.contains(r#"class="sakka-spoiler""#), "{style}: {html}");
        assert!(!html.contains("sakka-spoiler--"), "{style}: {html}");
    }
    let block = compile("#spoiler(style: \"block\")[Hidden]");
    assert!(
        block.contains("sp-btn sp-btn-dark sakka-spoiler-button"),
        "{block}"
    );
}

/// The inline form is not a block spoiler: saved `.sakka-spoiler` rules and
/// scripts expect a block with a toggle, so it does not take the object class.
#[test]
fn redacted_spoiler_takes_part_and_variant_classes_only() {
    let html = compile("#spoiler(style: \"redacted\")[Secret]");
    assert!(
        html.contains(r#"class="sp-redacted sakka-spoiler-redacted sakka-spoiler--redacted""#),
        "{html}"
    );
    assert!(
        html.contains(r#"class="sp-redacted-text sakka-spoiler-redacted-text""#),
        "{html}"
    );
    assert!(!html.contains(r#"class="sakka-spoiler"#), "{html}");
}

#[test]
fn compare_keeps_legacy_classes_beside_standard_ones() {
    let html =
        compile("#compare(\"a.mp4\", \"b.mp4\", label-before: \"Before\", label-after: \"After\")");
    for class in [
        r#"class="compare-before sakka-compare-before""#,
        r#"class="compare-after sakka-compare-after""#,
        r#"class="compare-label compare-label-before sakka-compare-label""#,
        r#"class="compare-label compare-label-after sakka-compare-label""#,
        r#"class="compare-play sakka-compare-play""#,
        r#"class="compare-handle sakka-compare-handle""#,
        r#"class="compare-handle-line sakka-compare-handle-line""#,
        r#"class="compare-handle-thumb sakka-compare-handle-thumb""#,
    ] {
        assert!(html.contains(class), "{class} missing: {html}");
    }
}

#[test]
fn media_caption_figure_is_the_figure_object() {
    let html = compile("#media(\"a.png\", caption: [Caption])");
    assert!(html.contains(r#"<figure class="sakka-figure">"#), "{html}");
}
