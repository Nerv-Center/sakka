//! What the vendored lightningcss keeps and merges in long `min()`, `max()` and
//! `calc()` arguments on each route, and how its work grows with them.
//!
//! Each test measures that growth in a way the machine's speed and load do not
//! change: bytes allocated, or time against the same sheet with a sixteenth of
//! the values. A time limit stops only work that never ends.

use super::*;

/// Each route on `css`, within [`HANG_LIMIT`]. `minify` must warn of nothing.
fn passes_each_route(css: &str) -> String {
    let copy = css.to_string();
    let minified = within(HANG_LIMIT, move || crate::minify(&copy));
    assert_eq!(minified.warnings, Vec::<String>::new());

    let copy = css.to_string();
    let scanned = within(HANG_LIMIT, move || crate::scan(&copy, &slot()));
    assert!(!scanned.rejected, "{:?}", scanned.findings);

    let copy = css.to_string();
    let valid = within(HANG_LIMIT, move || crate::validate_svg_styles(&copy));
    assert!(valid);
    minified.css
}

/// Each route on `sheet(count)`, in step with a sixteenth of it. `minify` must
/// warn of nothing.
fn passes_each_route_in_step(sheet: impl Fn(usize) -> String, count: usize) -> String {
    let minified = in_step(&sheet, count, crate::minify);
    assert_eq!(minified.warnings, Vec::<String>::new());

    let scanned = in_step(&sheet, count, |css| crate::scan(css, &slot()));
    assert!(!scanned.rejected, "{:?}", scanned.findings);

    assert!(in_step(&sheet, count, crate::validate_svg_styles));
    minified.css
}

/// Each value is compared with at most the first 64 values kept, so the work
/// grows in step with the list. Comparing allocates nothing, so time against a
/// shorter list is the measure.
#[test]
fn a_long_list_of_values_that_do_not_compare_keeps_every_one() {
    let count = 64 * 1024;
    for function in ["min", "max"] {
        let sheet = |count: usize| format!("a{{width:{function}({}nan)}}", "nan,".repeat(count));
        let minified = passes_each_route_in_step(sheet, count);
        assert_eq!(minified.matches(',').count(), count, "{function}");
    }
    let sheet = |count: usize| format!("a{{width:min({}1px)}}", "nan*1px,".repeat(count / 2));
    passes_each_route_in_step(sheet, count);

    let sheet = |count: usize| format!("a{{rotate:min({}nan)}}", "nan,".repeat(count));
    assert_eq!(in_step(sheet, count, crate::minify).css, sheet(count));
}

const DISTINCT_UNITS: [&str; 32] = [
    "em", "rem", "ex", "rex", "ch", "rch", "cap", "rcap", "ic", "ric", "lh", "rlh", "vw", "lvw",
    "svw", "dvw", "cqw", "vh", "lvh", "svh", "dvh", "cqh", "vi", "svi", "lvi", "dvi", "cqi", "vb",
    "svb", "lvb", "dvb", "cqb",
];

/// ` + 1em + 1rem ...`, a term of each of [`DISTINCT_UNITS`], so none merges.
fn distinct_terms() -> String {
    DISTINCT_UNITS
        .iter()
        .map(|unit| format!(" + 1{unit}"))
        .collect()
}

/// Each term after the `min()` is tried against the terms of the sum and merges
/// with none. That try once copied the sum, `min()` list included, for each
/// term.
#[test]
fn a_sum_holding_a_long_argument_list_keeps_every_term() {
    let tail = distinct_terms();
    let count = 28 * 1024;
    let arguments = vec!["1% + 1vw"; count].join(",");
    let sheet = |tail: &str| format!("a{{width:calc(min({arguments}){tail})}}");
    let minified = passes_each_route(&sheet(&tail));
    assert_eq!(minified.matches("1%").count(), count);
    for unit in DISTINCT_UNITS {
        assert!(minified.contains(&format!("+ 1{unit}")), "{unit}");
    }
    allocates_less_than_twice(
        &sheet(&tail),
        &sheet(""),
        "1% + 1vw sum with 32 terms against none",
    );

    // A longer sheet, since each byte of these is three levels deep.
    let arguments = vec!["abs(1%)"; 16 * 1024].join(",");
    let room = "x".repeat(128 * 1024);
    let sheet = |tail: &str| format!("a{{width:calc(min({arguments}){tail})}}b{{--x:\"{room}\"}}");
    passes_each_route(&sheet(&tail));
    allocates_less_than_twice(
        &sheet(&tail),
        &sheet(""),
        "abs(1%) sum with 32 terms against none",
    );
}

/// The same as [`a_sum_holding_a_long_argument_list_keeps_every_term`] for a
/// property whose lengths add without percentages.
#[test]
fn a_sum_of_bare_lengths_holding_a_long_argument_list_keeps_every_term() {
    let tail = distinct_terms();
    let count = 28 * 1024;
    let arguments = vec!["2em + 1vw"; count].join(",");
    let sheet = |tail: &str| format!("a{{border-top-width:calc(min({arguments}){tail})}}");
    let minified = passes_each_route(&sheet(&tail));
    assert_eq!(minified.matches("2em").count(), count);
    for unit in DISTINCT_UNITS {
        assert!(minified.contains(&format!("+ 1{unit}")), "{unit}");
    }
    allocates_less_than_twice(
        &sheet(&tail),
        &sheet(""),
        "2em + 1vw sum with 32 terms against none",
    );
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
    for property in ["width", "border-top-width"] {
        let merging = sum_beside_list(property, count, 29);
        let minified = passes_each_route(&merging);
        assert_eq!(minified.matches("1em").count(), count, "{property}");
        assert!(minified.contains("calc(90px + min("), "{property}");
        let label = format!("{property} sum merging 29 terms against none");
        allocates_less_than_twice(&merging, &sum_beside_list(property, count, 0), &label);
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
