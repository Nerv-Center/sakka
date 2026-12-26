use super::*;

mod addresses;

fn facts(alt_text: Option<&str>, focal: Option<(u16, u16)>) -> HashMap<String, LibraryFacts> {
    HashMap::from([(
        "a.png".to_owned(),
        LibraryFacts {
            alt_text: alt_text.map(str::to_owned),
            focal,
            ..Default::default()
        },
    )])
}

fn rendered(html: &str, facts: HashMap<String, LibraryFacts>) -> String {
    apply_to_html(html, &MediaAddresses::default(), &facts)
}

#[test]
fn placeholder_becomes_library_alt() {
    let html = rendered(
        &format!(r#"<img src="/media/a.png" alt="{LIBRARY_ALT}">"#),
        facts(Some("A cat"), None),
    );
    assert_eq!(html, r#"<img src="/media/a.png" alt="A cat">"#);
}

#[test]
fn placeholder_without_library_alt_removes_attribute() {
    let html = rendered(
        &format!(r#"<img src="/media/a.png" alt="{LIBRARY_ALT}">"#),
        HashMap::new(),
    );
    assert_eq!(html, r#"<img src="/media/a.png">"#);
}

#[test]
fn decorative_empty_alt_is_kept() {
    let html = rendered(
        r#"<img src="/media/a.png" alt="">"#,
        facts(Some("A cat"), None),
    );
    assert_eq!(html, r#"<img src="/media/a.png" alt="">"#);
}

#[test]
fn own_alt_is_kept() {
    let html = rendered(
        r#"<img src="/media/a.png" alt="Mine">"#,
        facts(Some("A cat"), None),
    );
    assert_eq!(html, r#"<img src="/media/a.png" alt="Mine">"#);
}

#[test]
fn fallback_alt_is_attribute_escaped() {
    let html = rendered(
        &format!(r#"<img src="/media/a.png" alt="{LIBRARY_ALT}">"#),
        facts(Some(r#"a "b" <c> & d"#), None),
    );
    assert_eq!(
        html,
        r#"<img src="/media/a.png" alt="a &quot;b&quot; &lt;c&gt; &amp; d">"#
    );
}

#[test]
fn pass_sets_only_the_custom_property() {
    let html = rendered(
        r#"<img src="/media/a.png" alt="Mine" style="width:100%">"#,
        facts(None, Some((3050, 7000))),
    );
    assert_eq!(
        html,
        r#"<img src="/media/a.png" alt="Mine" style="--focal:30.5% 70%;width:100%">"#
    );
    assert!(!html.contains("object-position"));
}

#[test]
fn focal_without_style_adds_style() {
    let html = rendered(
        r#"<img src="/media/a.png" />"#,
        facts(None, Some((5000, 5000))),
    );
    assert_eq!(
        html,
        r#"<img src="/media/a.png" style="--focal:50% 50%;" />"#
    );
}

#[test]
fn existing_focal_is_kept() {
    let html = rendered(
        r#"<img src="/media/a.png" style="width:100%; --focal:10% 20%;">"#,
        facts(None, Some((5000, 5000))),
    );
    assert_eq!(
        html,
        r#"<img src="/media/a.png" style="width:100%; --focal:10% 20%;">"#
    );
}

#[test]
fn non_media_src_is_untouched() {
    let html = rendered(
        r#"<img src="https://example.com/a.png" alt="Mine">"#,
        facts(Some("A cat"), Some((5000, 5000))),
    );
    assert_eq!(html, r#"<img src="https://example.com/a.png" alt="Mine">"#);
}

#[test]
fn stray_placeholder_is_removed() {
    let html = rendered(
        &format!(r#"<img src="https://example.com/a.png" alt="{LIBRARY_ALT}">"#),
        facts(Some("A cat"), None),
    );
    assert_eq!(html, r#"<img src="https://example.com/a.png">"#);
}

#[test]
fn escaped_placeholder_is_recognised() {
    let html = rendered(
        r#"<img src="/media/a.png" alt="&#xE000;library-alt&#xE000;">"#,
        facts(Some("A cat"), None),
    );
    assert_eq!(html, r#"<img src="/media/a.png" alt="A cat">"#);
}

#[test]
fn longest_prefix_wins() {
    let html = apply_to_html(
        r#"<img src="https://cdn.example/m/blog/a.png">"#,
        &MediaAddresses {
            storages: HashMap::from([
                ("all".to_owned(), "https://cdn.example/m".to_owned()),
                ("blog".to_owned(), "https://cdn.example/m/blog".to_owned()),
            ]),
            site: None,
        },
        &HashMap::from([
            (
                "a.png".to_owned(),
                LibraryFacts {
                    alt_text: None,
                    focal: Some((5000, 5000)),
                    ..Default::default()
                },
            ),
            (
                "blog/a.png".to_owned(),
                LibraryFacts {
                    alt_text: None,
                    focal: Some((1000, 1000)),
                    ..Default::default()
                },
            ),
        ]),
    );
    assert_eq!(
        html,
        r#"<img src="https://cdn.example/m/blog/a.png" style="--focal:50% 50%;">"#
    );
}

#[test]
fn img_in_script_is_untouched() {
    let html = r#"<script>const text = '<img src="/media/a.png">';</script>"#;
    assert_eq!(rendered(html, facts(None, Some((5000, 5000)))), html);
}

#[test]
fn img_in_style_is_untouched() {
    let html = r#"<style>.preview { content: '<img src="/media/a.png">'; }</style>"#;
    assert_eq!(rendered(html, facts(None, Some((5000, 5000)))), html);
}

#[test]
fn img_in_textarea_is_untouched() {
    let html = r#"<textarea><img src="/media/a.png"></textarea>"#;
    assert_eq!(rendered(html, facts(None, Some((5000, 5000)))), html);
}

#[test]
fn img_in_comment_is_untouched() {
    let html = r#"<!-- <img src="/media/a.png"> -->"#;
    assert_eq!(rendered(html, facts(None, Some((5000, 5000)))), html);
}

#[test]
fn img_after_script_is_rewritten() {
    let html = rendered(
        r#"<script>const text = '<img src="/media/a.png">';</script><img src="/media/a.png">"#,
        facts(None, Some((5000, 5000))),
    );
    assert_eq!(
        html,
        concat!(
            r#"<script>const text = '<img src="/media/a.png">';</script>"#,
            r#"<img src="/media/a.png" style="--focal:50% 50%;">"#
        )
    );
}

#[test]
fn unclosed_script_leaves_the_rest_untouched() {
    let html = r#"<script><img src="/media/a.png">"#;
    assert_eq!(rendered(html, facts(None, Some((5000, 5000)))), html);
}

#[test]
fn uppercase_script_is_skipped() {
    let html = r#"<SCRIPT><img src="/media/a.png"></SCRIPT>"#;
    assert_eq!(rendered(html, facts(None, Some((5000, 5000)))), html);
}

#[test]
fn img_in_template_is_rewritten() {
    let html = rendered(
        r#"<template><img src="/media/a.png"></template>"#,
        facts(None, Some((5000, 5000))),
    );
    assert_eq!(
        html,
        r#"<template><img src="/media/a.png" style="--focal:50% 50%;"></template>"#
    );
}

#[test]
fn unquoted_style_gets_quoted() {
    let html = rendered(
        r#"<img src=/media/a.png style=color:red>"#,
        facts(None, Some((3000, 7000))),
    );
    assert_eq!(
        html,
        r#"<img src=/media/a.png style="--focal:30% 70%;color:red">"#
    );
}

#[test]
fn unquoted_style_entities_are_not_escaped_twice() {
    let html = rendered(
        r#"<img src=/media/a.png style=font-family:A&amp;B>"#,
        facts(None, Some((3000, 7000))),
    );
    assert_eq!(
        html,
        r#"<img src=/media/a.png style="--focal:30% 70%;font-family:A&amp;B">"#
    );
}

#[test]
fn nothing_to_replace_returns_input() {
    let html = r#"<img src="/media/a.png">"#;
    assert_eq!(rendered(html, facts(None, None)), html);
}

#[test]
fn src_query_is_ignored() {
    let html = rendered(
        &format!(r#"<img src="/media/a.png?v=2" alt="{LIBRARY_ALT}">"#),
        facts(Some("A cat"), None),
    );
    assert_eq!(html, r#"<img src="/media/a.png?v=2" alt="A cat">"#);
}

#[test]
fn focal_css_formats_percentages() {
    assert_eq!(focal_css(3050, 7000), "30.5% 70%");
    assert_eq!(focal_css(7000, 3050), "70% 30.5%");
    assert_eq!(focal_css(3333, 0), "33.33% 0%");
    assert_eq!(focal_css(0, 10000), "0% 100%");
    assert_eq!(focal_css(10000, 3333), "100% 33.33%");
}

#[test]
fn parse_focal_css_reads_percentages() {
    assert_eq!(parse_focal_css("30.5% 70%"), Some((3050, 7000)));
    assert_eq!(parse_focal_css("50% 50%"), Some((5000, 5000)));
    assert_eq!(parse_focal_css("0% 100%"), Some((0, 10000)));
    for value in ["101% 0%", "50%", "50% 50% 50%", "a% 5%", "50 50", ""] {
        assert_eq!(parse_focal_css(value), None, "{value:?}");
    }
}

#[test]
fn placement_alt_states() {
    assert_eq!(placement_alt("", false), LIBRARY_ALT);
    assert_eq!(placement_alt("  ", false), LIBRARY_ALT);
    assert_eq!(placement_alt("x", false), "x");
    assert_eq!(placement_alt("x", true), "");
}
