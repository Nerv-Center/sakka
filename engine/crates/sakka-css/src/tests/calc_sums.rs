//! Output of `calc()` values that add two sums together.

use super::*;

fn on_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

const SUMS: &[(&str, &str)] = &[
    (
        "a{width:calc((1px + 1vw) + (1em + 1ex))}",
        "a{width:calc(1px + 1vw + 1em + 1ex)}",
    ),
    (
        "a{width:calc(calc(1px + 1vw) + calc(1em + 1ex))}",
        "a{width:calc(1px + 1vw + 1em + 1ex)}",
    ),
    (
        "a{width:calc((1px + 1vw) - (1em + 1ex))}",
        "a{width:calc(1px + 1vw + -1em - 1ex)}",
    ),
    (
        "a{width:calc((1px + 1vw) + (2px + 2vw))}",
        "a{width:calc(1px + 1vw + 2px + 2vw)}",
    ),
    (
        "a{width:calc((1px + 2%) + (1em + 3%))}",
        "a{width:calc(1px + 2% + 1em + 3%)}",
    ),
    (
        "a{border-top-width:calc((1px + 1vw) + (1em + 1ex))}",
        "a{border-top-width:calc(1px + 1vw + 1em + 1ex)}",
    ),
    (
        "a{border-top-width:calc((1px + 1vw) - (1em + 1ex))}",
        "a{border-top-width:calc(1px + 1vw + -1em - 1ex)}",
    ),
    (
        "a{letter-spacing:calc((1px + 1vw) + (2px + 2vw))}",
        "a{letter-spacing:calc(1px + 1vw + 2px + 2vw)}",
    ),
];

#[test]
fn sums_of_sums_keep_every_term() {
    on_small_stack(|| {
        for (css, expected) in SUMS {
            let out = minify(css);
            assert_eq!(out.css, *expected, "{css}");
            assert!(out.warnings.is_empty(), "{css}: {:?}", out.warnings);
        }
    });
}

/// The scan output differs from `minify`: scoping re-parses its own output, and the
/// second parse reads a flat sum, so `+ -1em` is one more term, which prints with
/// ` - `, and terms that merge do.
#[test]
fn sums_of_sums_pass_the_page_css_scan() {
    on_small_stack(|| {
        for (css, value) in [
            (
                "a{width:calc((1px + 1vw) + (1em + 1ex))}",
                "calc(1px + 1vw + 1em + 1ex)",
            ),
            (
                "a{width:calc(calc(1px + 1vw) + calc(1em + 1ex))}",
                "calc(1px + 1vw + 1em + 1ex)",
            ),
            (
                "a{width:calc((1px + 1vw) - (1em + 1ex))}",
                "calc(1px + 1vw - 1em - 1ex)",
            ),
            (
                "a{width:calc((1px + 1vw) + (2px + 2vw))}",
                "calc(3px + 3vw)",
            ),
            (
                "a{width:calc((1px + 2%) + (1em + 3%))}",
                "calc(1px + 5% + 1em)",
            ),
        ] {
            let r = scan(css, &ctx());
            assert!(!r.rejected, "{css}");
            let scoped = r.scoped_css.expect("scoped css");
            assert!(scoped.contains(value), "{scoped} should contain {value}");
        }
    });
}

#[test]
fn sums_of_sums_pass_the_svg_style_check() {
    on_small_stack(|| {
        for (css, _) in SUMS {
            assert!(validate_svg_styles(css), "{css}");
        }
        assert!(validate_svg_styles(
            "svg {width:calc((1px + 1vw) + (1em + 1ex))}"
        ));
    });
}

const MERGES: &[(&str, &str)] = &[
    ("calc(1em + abs(1vw + 1ex) - 1em)", "calc(abs(1vw + 1ex))"),
    ("calc(1px + 1vw + 2px)", "calc(3px + 1vw)"),
    (
        "calc((1px + 1vw) + (2px + 2vw))",
        "calc(1px + 1vw + 2px + 2vw)",
    ),
];

#[test]
fn single_terms_merge_into_a_sum_and_sums_stay_side_by_side() {
    on_small_stack(|| {
        for property in ["width", "border-top-width"] {
            for (value, expected) in MERGES {
                let out = minify(&format!("a{{{property}:{value}}}"));
                assert_eq!(out.css, format!("a{{{property}:{expected}}}"));
            }
        }
        assert_eq!(
            minify("a{width:calc(1em + abs(1%) - 1em)}").css,
            "a{width:calc(abs(1%))}"
        );
    });
}

#[test]
fn a_percentage_calc_that_does_not_reduce_stays_as_written() {
    on_small_stack(|| {
        for css in [
            "a{opacity:calc(max(2 + 1.5 * 2% / 2))}",
            "a{color:rgb(calc(2% / 2 + min(2,1%)) 0 0)}",
        ] {
            let out = minify(css);
            assert_eq!(out.css, css);
            assert!(out.warnings.is_empty(), "{css}: {:?}", out.warnings);
        }
    });
}

const UNREDUCED_NUMBERS: &[&str] = &[
    "a{flex-grow:calc((1 + min(1, nan)) + (1 + min(1, nan)))}",
    "a{opacity:calc((1 + min(1, nan)) + (1 + min(1, nan)))}",
    "a{flex-grow:calc((1 + min(1, nan)) - (1 + min(1, nan)))}",
    "a{width:calc(sqrt((1 + min(1, nan)) + (1 + min(1, nan))) * 1px)}",
    "a{flex-grow:calc(1 + min(1, nan))}",
];

#[test]
fn a_number_calc_that_does_not_reduce_stays_as_written() {
    on_small_stack(|| {
        for css in UNREDUCED_NUMBERS {
            let out = minify(css);
            assert_eq!(out.css, *css);
            assert!(out.warnings.is_empty(), "{css}: {:?}", out.warnings);

            let r = scan(css, &ctx());
            assert!(!r.rejected, "{css}");
            let value = css.trim_start_matches("a{").trim_end_matches('}');
            let (name, calc) = value.split_once(':').unwrap();
            let scoped = r.scoped_css.expect("scoped css");
            assert!(scoped.contains(&format!("{name}: {calc};")), "{scoped}");

            assert!(validate_svg_styles(css), "{css}");
        }
    });
}
