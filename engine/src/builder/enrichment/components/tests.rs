use super::*;
use std::collections::BTreeSet;
use std::fs;
use tempfile::TempDir;

const STYLES: [&str; 4] = ["shadow", "polaroid", "editorial", "vintage"];

fn collapse(css: &str) -> String {
    css.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Runs the step for one theme whose figure config holds `style`.
async fn built_with_figure_style(style: &str) -> String {
    built_with_component("figure", serde_json::json!({ "style": style })).await
}

/// Runs the step for one theme with one component's stored config.
async fn built_with_component(component: &str, config: serde_json::Value) -> String {
    let tmp = TempDir::new().unwrap();
    let static_dir = tmp.path().join("out").join("static");
    fs::create_dir_all(&static_dir).unwrap();
    let style_path = static_dir.join("style.css");
    fs::write(&style_path, "").unwrap();
    let themes_dir = tmp.path().join("themes");
    fs::create_dir_all(&themes_dir).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_configs::set(&pool, "vanilla-base", "component", component, &config)
        .await
        .unwrap();
    append_component_vars(&tmp.path().join("out"), &themes_dir, &pool, "vanilla-base")
        .await
        .unwrap();
    fs::read_to_string(style_path).unwrap()
}

#[tokio::test]
async fn figure_style_setting_is_written_to_the_stylesheet() {
    let css = built_with_figure_style("polaroid").await;
    assert!(css.contains("transform: rotate(-1deg)"), "{css}");
    let rule = css
        .find(":is(.sakka-prose, .post-body) figure")
        .expect("figure rule");
    let start = css.rfind("@layer sakka-settings").expect("settings layer");
    let open = start + css[start..].find('{').expect("layer block");
    let mut depth = 0;
    let end = css[open..]
        .char_indices()
        .find_map(|(i, c)| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            (depth == 0).then_some(open + i)
        })
        .expect("layer block ends");
    assert!(start < rule, "{css}");
    let last = css.rfind("rotate(-1deg)").expect("polaroid rule");
    assert!(
        last < end,
        "the figure rules must end inside the layer: {css}"
    );
}

#[tokio::test]
async fn a_stored_figure_style_outside_the_registry_gives_no_style() {
    for style in ["none", "", "POLAROID", "polaroid}body{display:none}.x{"] {
        let css = built_with_figure_style(style).await;
        assert!(!css.contains("figure"), "{style}: {css}");
        assert!(!css.contains("display:none"), "{style}: {css}");
    }
}

#[test]
fn figure_style_css_only_answers_to_the_style_names() {
    for style in STYLES {
        assert!(!figure_style_css(style).is_empty(), "{style}");
    }
    for style in [
        "none",
        "",
        " polaroid",
        "polaroid ",
        "polaroid;",
        "../polaroid",
    ] {
        assert_eq!(figure_style_css(style), "", "{style:?}");
    }
}

#[test]
fn figure_style_css_stays_inside_prose_and_leaves_named_figures_alone() {
    for style in STYLES {
        let css = figure_style_css(style);
        for selector in css.lines().filter_map(|rule| rule.split(" {").next()) {
            assert!(
                selector.starts_with(":is(.sakka-prose, .post-body) figure:not("),
                "{selector}"
            );
            for other in STYLES {
                assert!(selector.contains(&format!(".figure-{other}")), "{selector}");
                assert!(
                    selector.contains(&format!(".sakka-figure--{other}")),
                    "{selector}"
                );
            }
        }
    }
}

#[test]
fn figure_style_css_parses_clean() {
    for style in STYLES {
        let result = sakka_css::minify(&figure_style_css(style));
        assert!(result.warnings.is_empty(), "{style}: {:?}", result.warnings);
    }
}

#[test]
fn figure_style_css_has_single_spaces_and_one_rule_per_line() {
    for (style, rules) in FIGURE_STYLES {
        for (suffix, declarations) in *rules {
            assert_eq!(*declarations, collapse(declarations), "{style}{suffix}");
        }
        assert_eq!(
            figure_style_css(style).lines().count(),
            rules.len(),
            "{style}"
        );
    }
}

#[test]
fn vintage_keeps_its_frame_without_the_theme_tokens() {
    let css = figure_style_css("vintage");
    let uses: Vec<&str> = css.split("var(--color-vintage-").skip(1).collect();
    assert_eq!(uses.len(), 5, "{css}");
    for rest in uses {
        let value = rest.split(')').next().unwrap_or_default();
        assert!(value.contains(", #"), "no fallback in {value}: {css}");
    }
}

/// The API accepts a name, the registry documents it and the build writes it.
#[test]
fn figure_style_names_agree_everywhere() {
    let table: BTreeSet<&str> = FIGURE_STYLES.iter().map(|(name, _)| *name).collect();
    let api: BTreeSet<&str> = crate::api::components::enum_variants("figure", "style")
        .iter()
        .copied()
        .filter(|name| *name != "none")
        .collect();
    let registry: BTreeSet<&str> = sakka_css::standard::standard()
        .object("figure")
        .expect("figure is declared")
        .variants
        .iter()
        .map(|variant| variant.name.as_str())
        .collect();
    assert_eq!(table, api);
    assert_eq!(table, registry);
}

#[tokio::test]
async fn hidden_compare_labels_hide_under_both_names() {
    let css = built_with_component("compare", serde_json::json!({ "show_labels": "false" })).await;
    assert!(
        css.contains(".compare-label, .sakka-compare-label { display: none !important; }"),
        "{css}"
    );
}

/// The `.figure-*` rules of a stylesheet, as (style, what follows the name).
fn figure_rules_in(css: &str) -> BTreeSet<(String, String)> {
    let mut rules = BTreeSet::new();
    for chunk in css.split('}') {
        let Some((prelude, _)) = chunk.split_once('{') else {
            continue;
        };
        let selector = prelude.rsplit("*/").next().unwrap_or(prelude).trim();
        let first = selector.split(',').next().unwrap_or_default();
        if let Some(rest) = first.strip_prefix(".figure-") {
            let end = rest
                .find(|c: char| !c.is_ascii_lowercase())
                .unwrap_or(rest.len());
            rules.insert((rest[..end].to_string(), rest[end..].to_string()));
        }
    }
    rules
}

#[test]
fn the_theme_stylesheet_has_no_figure_rules_the_table_lacks() {
    let post_css = collapse(include_str!(
        "../../../../scaffold/themes/vanilla-base/static/style/post.css"
    ));
    let table: BTreeSet<(String, String)> = FIGURE_STYLES
        .iter()
        .flat_map(|(style, rules)| {
            rules
                .iter()
                .map(|(suffix, _)| (style.to_string(), suffix.to_string()))
        })
        .collect();
    assert_eq!(figure_rules_in(&post_css), table);
}

/// The theme stylesheet holds the same styles for figures that name one.
#[test]
fn figure_styles_match_the_theme_stylesheet() {
    let post_css = collapse(include_str!(
        "../../../../scaffold/themes/vanilla-base/static/style/post.css"
    ));
    for (style, rules) in FIGURE_STYLES {
        for (suffix, declarations) in *rules {
            let rule = format!(
                ".figure-{style}{suffix}, .sakka-figure--{style}{suffix} {{ {} }}",
                collapse(declarations)
            );
            assert!(post_css.contains(&rule), "post.css lacks {rule}");
        }
    }
}
