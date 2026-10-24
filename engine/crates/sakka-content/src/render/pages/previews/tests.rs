use super::*;

fn scaffold_themes_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes")
}

const THEME: &str = "vanilla-base";

/// The theme's stylesheet is inlined as the build publishes it: its local
/// imports bundled in, so the tile needs no request for `interactions.css`.
fn assert_inlines_interaction_styles(html: &str, tile: &str) {
    assert!(html.contains(".figure-lightbox"), "{tile} tile");
    assert!(!html.contains("interactions.css"), "{tile} tile");
}

/// Style picker tiles inline the theme's stylesheet. An `@import` left in it
/// would resolve against the tile's own `/api/themes/...` URL, a route that
/// does not exist, so interaction styles would never load in a tile.
#[test]
fn style_tiles_inline_interaction_styles() {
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
        assert_inlines_interaction_styles(&html, tile);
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
    assert_inlines_interaction_styles(&html, "card editor");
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
    assert_inlines_interaction_styles(&html, "section editor");
    assert!(html.contains("url(/static/themes/vanilla-base/img/wip.png)"));
}
