//! What stylesheets of each kind cost on each route that parses one.
//!
//! `flat_chain_16k` and `paren_limit_payload_*` are past the limits in `nesting`.
//! The `*_allowed_*` groups are sized by what the public `minify` accepts, so
//! none goes stale when a limit moves. The others hold long selector lists,
//! `min()` lists and sums, which no limit stops. `real_theme` is the largest
//! stylesheet the scaffold ships.
//!
//! Padding is one long custom property, not more rules: `scan` stops before its
//! second parse at 500 selectors, which padding with rules would reach.

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use sakka_css::{ScanContext, minify, scan, validate_svg_styles};
use std::hint::black_box;

const TERM: &str = "min(1px,1vw)";
/// How many rules `grid_allowed` writes, to stay under the 500 selectors at which
/// `scan` stops before its second parse.
const MOST_RULES: usize = 490;
const REAL_THEME: &str =
    include_str!("../../../scaffold/themes/vanilla-base/static/contact-icons.css");

/// One `calc()` of alternating terms, 16 KiB long.
fn flat_chain_16k() -> String {
    let pair = format!("{TERM} + 1vh + ");
    let terms = pair.repeat(16 * 1024 / pair.len());
    format!("a{{width:calc({terms}1vh)}}")
}

/// `a{width:calc((T) + (T) + ...)}`, `terms + 1` of `T` in each sum and `terms + 1`
/// sums in the `calc()`.
fn sum_of_sums(terms: usize) -> String {
    let sum = vec![TERM; terms + 1].join(" + ");
    let sums = vec![format!("({sum})"); terms + 1].join(" + ");
    format!("a{{width:calc({sums})}}")
}

/// `css` followed by one custom property holding a string, up to `size` bytes.
fn padded(mut css: String, size: usize) -> String {
    const WRAPPER: usize = r#"b{--x:""}"#.len();
    let gap = size.saturating_sub(css.len());
    if gap >= WRAPPER {
        css.push_str(&format!(r#"b{{--x:"{}"}}"#, "x".repeat(gap - WRAPPER)));
    } else {
        css.push_str(&" ".repeat(gap));
    }
    css
}

fn allowed(css: &str) -> bool {
    minify(css).warnings.is_empty()
}

/// The largest `n` up to `most` for which `allowed(build(n))` holds, starting from
/// `0`, which must be allowed.
fn largest_allowed(most: usize, build: impl Fn(usize) -> String) -> usize {
    let (mut fits, mut over) = (0, most + 1);
    while over - fits > 1 {
        let middle = fits + (over - fits) / 2;
        if allowed(&build(middle)) {
            fits = middle;
        } else {
            over = middle;
        }
    }
    fits
}

/// A sheet of `size` bytes holding as many of the largest sum of sums as `minify`
/// accepts, then as many of each smaller one, then padding.
fn sums_allowed(size: usize) -> String {
    let mut css = String::new();
    let mut terms = largest_allowed(32, |terms| padded(sum_of_sums(terms), size));
    while terms > 0 {
        let unit = sum_of_sums(terms);
        let room = (size - css.len()) / unit.len();
        let copies = largest_allowed(room, |copies| {
            padded(format!("{css}{}", unit.repeat(copies)), size)
        });
        css.push_str(&unit.repeat(copies));
        terms /= 2;
    }
    let css = padded(css, size);
    assert_eq!(css.len(), size);
    assert!(allowed(&css), "stays allowed");
    css
}

/// A value at the paren limit holding a payload it cannot parse, `payload` bytes.
fn paren_limit_value(payload: usize) -> String {
    let levels = 10;
    format!(
        "a{{width:{}x{}{}}}",
        "calc(".repeat(levels),
        " 1".repeat(payload / 2),
        ")".repeat(levels)
    )
}

/// As many `grid` values at the paren limit as `minify` accepts on a sheet of `size`.
fn grid_allowed(size: usize) -> String {
    let unit = format!("a{{grid:{}x{}}}", "calc(".repeat(10), ")".repeat(10));
    let most = MOST_RULES.min(size / unit.len());
    let copies = largest_allowed(most, |copies| padded(unit.repeat(copies), size));
    padded(unit.repeat(copies), size)
}

/// One `:has()` holding the whole sheet.
fn has_list(size: usize) -> String {
    let list = vec!["a"; (size - 10) / 2].join(",");
    padded(format!("a:has({list}){{}}"), size)
}

/// One `min()` holding the whole sheet, of values that do not compare.
fn uncompared_list(size: usize) -> String {
    let list = "nan,".repeat((size - 30) / 4);
    padded(format!("a{{rotate:min({list}nan)}}"), size)
}

/// ` + 1em + 1rem + ...`, 32 terms of distinct units.
fn distinct_units() -> String {
    [
        "em", "rem", "ex", "rex", "ch", "rch", "cap", "rcap", "ic", "ric", "lh", "rlh", "vw",
        "lvw", "svw", "dvw", "cqw", "vh", "lvh", "svh", "dvh", "cqh", "vi", "svi", "lvi", "dvi",
        "cqi", "vb", "svb", "lvb", "dvb", "cqb",
    ]
    .iter()
    .map(|unit| format!(" + 1{unit}"))
    .collect()
}

/// A sum of 32 distinct units and one `min()` holding the rest of the sheet.
fn sum_over_list(size: usize) -> String {
    let tail = distinct_units();
    let list = vec!["1% + 1vw"; (size - tail.len() - 30) / 9].join(",");
    padded(format!("a{{width:calc(min({list}){tail})}}"), size)
}

/// [`sum_over_list`] on a property that takes a bare length.
fn length_sum_over_list(size: usize) -> String {
    let tail = distinct_units();
    let list = vec!["1em + 1vw"; (size - tail.len() - 50) / 10].join(",");
    padded(
        format!("a{{border-top-width:calc(min({list}){tail})}}"),
        size,
    )
}

/// One `min()` holding the rest of the sheet, with a term before it that each of the
/// 30 after it merges with, in a `grid` value that is then tried again as text.
fn merges_beside_list(size: usize) -> String {
    let tail = " + 1px".repeat(30);
    let list = vec!["1em + 1vw"; (size - tail.len() - 40) / 10].join(",");
    padded(format!("a{{grid:calc(1px + min({list}){tail} x)}}"), size)
}

/// `a{width:calc((S) + (S) + ...)}` nested twice, `sums` to a level, where `S` starts
/// with a length and goes on with 31 functions that merge with nothing.
fn merging_sums(sums: usize, size: usize) -> String {
    let mut value = format!("1em{}", " + abs(1%)".repeat(31));
    for _ in 0..2 {
        value = vec![format!("({value})"); sums].join(" + ");
    }
    padded(format!("a{{width:calc({value})}}"), size)
}

/// One value holding the whole sheet.
fn paren_limit_payload(size: usize) -> String {
    padded(paren_limit_value(size - 80), size)
}

/// One value holding the longest payload `minify` accepts on a sheet of `size`.
fn paren_limit_allowed(size: usize) -> String {
    let payload = largest_allowed(size - 80, |payload| {
        padded(paren_limit_value(payload), size)
    });
    padded(paren_limit_value(payload), size)
}

fn shapes() -> Vec<(&'static str, String)> {
    vec![
        ("flat_chain_16k", flat_chain_16k()),
        ("sums_allowed_64k", sums_allowed(64 * 1024)),
        ("sums_allowed_1m", sums_allowed(1024 * 1024)),
        ("paren_limit_payload_64k", paren_limit_payload(64 * 1024)),
        ("paren_limit_payload_1m", paren_limit_payload(1024 * 1024)),
        ("paren_limit_allowed_64k", paren_limit_allowed(64 * 1024)),
        ("grid_allowed_64k", grid_allowed(64 * 1024)),
        ("grid_allowed_1m", grid_allowed(1024 * 1024)),
        ("has_list_64k", has_list(64 * 1024)),
        ("has_list_1m", has_list(1024 * 1024)),
        ("uncompared_list_64k", uncompared_list(64 * 1024)),
        ("uncompared_list_1m", uncompared_list(1024 * 1024)),
        ("sum_over_list_64k", sum_over_list(64 * 1024)),
        ("sum_over_list_1m", sum_over_list(1024 * 1024)),
        ("length_sum_over_list_64k", length_sum_over_list(64 * 1024)),
        ("length_sum_over_list_1m", length_sum_over_list(1024 * 1024)),
        ("merges_beside_list_64k", merges_beside_list(64 * 1024)),
        ("merges_beside_list_1m", merges_beside_list(1024 * 1024)),
        ("merging_sums_64k", merging_sums(8, 64 * 1024)),
        ("merging_sums_1m", merging_sums(32, 1024 * 1024)),
        ("real_theme", REAL_THEME.to_string()),
    ]
}

/// One group of every shape, on few samples for the ones past the limits and for the 1 MiB
/// ones, which take a second.
fn run_group(
    c: &mut Criterion,
    name: &str,
    shapes: &[(&'static str, String)],
    skip: &[&str],
    route: impl Fn(&str),
) {
    let mut group = c.benchmark_group(name);
    for (shape, css) in shapes {
        if skip.contains(shape) {
            continue;
        }
        let few = shape.starts_with("flat_chain")
            || shape.starts_with("paren_limit")
            || shape.ends_with("_1m");
        group.sample_size(if few { 10 } else { 50 });
        group.bench_with_input(BenchmarkId::from_parameter(shape), css, |b, css| {
            b.iter(|| route(css));
        });
    }
    group.finish();
}

fn bench_routes(c: &mut Criterion) {
    let shapes = shapes();
    run_group(c, "minify", &shapes, &[], |css| {
        black_box(minify(css));
    });
    let context = ScanContext {
        scope_selector: ".slot".into(),
        addon_id: "addon".into(),
    };
    let too_large_to_scan = ["sums_allowed_1m", "paren_limit_payload_1m"];
    run_group(c, "scan", &shapes, &too_large_to_scan, |css| {
        black_box(scan(css, &context));
    });
    run_group(c, "validate_svg_styles", &shapes, &[], |css| {
        black_box(validate_svg_styles(css));
    });
}

criterion_group!(benches, bench_routes);
criterion_main!(benches);
