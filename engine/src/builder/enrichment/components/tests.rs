use super::*;
use std::fs;
use tempfile::TempDir;

const STYLES: [&str; 4] = ["shadow", "polaroid", "editorial", "vintage"];

fn collapse(css: &str) -> String {
    css.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Runs the step for one theme whose figure config holds `style`.
async fn built_with_figure_style(style: &str) -> String {
    let tmp = TempDir::new().unwrap();
    let static_dir = tmp.path().join("out").join("static");
    fs::create_dir_all(&static_dir).unwrap();
    let style_path = static_dir.join("style.css");
    fs::write(&style_path, "").unwrap();
    let themes_dir = tmp.path().join("themes");
    fs::create_dir_all(&themes_dir).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "component",
        "figure",
        &serde_json::json!({ "style": style }),
    )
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
    let start = css.find("@layer sakka-settings").expect("settings layer");
    assert!(css[start..].contains(":is(.sakka-prose, .post-body) figure"), "{css}");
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
    for style in ["none", "", " polaroid", "polaroid ", "polaroid;", "../polaroid"] {
        assert_eq!(figure_style_css(style), "", "{style:?}");
    }
}

#[test]
fn figure_style_css_stays_inside_prose_and_leaves_named_figures_alone() {
    for style in STYLES {
        let css = figure_style_css(style);
        for selector in css.lines().filter_map(|rule| rule.split(" {").next()) {
            assert!(selector.starts_with(":is(.sakka-prose, .post-body) figure:not("), "{selector}");
            for other in STYLES {
                assert!(selector.contains(&format!(".figure-{other}")), "{selector}");
                assert!(selector.contains(&format!(".sakka-figure--{other}")), "{selector}");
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
