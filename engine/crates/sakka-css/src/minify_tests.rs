use super::*;

#[test]
fn minify_strips_comments_and_whitespace() {
    let r = minify("/* reset */\nbody {\n    margin:  0;\n}\n");
    assert!(!r.css.contains("/*"), "comments stripped: {}", r.css);
    assert!(r.css.contains("body{margin:0"), "minified form: {}", r.css);
    assert!(
        r.warnings.is_empty(),
        "clean css has no warnings: {:?}",
        r.warnings
    );
}

#[test]
fn minify_preserves_string_contents() {
    let r = minify(r#"a::after { content: "/* not a comment */"; }"#);
    assert!(
        r.css.contains("/* not a comment */"),
        "string kept verbatim: {}",
        r.css
    );
    assert!(!r.css.contains("a::after {"), "still minified: {}", r.css);
}

#[test]
fn minify_reports_early_terminated_comment() {
    // The archcard bug class: `*/` inside the comment TEXT closes it early;
    // the leftover prose merges into the next selector and every browser
    // drops the whole rule. A textual minifier ships the mangled bytes
    // silently — the parser must (a) warn, and (b) not emit the garbage.
    let css = "/* same as the .term-*/.ed-*/.codex-* partials. */\n\
               .space-card[data-archetype] { container-type: inline-size; }\n\
               .after { color: red; }";
    let r = minify(css);
    assert!(
        !r.warnings.is_empty(),
        "early-terminated comment must surface a parse warning: {}",
        r.css,
    );
    assert!(
        !r.css.contains(".ed-*/"),
        "the mangled comment remainder must not be served: {}",
        r.css,
    );
    // Recovery resynchronises after the swallowed rule: later rules survive.
    assert!(
        r.css.contains(".after"),
        "recovery keeps later rules: {}",
        r.css
    );
}

#[test]
fn minify_preserves_modern_theme_syntax() {
    // The constructs vanilla-base actually uses — layers, container queries,
    // color-mix, custom properties, vendor prefixes — must round-trip.
    let css = "@layer theme { :root { --accent: #2563eb; } }\n\
               @container archcard (max-width: 250px) { .a { gap: 0; } }\n\
               .b { background: color-mix(in srgb, var(--accent) 16%, transparent); }\n\
               .c { -webkit-backdrop-filter: blur(4px); backdrop-filter: blur(4px); }";
    let r = minify(css);
    assert!(
        r.warnings.is_empty(),
        "modern syntax parses clean: {:?}",
        r.warnings
    );
    for needle in [
        "@layer",
        "@container",
        "color-mix",
        "-webkit-backdrop-filter",
    ] {
        assert!(
            r.css.contains(needle),
            "`{needle}` survives minification: {}",
            r.css
        );
    }
}

#[test]
fn minify_unparseable_input_falls_back_to_source() {
    // Total garbage: the build must not brick and must not lose the file —
    // ship the input unchanged, but say so.
    let css = "@media { this is not css at all {{{";
    let r = minify(css);
    assert!(!r.warnings.is_empty(), "garbage must warn");
    assert!(!r.css.is_empty(), "output never empties a file silently");
}
