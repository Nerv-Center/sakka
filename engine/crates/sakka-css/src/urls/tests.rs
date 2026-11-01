use super::*;

const DIR: &str = "/static/themes/vanilla-base/";

#[test]
fn rebases_relative_imports_and_urls() {
    for (css, expected) in [
        (
            r#"@import url("interactions.css") layer(theme);"#,
            r#"@import url("/static/themes/vanilla-base/interactions.css") layer(theme);"#,
        ),
        (
            r#"@import 'print.css' print;"#,
            r#"@import '/static/themes/vanilla-base/print.css' print;"#,
        ),
        (
            "@IMPORT URL( fonts.css );",
            "@IMPORT URL( /static/themes/vanilla-base/fonts.css );",
        ),
        (
            "@font-face{src:url(fonts/inter.woff2)format(\"woff2\")}",
            "@font-face{src:url(/static/themes/vanilla-base/fonts/inter.woff2)format(\"woff2\")}",
        ),
        (
            ".x{background:url('img/a b.png'),url(\"./c.png\"),url(../d.png)}",
            ".x{background:url('/static/themes/vanilla-base/img/a b.png'),url(\"/static/themes/vanilla-base/c.png\"),url(/static/themes/d.png)}",
        ),
    ] {
        assert_eq!(rebase(css, DIR), expected, "{css}");
    }
}

#[test]
fn leaves_absolute_fragment_and_non_url_text_alone() {
    for css in [
        r##".goo{filter:url("#sakka-goo")}"##,
        ".x{background:url(/media/a.png)}",
        ".x{background:url(//cdn.example/a.png)}",
        ".x{background:url(https://example.com/a.png)}",
        ".x{background:url(data:image/svg+xml,%3Csvg%3E)}",
        ".x{background:url(\"\")}",
        ".x{background:url(?v=2)}",
        ".x{background:url(\\2f a.png)}",
        "/* url(a.png) @import 'b.css'; */",
        r#".x::before{content:"url(a.png)"}"#,
        ".x{background:my-url(a.png)}",
        "@importer 'a.css';",
        r#".x{grid-template-areas:"a"}@media print{.y{content:'z'}}"#,
    ] {
        assert_eq!(rebase(css, DIR), css, "{css}");
    }
}

#[test]
fn a_bare_string_is_an_import_target_only_before_the_first_url() {
    let css = r#"@import url(a.css) supports(content:"b.css");.x{content:"c.css"}"#;
    assert_eq!(
        rebase(css, DIR),
        r#"@import url(/static/themes/vanilla-base/a.css) supports(content:"b.css");.x{content:"c.css"}"#
    );
}

#[test]
fn escapes_and_unterminated_tokens_do_not_end_a_token_early() {
    assert_eq!(
        rebase(
            r#".x{background:url("a\"b.png")}.y{background:url(c.png)}"#,
            DIR
        ),
        r#".x{background:url("/static/themes/vanilla-base/a\"b.png")}.y{background:url(/static/themes/vanilla-base/c.png)}"#
    );
    assert_eq!(
        rebase(
            ".x{background:url(a\\)b.png)}.y{background:url(c.png)}",
            DIR
        ),
        ".x{background:url(/static/themes/vanilla-base/a\\)b.png)}.y{background:url(/static/themes/vanilla-base/c.png)}"
    );
    for css in [
        "/* unterminated url(a.png)",
        ".x{content:\"unterminated",
        "url(",
    ] {
        assert_eq!(rebase(css, DIR), css, "{css}");
    }
}

#[test]
fn folds_dot_segments_and_keeps_what_climbs_above_a_relative_root() {
    for (css, directory, expected) in [
        (".a{b:url(../img/a.png)}", "style/", ".a{b:url(img/a.png)}"),
        (".a{b:url(../../a.png)}", "style/", ".a{b:url(../a.png)}"),
        (
            ".a{b:url(./x/../y.png?v=1#f)}",
            "parts/",
            ".a{b:url(parts/y.png?v=1#f)}",
        ),
        (".a{b:url( a.png )}", "parts/", ".a{b:url( parts/a.png )}"),
        (
            ".a{b:url(../../../a.png)}",
            "/static/x/",
            ".a{b:url(/a.png)}",
        ),
    ] {
        assert_eq!(rebase(css, directory), expected, "{css}");
    }
}
