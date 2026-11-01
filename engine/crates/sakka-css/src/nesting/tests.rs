use super::*;

/// One nesting level of each kind the parser recurses into, as the text before
/// and after what it wraps.
const LEVELS: &[(&str, &str, &str)] = &[
    ("@media", "@media screen {", "}"),
    ("@layer", "@layer x {", "}"),
    ("nested rule", "a {", "}"),
    (":not()", "a:not(", ")"),
    ("calc()", "calc(", ")"),
    ("parentheses", "(", ")"),
    ("brackets", "[", "]"),
    ("braces", "{", "}"),
];

fn nest(open: &str, close: &str, depth: usize) -> String {
    format!("{}x{}", open.repeat(depth), close.repeat(depth))
}

fn on_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

fn slot() -> crate::ScanContext {
    crate::ScanContext {
        scope_selector: ".slot".into(),
        addon_id: "addon".into(),
    }
}

#[test]
fn every_kind_of_bracket_counts_up_to_the_limit() {
    for (name, open, close) in LEVELS {
        assert!(
            !nested_too_deep(&nest(open, close, MAX_NESTING_DEPTH)),
            "{name} at the limit"
        );
        assert!(
            nested_too_deep(&nest(open, close, MAX_NESTING_DEPTH + 1)),
            "{name} past the limit"
        );
    }
}

/// The limit is only worth having if input right at it fits the stack, in a
/// debug build as well, on the smallest stack the program runs on.
#[test]
fn the_deepest_input_allowed_fits_a_small_stack() {
    for (_, open, close) in LEVELS {
        for css in [
            nest(open, close, MAX_NESTING_DEPTH),
            format!("b {{ --x: {} }}", nest(open, close, MAX_NESTING_DEPTH - 1)),
        ] {
            on_small_stack(move || crate::minify(&css));
        }
    }
    let width = format!(
        "b {{ width: {} }}",
        nest("calc(", ")", MAX_NESTING_DEPTH - 1).replace('x', "1px")
    );
    on_small_stack(move || crate::minify(&width));
    // One level for the rule, and one for the block the scan scopes it under.
    let rules =
        nest("@media screen {", "}", MAX_NESTING_DEPTH - 2).replace('x', "a { color: red; }");
    let scanned = on_small_stack(move || crate::scan(&rules, &slot()));
    assert!(!scanned.rejected, "{:?}", scanned.findings);
}

#[test]
fn comments_strings_and_urls_do_not_count() {
    let deep = "{".repeat(MAX_NESTING_DEPTH + 1);
    for css in [
        format!("/* {deep} */"),
        format!("a::after {{ content: \"{deep}\"; }}"),
        format!("a::after {{ content: '{deep}'; }}"),
        format!("a {{ background: url({deep}); }}"),
        format!("a {{ background: URL( {deep} ); }}"),
        format!("a {{ background: u\\72l({deep}); }}"),
    ] {
        assert!(!nested_too_deep(&css), "{css}");
    }
    assert!(!nested_too_deep(&"}".repeat(1000)), "closers alone");
    assert!(
        !nested_too_deep(&"a {} ".repeat(1000)),
        "siblings do not nest"
    );
}

/// Each of these reads to a simple scan as a comment or string that hides what
/// follows, unless it tokenizes as the parser does. What follows must count.
#[test]
fn nesting_after_what_looks_like_a_comment_or_string_counts() {
    let deep = "@media screen {".repeat(1000);
    for head in [
        // An unquoted URL ends at `)`, whatever its text looks like.
        "a { b: url(/*); }",
        "a { b: URL(/*); }",
        "a { b: url(  /*); }",
        "a { b: url(\\)/*); }",
        // Escapes can spell `url`.
        "a { b: \\75rl(/*); }",
        "a { b: u\\72 l(/*); }",
        "a { b: \\55 \\52 \\4c (/*); }",
        // The escape takes both bytes of CR LF, so the string runs on to its
        // closing quote; ending it at the LF would open a string there instead.
        "a { b: \"x\\\r\n\"; }",
        // An unescaped newline ends a string early.
        "a { b: 'x\n; }",
        "a { b: \"x\\\n\"; }",
    ] {
        assert!(nested_too_deep(&format!("{head}{deep}")), "{head:?}");
    }
    // These are not URL tokens: a bracket opens and what follows counts.
    for head in ["@url(", "#url(", "myurl(", "url (", "url(\"x\" "] {
        let css = format!("{head}{}", "(".repeat(MAX_NESTING_DEPTH));
        assert!(nested_too_deep(&css), "{head:?}");
    }
}

#[test]
fn stops_at_the_end_of_input_whatever_is_open() {
    for css in [
        "/*", "\"", "'\\", "url(", "url(\\", "\\", "\\\n", "@", "#", "a\\", "\\7", "\"\\\r",
    ] {
        assert!(!nested_too_deep(css), "{css:?}");
    }
}

#[test]
fn input_past_the_limit_is_treated_as_unparseable() {
    let deep = nest("@media screen {", "}", 1000).replace('x', "a { color: red; }");

    let copy = deep.clone();
    let minified = on_small_stack(move || crate::minify(&copy));
    assert_eq!(minified.css, deep, "left as written");
    assert_eq!(minified.warnings.len(), 1, "{:?}", minified.warnings);
    assert!(
        minified.warnings[0].contains("nested"),
        "{:?}",
        minified.warnings
    );

    let copy = deep.clone();
    let scanned = on_small_stack(move || crate::scan(&copy, &slot()));
    assert!(scanned.rejected);
    assert_eq!(scanned.findings[0].rule, "parse-error");

    assert!(!on_small_stack(move || crate::validate_svg_styles(&deep)));

    let color = format!(
        "{}red{}",
        "color-mix(in srgb, ".repeat(1000),
        ", red)".repeat(1000)
    );
    assert_eq!(
        on_small_stack(move || crate::color::parse_srgba(&color)),
        None
    );
}
