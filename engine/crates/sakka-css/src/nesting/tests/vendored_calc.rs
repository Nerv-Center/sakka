//! What the vendored lightningcss keeps and merges in long `min()`, `max()` and
//! `calc()` arguments on each route, and how its work grows with them.

use super::*;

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
