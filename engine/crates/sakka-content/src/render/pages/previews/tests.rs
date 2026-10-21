use super::*;

fn scaffold_themes_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
}

const THEME: &str = "vanilla-base";
const INTERACTIONS: &str =
    r#"@import url("/static/themes/vanilla-base/interactions.css") layer(theme);"#;

/// Style picker tiles inline the theme's source stylesheet. Its relative
/// `@import` resolved against the tile's own `/api/themes/...` URL, a route
/// that does not exist, so interaction styles never loaded in a tile.
#[test]
fn style_tiles_import_interaction_styles_from_the_published_theme() {
    let themes = scaffold_themes_dir();
    let hero = theme_hero_styles(&themes, THEME).remove(0).0;
    let decorator = theme_hero_decorators(&themes, THEME).remove(0).0;
    for (tile, html) in [
        (
            "card",
            render_card_style_preview(&themes, THEME, "dominant").unwrap(),
        ),
        (
            "section",
            render_section_style_preview(&themes, THEME, "grid").unwrap(),
        ),
        (
            "hero",
            render_hero_style_preview(&themes, THEME, &hero).unwrap(),
        ),
        (
            "decorator",
            render_hero_decorator_preview(&themes, THEME, &decorator).unwrap(),
        ),
    ] {
        assert!(html.contains(INTERACTIONS), "{tile} tile");
        assert!(!html.contains(r#"url("interactions.css")"#), "{tile} tile");
        // Same-document filter references stay local to the tile.
        assert!(html.contains(r##"url("#sakka-goo")"##), "{tile} tile");
    }
}

/// Unsaved card and section CSS is saved into the theme's stylesheet, so its
/// relative URLs resolve against the published theme directory as well.
#[test]
fn editor_previews_resolve_unsaved_css_against_the_published_theme() {
    let themes = scaffold_themes_dir();
    let card = theme_card_spec(&themes, THEME, "dominant").unwrap();
    let html = render_card_preview_adhoc(
        &themes,
        THEME,
        "wip",
        &card,
        ".space-card--wip{background:url(img/wip.png)}",
    )
    .unwrap();
    assert!(html.contains(INTERACTIONS));
    assert!(html.contains("url(/static/themes/vanilla-base/img/wip.png)"));

    let section = theme_section_spec(&themes, THEME, "grid").unwrap();
    let html = render_section_preview_adhoc(
        &themes,
        THEME,
        "wip",
        &section,
        ".section--wip{background:url(img/wip.png)}",
    )
    .unwrap();
    assert!(html.contains(INTERACTIONS));
    assert!(html.contains("url(/static/themes/vanilla-base/img/wip.png)"));
}
