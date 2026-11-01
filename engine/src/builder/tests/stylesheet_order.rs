//! The order of cascade layers in the published stylesheet.

use super::*;

const LAYER_ORDER: &str = "@layer theme, sakka-tokens, sakka-settings, sakka-reader;";

/// The prelude of the outermost block holding `needle` in `css`
/// (`@layer sakka-tokens`, `:root`), or None when `needle` sits outside
/// every block. Comments and strings are skipped.
pub(super) fn outermost_block(css: &str, needle: &str) -> Option<String> {
    let at = css
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} missing from:\n{css}"));
    let bytes = css.as_bytes();
    let (mut depth, mut i, mut start, mut prelude) = (0usize, 0usize, 0usize, String::new());
    while i < at {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = css[i + 2..]
                    .find("*/")
                    .map_or(css.len(), |end| i + 2 + end + 2);
                if depth == 0 {
                    start = i;
                }
                continue;
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < bytes.len() && bytes[i] != q {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' => {
                if depth == 0 {
                    prelude = css[start..i].trim().to_owned();
                }
                depth += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    start = i + 1;
                }
            }
            b';' if depth == 0 => start = i + 1,
            _ => {}
        }
        i += 1;
    }
    (depth > 0).then_some(prelude)
}

/// The first statement of `css`, without comments or whitespace, so a
/// minified stylesheet reads the same as its source.
fn first_statement(css: &str) -> String {
    let mut rest = css.trim_start();
    while let Some(after) = rest.strip_prefix("/*") {
        rest = after[after.find("*/").map_or(after.len(), |end| end + 2)..].trim_start();
    }
    let end = rest.find(';').map_or(rest.len(), |end| end + 1);
    rest[..end].split_whitespace().collect()
}

#[test]
fn layer_order_is_declared_first() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let out_dir = tmp.path().join("out");

    copy_theme_static_assets(
        &tmp.path().join("themes"),
        &out_dir,
        "vanilla-base",
        &["vanilla-base"],
    )
    .unwrap();

    for style in [
        out_dir.join("static").join("style.css"),
        out_dir
            .join("static")
            .join("themes")
            .join("vanilla-base")
            .join("style.css"),
    ] {
        let css = fs::read_to_string(&style).unwrap();
        assert_eq!(
            first_statement(&css),
            first_statement(LAYER_ORDER),
            "{}",
            style.display()
        );
        // The reader settings are bundled into their own layer.
        assert_eq!(
            outermost_block(&css, ":root[data-font=\"serif\"]").as_deref(),
            Some("@layer sakka-reader"),
        );
        // The base theme's own rules sit in the `theme.base` sublayer, so a
        // skin's rules, directly in `theme`, beat them at any specificity.
        for marker in [
            ".post-header h1, .sakka-post-title {",
            ".site-header {",
            ".space-card--chapter .card-media {",
        ] {
            assert_eq!(
                outermost_block(&css, marker).as_deref(),
                Some("@layer theme.base"),
                "{marker}"
            );
        }
    }
}

#[test]
fn identity_tokens_and_skin_are_layered() {
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("skinned");
    fs::create_dir_all(&theme_dir).unwrap();
    fs::write(
        theme_dir.join("tokens.json"),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/tokens.json"
        )),
    )
    .unwrap();
    fs::write(theme_dir.join("identity.css"), ".skin-marker{color:red}").unwrap();
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("style.css"), format!("{LAYER_ORDER}\n")).unwrap();

    inject_theme_identity(&themes_dir, "skinned", &out_dir).unwrap();

    let css = fs::read_to_string(out_dir.join("style.css")).unwrap();
    assert_eq!(
        outermost_block(&css, ".skin-marker").as_deref(),
        Some("@layer theme")
    );
    assert_eq!(
        outermost_block(&css, "--leading:").as_deref(),
        Some("@layer sakka-tokens")
    );
    // The dark token values are layered too.
    assert_eq!(
        outermost_block(&css, "--bg: #141414").as_deref(),
        Some("@layer sakka-tokens")
    );
}

/// Build the scaffold site with one custom CSS snippet and cards set to
/// `cards_depth`, and return the built default stylesheet.
async fn built_default_style(cards_depth: Option<&str>) -> String {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::SITE_CUSTOM_SNIPPETS,
        &serde_json::json!([
            {"id":"css","name":"Custom","type":"css","enabled":true,"code":".custom-marker{color:red}","sort_order":0}
        ])
        .to_string(),
    )
    .await
    .unwrap();
    if let Some(depth) = cards_depth {
        sakka_db::theme_configs::set(
            &pool,
            "vanilla-base",
            "component",
            "cards",
            &serde_json::json!({ "depth": depth }),
        )
        .await
        .unwrap();
    }
    let out_dir = tmp.path().join("public");
    crate::builder::BuildQueue::new(tmp.path().to_path_buf(), out_dir.clone(), pool)
        .build()
        .await
        .unwrap();
    let snapshot = crate::publication::Snapshot::open(&out_dir).unwrap();
    fs::read_to_string(snapshot.path().join("static").join("style.css")).unwrap()
}

#[tokio::test]
async fn tokens_and_settings_are_layered() {
    let css = built_default_style(None).await;

    assert_eq!(first_statement(&css), first_statement(LAYER_ORDER));
    // The token block.
    assert_eq!(
        outermost_block(&css, "--leading:").as_deref(),
        Some("@layer sakka-tokens")
    );
    // The layout and component variables.
    assert_eq!(
        outermost_block(&css, "--post-width:").as_deref(),
        Some("@layer sakka-settings")
    );
    assert_eq!(
        outermost_block(&css, "--spoiler-blur:").as_deref(),
        Some("@layer sakka-settings")
    );
    // Custom CSS comes after them, outside every layer.
    assert_eq!(outermost_block(&css, ".custom-marker"), None);
    assert!(css.rfind("@layer sakka-settings") < css.find(".custom-marker"));
}

#[tokio::test]
async fn dark_mode_card_shadows_follow_the_cards_depth() {
    let css = built_default_style(Some("elevated")).await;

    let settings = &css[css.find("/* component vars").expect("component vars")..];
    let settings = &settings[..settings.find("/* custom css */").unwrap_or(settings.len())];
    // Light values on the root, dark values under both dark selectors.
    assert!(
        settings.contains("--shadow: 0 2px 8px rgb(0 0 0 / 12%);"),
        "{settings}"
    );
    for dark in [
        "[data-theme=\"dark\"] {",
        "@media (prefers-color-scheme: dark) {",
        ":root:not([data-theme=\"light\"]) {",
    ] {
        assert!(settings.contains(dark), "{dark} missing from:\n{settings}");
    }
    assert!(
        settings.contains("--shadow: 0 2px 8px rgb(0 0 0 / 40%);"),
        "{settings}"
    );
    assert!(
        settings.contains("--shadow-lg: 0 8px 24px rgb(0 0 0 / 50%);"),
        "{settings}"
    );
}

#[test]
fn linked_theme_stylesheets_are_bundled_into_the_theme_layer() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let out_dir = tmp.path().join("out");

    copy_theme_static_assets(
        &tmp.path().join("themes"),
        &out_dir,
        "vanilla-base",
        &["vanilla-base"],
    )
    .unwrap();

    let css = fs::read_to_string(out_dir.join("static").join("style.css")).unwrap();
    // contact-icons.css, card-animations.css and highlight.min.css.
    for marker in [".contact-icon {", "@keyframes fx-drift", ".hljs{"] {
        assert_eq!(
            outermost_block(&css, marker).as_deref(),
            Some("@layer theme"),
            "{marker}"
        );
    }
    // The pages no longer link them on their own.
    for template in ["base.html", "post.html", "wiki_page.html"] {
        let html = fs::read_to_string(
            tmp.path()
                .join("themes")
                .join("vanilla-base")
                .join(template),
        )
        .unwrap();
        for sheet in [
            "contact-icons.css",
            "card-animations.css",
            "highlight.min.css",
        ] {
            assert!(!html.contains(sheet), "{template} still links {sheet}");
        }
    }
}

/// A theme copied before the base theme used layers has an entry style.css
/// without any `@layer`. Its unlayered `:root` values would beat the layered
/// tokens, so the build puts it in the theme layer.
#[test]
fn an_unlayered_theme_stylesheet_is_built_into_the_theme_layer() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let themes_dir = tmp.path().join("themes");
    let child = themes_dir.join("old-copy");
    fs::create_dir_all(child.join("static")).unwrap();
    fs::write(
        child.join("theme.toml"),
        "name = \"Old copy\"\ninherits = \"vanilla-base\"\n",
    )
    .unwrap();
    fs::write(
        child.join("tokens.json"),
        r##"{ "color": { "accent": { "$type": "color", "$value": "#c0ffee", "$extensions": { "sakka": { "cssVar": "--accent" } } } } }"##,
    )
    .unwrap();
    fs::write(
        child.join("static").join("style.css"),
        ":root { --accent: #123456; }\n",
    )
    .unwrap();
    let out_dir = tmp.path().join("out");

    copy_theme_static_assets(
        &themes_dir,
        &out_dir,
        "vanilla-base",
        &["vanilla-base", "old-copy"],
    )
    .unwrap();

    let css = fs::read_to_string(
        out_dir
            .join("static")
            .join("themes")
            .join("old-copy")
            .join("style.css"),
    )
    .unwrap();
    assert_eq!(
        outermost_block(&css, "--accent: #123456").as_deref(),
        Some("@layer theme"),
        "{css}"
    );
    assert_eq!(
        outermost_block(&css, "--accent: #c0ffee").as_deref(),
        Some("@layer sakka-tokens"),
        "{css}"
    );
}

/// A copy of the layered base theme with overrides appended outside any
/// layer, as its header comment once invited: the overrides go into the
/// theme layer, so the tokens and saved edits still apply over them.
#[test]
fn rules_appended_to_a_layered_copy_are_built_into_the_theme_layer() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let themes_dir = tmp.path().join("themes");
    let copy = themes_dir.join("layered-copy");
    fs::create_dir_all(copy.join("static")).unwrap();
    fs::write(copy.join("theme.toml"), r#"name = "Layered copy""#).unwrap();
    let entry = r#"@layer theme;
@layer theme { .copied-rule { color: red; } }
:root { --radius: 4px; }
"#;
    fs::write(copy.join("static").join("style.css"), entry).unwrap();
    let out_dir = tmp.path().join("out");

    copy_theme_static_assets(
        &themes_dir,
        &out_dir,
        "vanilla-base",
        &["vanilla-base", "layered-copy"],
    )
    .unwrap();

    let css = fs::read_to_string(
        out_dir
            .join("static")
            .join("themes")
            .join("layered-copy")
            .join("style.css"),
    )
    .unwrap();
    assert_eq!(
        outermost_block(&css, ".copied-rule").as_deref(),
        Some("@layer theme"),
        "{css}"
    );
    assert_eq!(
        outermost_block(&css, "--radius: 4px").as_deref(),
        Some("@layer theme"),
        "{css}"
    );
}
