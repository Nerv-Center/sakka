//! Candidate filenames between consecutive quotes in post text.

#[test]
fn quoted_strings_returns_each_quoted_filename() {
    let strings: Vec<_> =
        crate::api::media::usage_scan::quoted_strings("#media(\"a.png\") and \"b.png\"").collect();
    assert!(strings.contains(&"a.png"));
    assert!(strings.contains(&"b.png"));
}

#[test]
fn a_stray_quote_does_not_hide_later_references() {
    let strings: Vec<_> =
        crate::api::media::usage_scan::quoted_strings("title = '12\" Vinyl'\n#media(\"a.png\")")
            .collect();
    assert!(strings.contains(&"a.png"), "{strings:?}");
}
