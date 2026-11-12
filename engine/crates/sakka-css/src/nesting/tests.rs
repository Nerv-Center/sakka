use super::*;

mod allocations;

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
            !past_parser_limits(&nest(open, close, limit)),
            "{name} at the limit"
        );
        assert!(
            past_parser_limits(&nest(open, close, limit + 1)),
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
            assert!(!past_parser_limits(&css), "{css}");
        }
    }
    assert!(!past_parser_limits(&"}".repeat(1000)), "closers alone");
    assert!(
        !past_parser_limits(&"a {} ".repeat(1000)),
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
        assert!(past_parser_limits(&format!("{head}{deep}")), "{head:?}");
    }
    // These are not URL tokens: a bracket opens and what follows counts.
    for head in ["@url(", "#url(", "myurl(", "url (", "url(\"x\" "] {
        let css = format!("{head}{}", "(".repeat(MAX_PAREN_DEPTH));
        assert!(past_parser_limits(&css), "{head:?}");
    }
}

/// Only `)` closes a parenthesis, and only `(` opens one.
#[test]
fn the_parenthesis_count_ignores_other_brackets() {
    assert!(past_parser_limits(&"(]".repeat(MAX_PAREN_DEPTH + 1)));
    assert!(past_parser_limits(&"(}".repeat(MAX_PAREN_DEPTH + 1)));
    assert!(!past_parser_limits(&"[".repeat(MAX_PAREN_DEPTH + 1)));
    assert!(
        !past_parser_limits(&"()".repeat(1000)),
        "siblings do not nest"
    );
    let around_rules = nest("@media screen {", "}", MAX_NESTING_DEPTH - MAX_PAREN_DEPTH).replace(
        'x',
        &format!("a {{ b: {} }}", nest("(", ")", MAX_PAREN_DEPTH - 1)),
    );
    assert!(!past_parser_limits(&around_rules));
}

#[test]
fn stops_at_the_end_of_input_whatever_is_open() {
    for css in [
        "/*", "\"", "'\\", "url(", "url(\\", "\\", "\\\n", "@", "#", "a\\", "\\7", "\"\\\r",
    ] {
        assert!(!past_parser_limits(css), "{css:?}");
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
        minified.warnings[0].contains("limits"),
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
        assert!(past_parser_limits(&css), "{css}");
        let copy = css.clone();
        let minified = within(limit, move || crate::minify(&copy));
        assert_eq!(minified.css, css, "left as written");
        assert!(
            minified.warnings[0].contains("limits"),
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
    // The same depth holding a var() and inside a function that takes it, on a
    // sheet with room: this one value costs more than the limit of a short sheet.
    let held = format!("a {{ transform: translate({}); }}", calc_sum(8, "var(--a)"));
    let result = crate::minify(&padded_with_rules(&held, 4096));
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
        assert!(past_parser_limits(&css), "{name}");
    }
}

#[test]
fn deep_tokens_through_minify_on_a_small_stack() {
    for (name, css) in deep_only_in_the_tokens() {
        let copy = css.clone();
        let minified = on_small_stack(move || crate::minify(&copy));
        assert_eq!(minified.css, css, "{name} left as written");
        assert!(minified.warnings[0].contains("limits"), "{name}");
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
fn the_check_alone_takes_one_pass_over_a_long_sheet() {
    let limit = std::time::Duration::from_secs(20);
    for css in [
        "a{b:c}".repeat(256 * 1024),
        ")}]".repeat(512 * 1024),
        "()".repeat(1024 * 1024),
    ] {
        within(limit, move || assert!(!past_parser_limits(&css)));
    }
    for css in [
        format!("a{{width:calc({}1px)}}", "1px + ".repeat(200_000)),
        nest("(", ")", 7).repeat(128 * 1024),
    ] {
        within(limit, move || assert!(past_parser_limits(&css)));
    }
}

/// `a{width:calc(1px O 2 O 2 ...)}` with `terms` of the operator `O`.
fn sum_of(terms: u64, operator: char) -> String {
    let rest = format!(" {operator} 2").repeat(terms as usize);
    format!("a{{width:calc(1px{rest})}}")
}

/// `css` followed by plain rules up to a size whose limit covers every sum in
/// these tests, so what they show is the term limit and not the cost limit.
fn with_room(css: &str) -> String {
    padded_with_rules(css, 128 * 1024)
}

#[test]
fn a_block_of_32_terms_is_allowed_and_33_is_not() {
    assert_eq!(MAX_TERMS_PER_BLOCK, 32);
    for operator in ['+', '-', '*', '/'] {
        assert!(
            !past_parser_limits(&with_room(&sum_of(32, operator))),
            "{operator}"
        );
        assert!(
            past_parser_limits(&with_room(&sum_of(33, operator))),
            "{operator}"
        );
    }
}

#[test]
fn terms_are_counted_per_block() {
    let terms = |count: usize| "1px + ".repeat(count);
    let siblings = format!(
        "a{{width:calc({}1px);height:calc({}1px)}}",
        terms(20),
        terms(13)
    );
    assert!(!past_parser_limits(&siblings), "siblings start from zero");

    // A nested block has its own count, and the outer count carries on after it.
    let around = |after: usize| {
        with_room(&format!(
            "a{{width:calc({}({}1px) + {}1px)}}",
            terms(17),
            terms(32),
            terms(after)
        ))
    };
    assert!(!past_parser_limits(&around(14)), "17 + 1 + 14 outside");
    assert!(past_parser_limits(&around(15)), "17 + 1 + 15 outside");
}

/// Terms cost what their bytes cost, and only the count in one run is limited.
#[test]
fn terms_cost_only_their_bytes() {
    let tail = "((x+x)+x)";
    assert!(!past_parser_limits(&sheet_at_the_limit(tail, 22)));
    assert!(past_parser_limits(&sheet_at_the_limit(tail, 21)));

    // Each sum alone stays within a block's limit, and 33 of them add up to 1,089.
    let sums = vec![format!("({}1px)", "1px + ".repeat(32)); 33].join(" + ");
    let sum_of_sums = format!("a{{width:calc({sums})}}");
    assert!(!past_parser_limits(&sum_of_sums));

    let rules = format!(
        "a{{{}}}",
        format!("b:calc({}1);", "1 + ".repeat(8)).repeat(20)
    );
    assert!(rules.len() < 1024);
    assert!(!past_parser_limits(&rules), "20 sums, each its own");
}

#[test]
fn terms_in_strings_urls_comments_and_names_do_not_count() {
    let plus = "+ ".repeat(100);
    let joined = "-b".repeat(100);
    let added = "+b".repeat(100);
    for css in [
        format!("a::after{{content:\"{plus}\"}}"),
        format!("a{{width:calc(\"{plus}\")}}"),
        format!("a{{background:url(a{added})}}"),
        format!("a{{background:url(\"a{added}\")}}"),
        format!("a{{width:calc(1px /* {plus} */)}}"),
        format!("a{{width:var(--a{joined})}}"),
        format!("a{{--a{joined}:1}}"),
        format!("{}a{{}}", "a + ".repeat(100)),
    ] {
        assert!(!past_parser_limits(&css), "{css}");
    }
    // A sign the tokenizer reads as part of a number is not a term.
    let signed =
        |terms: usize| with_room(&format!("a{{width:calc(1px{})}}", " - -1px".repeat(terms)));
    assert!(!past_parser_limits(&signed(32)), "one term each");
    assert!(past_parser_limits(&signed(33)), "one term each");
    let unspaced = format!("a{{width:calc(1px{})}}", " -1px +1px".repeat(100));
    assert!(!past_parser_limits(&unspaced), "signs alone");
}

/// `(((...x...)))` at the paren limit with `payload` bytes inside, and what it
/// costs: each opener and closer by the level it is read at, each payload byte
/// by the deepest level.
fn value_at_paren_limit(payload: usize) -> (String, u64) {
    let css = format!(
        "{}{}{}",
        "(".repeat(MAX_PAREN_DEPTH),
        "x".repeat(payload),
        ")".repeat(MAX_PAREN_DEPTH)
    );
    (css, 2046 + (payload as u64) * (1 << MAX_PAREN_DEPTH))
}

/// A sheet that reaches the limit exactly once `tail` is added: a value at the
/// paren limit, then spaces, which cost 1 each while the limit grows with them.
/// `tail` costs `tail_cost`.
fn sheet_at_the_limit(tail: &str, tail_cost: u64) -> String {
    for payload in 16..1024 {
        let (value, cost) = value_at_paren_limit(payload);
        let cost = cost + tail_cost;
        let bytes = (value.len() + tail.len()) as u64;
        let base = BASE_COST + COST_PER_BYTE * bytes;
        if cost >= base && (cost - base).is_multiple_of(COST_PER_BYTE - 1) {
            let spaces = (cost - base) / (COST_PER_BYTE - 1);
            return format!("{value}{}{tail}", " ".repeat(spaces as usize));
        }
    }
    panic!("no sheet reaches the limit exactly");
}

#[test]
fn the_cost_limit_is_exact() {
    assert_eq!((BASE_COST, COST_PER_BYTE), (12 * 1024, 5));
    // `(x x)` costs 8: 1 for each bracket and 2 for each byte between them. `((x))`
    // is as long and costs 10.
    let at_limit = sheet_at_the_limit("(x x)", 8);
    let over = at_limit.replace("(x x)", "((x))");
    assert_eq!(at_limit.len(), over.len());
    assert!(!past_parser_limits(&at_limit));
    assert!(past_parser_limits(&over));
    // One byte shorter, the limit is 5 lower and the cost 1 lower.
    assert!(past_parser_limits(&at_limit.replacen(' ', "", 1)));
    // A comment costs what the same bytes of space cost.
    let commented = at_limit.replacen(&" ".repeat(4), "/**/", 1);
    assert!(!past_parser_limits(&commented));
}

/// Bytes are charged when the input ends with a block still open.
#[test]
fn an_unclosed_block_at_the_end_of_input_is_charged() {
    let at_limit = sheet_at_the_limit("(x x", 7);
    assert!(!past_parser_limits(&at_limit));
    assert!(past_parser_limits(&at_limit.replace("(x x", "((xx")));

    let open = |payload: &str| format!("a{{width:{}{payload}", "calc(".repeat(MAX_PAREN_DEPTH));
    assert!(!past_parser_limits(&open("1px")));
    assert!(past_parser_limits(&open(&"x".repeat(64 * 1024))));
}

/// `css` followed by plain rules, and spaces after them, up to `length` bytes.
fn padded_with_rules(css: &str, length: usize) -> String {
    let filler = "a{color:red}";
    let rules = filler.repeat((length - css.len()) / filler.len());
    let spaces = " ".repeat((length - css.len()) % filler.len());
    format!("{css}{rules}{spaces}")
}

#[test]
fn the_limit_grows_with_the_stylesheet() {
    // Each of the 20 bytes is charged by the level it is read at: 4 at the top, 7
    // brackets on each side, and one byte at level 7.
    let unit = format!("a{{b:{}}}", nest("(", ")", 7));
    let units = 2048 / unit.len();
    let costly = unit.repeat(units);
    let cost = (5 + 2 * 127 + 128) * units as u64;
    assert!(past_parser_limits(&costly), "2 KiB of it");

    let room = BASE_COST + COST_PER_BYTE * costly.len() as u64;
    let padding = (cost - room).div_ceil(COST_PER_BYTE - 1) as usize;
    let enough = costly.len() + padding;
    assert!(!past_parser_limits(&padded_with_rules(&costly, enough)));
    assert!(past_parser_limits(&padded_with_rules(&costly, enough - 1)));
}

/// The cost limit must not take back what [`MAX_PAREN_DEPTH`] allows.
#[test]
fn a_value_at_the_paren_limit_passes_on_a_short_sheet() {
    let css = format!(
        "a{{width:{}}}",
        nest("calc(", ")", MAX_PAREN_DEPTH).replace('x', "1px")
    );
    assert!(css.len() < 1024);
    assert!(!past_parser_limits(&css));
    assert_eq!(crate::minify(&css).warnings, Vec::<String>::new());
}

fn stylesheets_under(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            stylesheets_under(&path, found);
        } else if path.extension().is_some_and(|e| e == "css") {
            found.push(path);
        }
    }
}

#[test]
fn every_scaffold_stylesheet_is_within_the_limits() {
    let scaffold = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold");
    let mut found = Vec::new();
    stylesheets_under(&scaffold, &mut found);
    assert!(found.len() > 10, "found {}", found.len());
    for path in found {
        let css = std::fs::read_to_string(&path).unwrap();
        assert!(!past_parser_limits(&css), "{}", path.display());
    }
}

#[test]
fn a_long_sum_is_refused_on_each_route() {
    let sum = format!(
        "a{{width:calc({})}}",
        vec!["min(1px,1vw)"; 6000].join(" + ")
    );

    let copy = sum.clone();
    let minified = on_small_stack(move || crate::minify(&copy));
    assert_eq!(minified.css, sum, "left as written");
    assert!(
        minified.warnings[0].contains("limits"),
        "{:?}",
        minified.warnings
    );

    let copy = sum.clone();
    let scanned = on_small_stack(move || crate::scan(&copy, &slot()));
    assert!(scanned.rejected);
    assert_eq!(scanned.findings[0].rule, "parse-error");

    assert!(!on_small_stack(move || crate::validate_svg_styles(&sum)));
}

#[test]
fn a_long_sum_is_refused() {
    let pair = "min(1px,1vw) + 1vh + ";
    let chain = format!(
        "a{{width:calc({}1vh)}}",
        pair.repeat(16 * 1024 / pair.len())
    );
    let allowed = within(std::time::Duration::from_secs(1), move || {
        crate::validate_svg_styles(&chain)
    });
    assert!(!allowed);
}

/// What sits inside a deep block is read again for each level, so a value at the
/// paren limit holding a long payload is refused however it spells the payload.
fn paren_limit_payloads() -> Vec<String> {
    let bytes = 64 * 1024;
    let wrapped = |levels: usize, payload: String| {
        format!(
            "a{{width:{}{payload}{}}}",
            "calc(".repeat(levels),
            ")".repeat(levels)
        )
    };
    let ones = format!("x{}", " 1".repeat(bytes / 2));
    let list = "1px,".repeat(bytes / 4);
    vec![
        wrapped(MAX_PAREN_DEPTH, ones.clone()),
        wrapped(MAX_PAREN_DEPTH - 1, format!("min({list}x)")),
        wrapped(MAX_PAREN_DEPTH - 2, format!("min({list}var(--a))")),
        wrapped(MAX_PAREN_DEPTH, format!("\"{}\"", "x".repeat(bytes))),
        wrapped(MAX_PAREN_DEPTH, format!("/*{}*/x", "x".repeat(bytes))),
        wrapped(MAX_PAREN_DEPTH, format!("x{}", " ".repeat(bytes))),
    ]
}

#[test]
fn a_long_value_at_the_paren_limit_is_refused_on_each_route() {
    let limit = std::time::Duration::from_millis(500);
    for css in paren_limit_payloads() {
        assert!(past_parser_limits(&css), "{}", &css[..80]);

        let copy = css.clone();
        let minified = within(limit, move || crate::minify(&copy));
        assert_eq!(minified.css, css, "left as written");

        let copy = css.clone();
        let scanned = within(limit, move || crate::scan(&copy, &slot()));
        assert!(scanned.rejected);

        assert!(!within(limit, move || crate::validate_svg_styles(&css)));
    }
}

/// `.p-0{padding:calc(var(--spacing)*0)}` and on, up to `length` bytes.
fn spacing_utilities(length: usize) -> String {
    let mut css = String::new();
    for n in 0.. {
        let rule = format!(".p-{n}{{padding:calc(var(--spacing)*{n})}}");
        if css.len() + rule.len() > length {
            break;
        }
        css.push_str(&rule);
    }
    css
}

#[test]
fn generated_stylesheets_pass_on_each_route_they_fit() {
    for length in [64 * 1024, 1024 * 1024] {
        let css = spacing_utilities(length);
        assert_eq!(crate::minify(&css).warnings, Vec::<String>::new());
        assert!(crate::validate_svg_styles(&css));
    }
    // `scan` caps how many selectors an addon ships, which comes after the limits.
    let scanned = crate::scan(&spacing_utilities(64 * 1024), &slot());
    assert_eq!(scanned.findings[0].rule, "volume-cap");

    let long_rule = format!(".x{{{}}}", "width:calc(var(--a) * 2);".repeat(800));
    assert_eq!(long_rule.len(), 20_004);
    assert_eq!(crate::minify(&long_rule).warnings, Vec::<String>::new());
    let scanned = crate::scan(&long_rule, &slot());
    assert!(!scanned.rejected, "{:?}", scanned.findings);
    assert!(crate::validate_svg_styles(&long_rule));
}

/// A square or curly block inside a function has its own count, and outside any
/// function none is kept.
#[test]
fn terms_count_in_any_block_inside_a_function() {
    let sum = |terms: usize| format!("1{}", " + 1".repeat(terms));
    for (open, close) in [("[", "]"), ("{", "}")] {
        let inside = |terms: usize| with_room(&format!("calc({open}{}{close})", sum(terms)));
        assert!(!past_parser_limits(&inside(32)), "{open}");
        assert!(past_parser_limits(&inside(33)), "{open}");

        let outside = format!("{open}{}{close}", sum(33));
        assert!(!past_parser_limits(&outside), "{open}");

        // The function's own count is apart from the block's, and carries on.
        let around = with_room(&format!("calc(1 + {open}{}{close} + 1)", sum(32)));
        assert!(!past_parser_limits(&around), "{open}");
    }
}

/// `atan2()` counts as four levels: its bytes cost 16 each, and two of them fill
/// all but two of the levels allowed.
#[test]
fn atan2_counts_as_four_levels_however_it_is_spelled() {
    for name in ["atan2", "ATAN2", "aTan2"] {
        let tail = format!("{name}(x)");
        assert!(!past_parser_limits(&sheet_at_the_limit(&tail, 7 + 16)));
        assert!(past_parser_limits(&sheet_at_the_limit(&tail, 7 + 15)));
    }
    let escaped = "\\61tan2(x)";
    assert!(past_parser_limits(&sheet_at_the_limit(
        escaped,
        escaped.len() as u64 - 2 + 15
    )));

    let nested = |levels: usize, inner: &str| {
        format!("{}{inner}{}", "atan2(1,".repeat(levels), ")".repeat(levels))
    };
    assert!(!past_parser_limits(&nested(2, "((x))")));
    assert!(past_parser_limits(&nested(2, "(((x)))")));
    assert!(past_parser_limits(&nested(3, "x")));
}

#[test]
fn atan2_past_the_paren_limit_is_refused_on_each_route() {
    let limit = std::time::Duration::from_millis(500);
    let css = format!("a{{rotate:{}x{}}}", "atan2(1,".repeat(8), ")".repeat(8));

    let copy = css.clone();
    let minified = within(limit, move || crate::minify(&copy));
    assert_eq!(minified.css, css, "left as written");
    assert!(
        minified.warnings[0].contains("limits"),
        "{:?}",
        minified.warnings
    );

    let copy = css.clone();
    let scanned = within(limit, move || crate::scan(&copy, &slot()));
    assert_eq!(scanned.findings[0].rule, "parse-error");

    assert!(!within(limit, move || crate::validate_svg_styles(&css)));
}

#[test]
fn atan2_in_use_passes_on_each_route() {
    for css in [
        "a{rotate:atan2(1, 2)}",
        "a{rotate:atan2(calc(1 + 1), 2)}",
        "a{rotate:calc(atan2(1, 2) + 1deg)}",
    ] {
        assert_eq!(crate::minify(css).warnings, Vec::<String>::new(), "{css}");
        let scanned = crate::scan(css, &slot());
        assert!(!scanned.rejected, "{css}: {:?}", scanned.findings);
        assert!(crate::validate_svg_styles(css), "{css}");
    }
}

/// `@property` whose `syntax` holds `alternatives` of the same literal, and an
/// `initial-value` of `words` of it followed by something else.
fn property_with(alternatives: usize, words: usize, end: &str) -> String {
    format!(
        "@property --a {{syntax:\"{}\";inherits:false;initial-value:{}{end}}}",
        vec!["a+"; alternatives].join("|"),
        "a ".repeat(words)
    )
}

#[test]
fn a_property_at_the_cap_on_alternatives_stays_parsed_on_each_route() {
    let css = property_with(16, 3, "a");
    let minified = crate::minify(&css);
    assert_eq!(minified.warnings, Vec::<String>::new());
    assert_ne!(minified.css, css, "minified");
    let scanned = crate::scan(&css, &slot());
    assert!(!scanned.rejected, "{:?}", scanned.findings);
    assert!(crate::validate_svg_styles(&css));
}

#[test]
fn a_property_past_the_cap_on_alternatives_is_invalid() {
    let limit = std::time::Duration::from_millis(500);
    for css in [property_with(17, 3, "a"), property_with(1500, 30_000, "1")] {
        let copy = css.clone();
        let minified = within(limit, move || crate::minify(&copy));
        assert_eq!(minified.css, css, "left as written");
        assert!(!minified.warnings.is_empty());

        let copy = css.clone();
        let scanned = within(limit, move || crate::scan(&copy, &slot()));
        assert_eq!(scanned.findings[0].rule, "parse-error");

        assert!(!within(limit, move || crate::validate_svg_styles(&css)));
    }

    let css = format!("{}b{{color:red}}", property_with(17, 3, "a"));
    let minified = crate::minify(&css);
    assert_eq!(minified.css, "b{color:red}");
    assert_eq!(minified.warnings.len(), 1, "{:?}", minified.warnings);
}

#[test]
fn terms_start_again_at_a_comma() {
    let run = |terms: usize| format!("1{}", " + 1".repeat(terms));
    let runs = |first: usize, second: usize| {
        with_room(&format!("a{{width:min({},{})}}", run(first), run(second)))
    };
    assert!(!past_parser_limits(&runs(32, 32)), "each run has 32");
    assert!(past_parser_limits(&runs(32, 33)), "33 after a comma");
    assert!(past_parser_limits(&runs(33, 32)), "33 before a comma");
}

/// Stylesheets of one rule, with lists whose items each hold a little.
fn comma_lists() -> Vec<(&'static str, String)> {
    let point = "calc(50% + 10px) calc(50% - 20px)";
    let polygon =
        |points: usize| format!("a{{clip-path:polygon({})}}", vec![point; points].join(","));
    vec![
        ("polygon of 12", polygon(12)),
        ("polygon of 32", polygon(32)),
        (
            "matrix3d",
            format!(
                "a{{transform:matrix3d({})}}",
                vec!["calc(var(--a) * 2 + 1)"; 16].join(",")
            ),
        ),
        (
            "gradient",
            format!(
                "a{{background:linear-gradient({})}}",
                vec!["red calc(var(--a) * 2%)"; 30].join(",")
            ),
        ),
        (
            ":is()",
            format!(":is({}){{color:red}}", vec!["h1+p"; 30].join(",")),
        ),
        (
            ":where()",
            format!(":where({}){{color:red}}", vec![".a *"; 26].join(",")),
        ),
    ]
}

#[test]
fn comma_lists_pass_on_each_route_as_a_sheet_on_their_own() {
    for (name, css) in comma_lists() {
        assert_eq!(crate::minify(&css).warnings, Vec::<String>::new(), "{name}");
        let scanned = crate::scan(&css, &slot());
        assert!(!scanned.rejected, "{name}: {:?}", scanned.findings);
        assert!(crate::validate_svg_styles(&css), "{name}");
    }
}

/// Each route on `css`, within `limit`. `minify` must warn of nothing.
fn passes_within(limit: std::time::Duration, css: &str) -> String {
    let copy = css.to_string();
    let minified = within(limit, move || crate::minify(&copy));
    assert_eq!(minified.warnings, Vec::<String>::new());

    let copy = css.to_string();
    let scanned = within(limit, move || crate::scan(&copy, &slot()));
    assert!(!scanned.rejected, "{:?}", scanned.findings);

    let copy = css.to_string();
    assert!(within(limit, move || crate::validate_svg_styles(&copy)));
    minified.css
}

#[test]
fn a_long_list_of_values_that_do_not_compare_keeps_every_one() {
    let limit = std::time::Duration::from_secs(2);
    let count = 64 * 1024;
    for function in ["min", "max"] {
        let css = format!("a{{width:{function}({}nan)}}", "nan,".repeat(count));
        let minified = passes_within(limit, &css);
        assert_eq!(minified.matches(',').count(), count, "{function}");
    }
    let css = format!("a{{width:min({}1px)}}", "nan*1px,".repeat(count / 2));
    passes_within(limit, &css);

    let css = format!("a{{rotate:min({}nan)}}", "nan,".repeat(count));
    let copy = css.clone();
    assert_eq!(within(limit, move || crate::minify(&copy)).css, css);
}

const DISTINCT_UNITS: [&str; 32] = [
    "em", "rem", "ex", "rex", "ch", "rch", "cap", "rcap", "ic", "ric", "lh", "rlh", "vw", "lvw",
    "svw", "dvw", "cqw", "vh", "lvh", "svh", "dvh", "cqh", "vi", "svi", "lvi", "dvi", "cqi", "vb",
    "svb", "lvb", "dvb", "cqb",
];

#[test]
fn a_sum_holding_a_long_argument_list_keeps_every_term() {
    let limit = std::time::Duration::from_secs(2);
    let tail: String = DISTINCT_UNITS
        .iter()
        .map(|unit| format!(" + 1{unit}"))
        .collect();
    let count = 28 * 1024;
    let arguments = vec!["1% + 1vw"; count].join(",");
    let css = format!("a{{width:calc(min({arguments}){tail})}}");
    let minified = passes_within(limit, &css);
    assert_eq!(minified.matches("1%").count(), count);
    for unit in DISTINCT_UNITS {
        assert!(minified.contains(&format!("+ 1{unit}")), "{unit}");
    }

    // A longer sheet, since each byte of these is three levels deep.
    let arguments = vec!["abs(1%)"; 16 * 1024].join(",");
    let room = "x".repeat(128 * 1024);
    let css = format!("a{{width:calc(min({arguments}){tail})}}b{{--x:\"{room}\"}}");
    passes_within(limit, &css);
}

#[test]
fn a_sum_of_bare_lengths_holding_a_long_argument_list_keeps_every_term() {
    let tail: String = DISTINCT_UNITS
        .iter()
        .map(|unit| format!(" + 1{unit}"))
        .collect();
    let count = 28 * 1024;
    let arguments = vec!["2em + 1vw"; count].join(",");
    let css = format!("a{{border-top-width:calc(min({arguments}){tail})}}");
    let minified = passes_within(std::time::Duration::from_secs(2), &css);
    assert_eq!(minified.matches("2em").count(), count);
    for unit in DISTINCT_UNITS {
        assert!(minified.contains(&format!("+ 1{unit}")), "{unit}");
    }
}

/// `calc()` around `min()` of `count` arguments, three sums deep, each sum
/// adding `terms` lengths that merge. A longer sheet, since the list is four
/// levels deep.
fn sum_beside_list(property: &str, count: usize, terms: usize) -> String {
    let arguments = vec!["1em + 1vw"; count].join(",");
    let tail = " + 1px".repeat(terms);
    let mut value = format!("1px + min({arguments}){tail}");
    for _ in 0..2 {
        value = format!("1px + ({value}){tail}");
    }
    let room = "x".repeat(32 * count);
    format!("a{{{property}:calc({value})}}b{{--x:\"{room}\"}}")
}

/// Merging a term into a sum that holds a long `min()` once copied the whole
/// list, so the work grew with the list times the terms. Bytes allocated are
/// the measure, since they do not change with the machine's speed or load:
/// the copies allocated 8.7 to 21.5 times what the same sheet with no terms
/// to merge does, and merging in place 1.00 to 1.05 times.
#[test]
fn terms_merging_beside_a_long_argument_list_keep_every_term() {
    let count = 8 * 1024;
    let routes: [(&str, fn(&str)); 3] = [
        ("minify", |css| _ = crate::minify(css)),
        ("scan", |css| _ = crate::scan(css, &slot())),
        ("svg", |css| _ = crate::validate_svg_styles(css)),
    ];
    for property in ["width", "border-top-width"] {
        // Finishes in under half a second on a busy machine; the limit is for
        // work that never ends.
        let merging = sum_beside_list(property, count, 29);
        let minified = passes_within(std::time::Duration::from_secs(30), &merging);
        assert_eq!(minified.matches("1em").count(), count, "{property}");
        assert!(minified.contains("calc(90px + min("), "{property}");

        let plain = sum_beside_list(property, count, 0);
        for (name, route) in routes {
            let without = allocations::allocated_by(|| route(&plain));
            let with = allocations::allocated_by(|| route(&merging));
            assert!(
                with < 2 * without,
                "{property} {name}: {with} bytes merging terms, {without} without"
            );
        }
    }
}

#[test]
fn values_that_compare_still_merge() {
    for (value, merged) in [
        ("width:min(1px, 2px, 3in)", "width:1px"),
        ("width:max(1px, 2px, 3in)", "width:3in"),
        ("width:min(1px, 1em, 2px, 3in)", "width:min(1px,1em)"),
        ("width:max(1px, 1em, 2px)", "width:max(2px,1em)"),
        ("line-height:min(1, 2, 3)", "line-height:1"),
        ("line-height:max(1, 2, 3)", "line-height:3"),
        ("width:calc(1px + 2px)", "width:3px"),
        ("width:calc(1% + 2%)", "width:3%"),
        ("width:calc(1% + 1px + 2% + 2px)", "width:calc(3% + 3px)"),
        (
            "width:calc(1px + 1em + 1% + 2em + 2px)",
            "width:calc(3px + 3em + 1%)",
        ),
        (
            "width:calc(1px - 1em + min(1%, 2%) + 2em)",
            "width:calc(1px + 1em + 1%)",
        ),
    ] {
        let minified = crate::minify(&format!("a{{{value}}}"));
        assert_eq!(minified.css, format!("a{{{merged}}}"), "{value}");
    }
}

/// Up to the 64 kept values compared, a later one merges; past them it is kept.
#[test]
fn only_the_first_kept_values_are_compared() {
    let list = |nans: usize| format!("a{{width:min({}1px,2px)}}", "nan,".repeat(nans));
    assert!(!crate::minify(&list(63)).css.contains("2px"));
    assert!(crate::minify(&list(64)).css.contains("2px"));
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
