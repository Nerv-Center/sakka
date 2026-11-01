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

/// The most levels of `open` allowed.
fn limit_of(open: &str) -> usize {
    if open.ends_with('(') {
        MAX_PAREN_DEPTH
    } else {
        MAX_NESTING_DEPTH
    }
}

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
        let limit = limit_of(open);
        assert!(
            !nested_too_deep(&nest(open, close, limit)),
            "{name} at the limit"
        );
        assert!(
            nested_too_deep(&nest(open, close, limit + 1)),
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
            nest(open, close, limit_of(open)),
            format!(
                "b {{ --x: {} }}",
                nest(open, close, limit_of(open).min(MAX_NESTING_DEPTH - 1))
            ),
        ] {
            on_small_stack(move || crate::minify(&css));
        }
    }
    let width = format!(
        "b {{ width: {} }}",
        nest("calc(", ")", MAX_PAREN_DEPTH).replace('x', "1px")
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
    for deep in [
        "{".repeat(MAX_NESTING_DEPTH + 1),
        "(".repeat(MAX_PAREN_DEPTH + 1),
    ] {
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
        let css = format!("{head}{}", "(".repeat(MAX_PAREN_DEPTH));
        assert!(nested_too_deep(&css), "{head:?}");
    }
}

/// Only `)` closes a parenthesis, and only `(` opens one.
#[test]
fn the_parenthesis_count_ignores_other_brackets() {
    assert!(nested_too_deep(&"(]".repeat(MAX_PAREN_DEPTH + 1)));
    assert!(nested_too_deep(&"(}".repeat(MAX_PAREN_DEPTH + 1)));
    assert!(!nested_too_deep(&"[".repeat(MAX_PAREN_DEPTH + 1)));
    assert!(!nested_too_deep(&"()".repeat(1000)), "siblings do not nest");
    let around_rules = nest("@media screen {", "}", MAX_NESTING_DEPTH - MAX_PAREN_DEPTH).replace(
        'x',
        &format!("a {{ b: {} }}", nest("(", ")", MAX_PAREN_DEPTH - 1)),
    );
    assert!(!nested_too_deep(&around_rules));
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

/// Run `work` and fail if it takes longer than `limit`, without waiting for it.
fn within<T: Send + 'static>(
    limit: std::time::Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(work()));
    finished
        .recv_timeout(limit)
        .unwrap_or_else(|_| panic!("still running after {limit:?}"))
}

/// `calc(1px + calc(1px + ... inner))`, `depth` levels deep.
fn calc_sum(depth: usize, inner: &str) -> String {
    format!(
        "{}{inner}{}",
        "calc(1px + ".repeat(depth),
        ")".repeat(depth)
    )
}

/// Time doubles with each level when a value fails to parse as `calc()`, or
/// holds a `var()` and so has to be tried and kept as tokens.
#[test]
fn deep_parentheses_are_kept_from_the_parser_before_they_cost_time() {
    let limit = std::time::Duration::from_millis(500);
    for css in [
        format!("a {{ width: {} }}", nest("calc(", ")", 24)),
        format!("a {{ width: {}", "calc(".repeat(24)),
        format!("a {{ width: {} }}", nest("min(1px, ", ")", 24)),
        format!("a {{ width: {} }}", calc_sum(24, "var(--a)")),
    ] {
        assert!(nested_too_deep(&css), "{css}");
        let copy = css.clone();
        let minified = within(limit, move || crate::minify(&copy));
        assert_eq!(minified.css, css, "left as written");
        assert!(
            minified.warnings[0].contains("nested"),
            "{:?}",
            minified.warnings
        );
    }
}

/// Eight levels of what stylesheets really nest, around what they really hold.
#[test]
fn nesting_in_real_use_still_minifies() {
    let var_chain = (0..8).fold("1px".to_string(), |inner, i| {
        format!("var(--v{i}, {inner})")
    });
    for (css, minified) in [
        (
            format!("a {{ width: {var_chain}; }}"),
            format!("a{{width:{}}}", var_chain.replace(", ", ",")),
        ),
        (
            format!(
                "{} {{ color: red; }}",
                nest(":is(:not(:has(:is(", "))))", 2).replace('x', "a")
            ),
            ":not(:has(:not(:has(:is(a))))){color:red}".to_string(),
        ),
        (
            format!("a {{ width: {}; }}", calc_sum(8, "1px")),
            "a{width:9px}".to_string(),
        ),
    ] {
        let result = crate::minify(&css);
        assert_eq!(result.warnings, Vec::<String>::new(), "{css}");
        assert_eq!(result.css, minified, "{css}");
    }
    // The same depth holding a var() and inside a function that takes it.
    let held = format!("a {{ transform: translate({}); }}", calc_sum(8, "var(--a)"));
    let result = crate::minify(&held);
    assert_eq!(result.warnings, Vec::<String>::new(), "{held}");
    assert!(result.css.starts_with("a{transform:"), "{}", result.css);
}

/// Input where the parser's tokens nest deep while a reading of the text by hand
/// could count fewer levels.
fn deep_only_in_the_tokens() -> Vec<(&'static str, String)> {
    let media = "@media screen{".repeat(5000);
    vec![
        ("mismatched closers", "a{);".repeat(5000)),
        ("<!-- before url(", format!("a{{--x:<!--url(/*)}}{media}")),
        (
            "NUL before url(",
            format!("a{{--x:\0url({}{}}}", "(".repeat(5000), ")".repeat(5000)),
        ),
    ]
}

#[test]
fn deep_tokens_are_found_and_stay_away_from_the_parser() {
    for (name, css) in deep_only_in_the_tokens() {
        assert!(nested_too_deep(&css), "{name}");
    }
}

#[test]
fn deep_tokens_through_minify_on_a_small_stack() {
    for (name, css) in deep_only_in_the_tokens() {
        let copy = css.clone();
        let minified = on_small_stack(move || crate::minify(&copy));
        assert_eq!(minified.css, css, "{name} left as written");
        assert!(minified.warnings[0].contains("nested"), "{name}");
    }
}

#[test]
fn deep_tokens_through_scan_on_a_small_stack() {
    for (name, css) in deep_only_in_the_tokens() {
        let scanned = on_small_stack(move || crate::scan(&css, &slot()));
        assert!(scanned.rejected, "{name}");
    }
}

#[test]
fn deep_tokens_through_svg_styles_on_a_small_stack() {
    for (name, css) in deep_only_in_the_tokens() {
        assert!(
            !on_small_stack(move || crate::validate_svg_styles(&css)),
            "{name}"
        );
    }
}

/// The walk takes one pass over the tokens, however a long sheet is laid out.
#[test]
fn long_flat_input_takes_one_pass() {
    for css in [
        "a{b:c}".repeat(256 * 1024),
        format!("a{{width:calc({}1px)}}", "1px + ".repeat(200_000)),
        ")}]".repeat(512 * 1024),
    ] {
        within(std::time::Duration::from_secs(20), move || {
            assert!(!nested_too_deep(&css));
        });
    }
}

/// The walk has to read what lightningcss reads. This stops compiling when the
/// two crates use different versions of the tokenizer.
#[test]
fn lightningcss_parses_with_the_tokenizer_this_check_walks() {
    use lightningcss::traits::Parse;

    let mut input = ParserInput::new("red");
    let mut parser = Parser::new(&mut input);
    assert!(lightningcss::values::color::CssColor::parse(&mut parser).is_ok());
}
