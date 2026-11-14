//! Quoted literals in post text.

#[test]
fn quoted_strings_returns_each_literal_and_skips_escaped_quotes() {
    let strings: Vec<_> =
        crate::api::media::usage_scan::quoted_strings(r#"#media("a.png") "b \" c" "open"#)
            .collect();
    assert_eq!(strings, ["a.png", "b \\\" c"]);
}
