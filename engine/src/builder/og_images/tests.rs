use super::*;

/// `terminal` and vanilla-base as the scaffold ships them, in a new themes folder.
fn terminal_themes(tmp: &std::path::Path) {
    let scaffold = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/themes");
    for theme in ["vanilla-base", "terminal"] {
        crate::commands::copy_dir_recursive(&scaffold.join(theme), &tmp.join(theme)).unwrap();
    }
}

#[test]
fn og_theme_colors_follow_the_tokens_before_and_after_a_card_edit() {
    let tmp = tempfile::TempDir::new().unwrap();
    terminal_themes(tmp.path());
    let colors = |theme| {
        let colors = theme_colors(tmp.path(), theme);
        (colors.bg, colors.fg, colors.accent)
    };
    let terminal = (
        "#0d100e".to_string(),
        "#cfe5d3".to_string(),
        "#7fdc8a".to_string(),
    );
    assert_eq!(colors("terminal"), terminal, "unedited");

    let edit = sakka_content::render::theme_css::upsert_style_block(
        tmp.path(),
        "terminal",
        "sakka-card",
        "glass",
        ".space-card--glass {}",
    )
    .unwrap();
    let static_dir = tmp.path().join("terminal/static");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join(&edit.file), &edit.css).unwrap();

    assert_eq!(colors("terminal"), terminal, "edited");
}

/// A variable the tokens do not set keeps the value the stylesheet gives it.
#[test]
fn og_theme_colors_fall_back_per_variable() {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("mine");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::write(
        theme.join("static/style.css"),
        ":root {\n    --bg: #010203;\n    --fg: #040506;\n}\n",
    )
    .unwrap();
    std::fs::write(
        theme.join("tokens.json"),
        r##"{ "color": { "paper": { "$type": "color", "$value": "#0a0b0c", "$extensions": { "sakka": { "cssVar": "--bg" } } } } }"##,
    )
    .unwrap();

    let colors = theme_colors(tmp.path(), "mine");

    assert_eq!(colors.bg, "#0a0b0c", "from the tokens");
    assert_eq!(colors.fg, "#040506", "from the stylesheet");
    assert_eq!(
        colors.accent,
        og::ThemeColors::default().accent,
        "the default"
    );
}

#[test]
fn og_theme_colors_come_from_imported_files() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = tmp.path().join("mine/static");
    std::fs::create_dir_all(static_dir.join("style")).unwrap();
    std::fs::write(
        static_dir.join("style.css"),
        "@layer theme;\n@import url(\"style/base.css\") layer(theme);\n",
    )
    .unwrap();
    std::fs::write(
        static_dir.join("style/base.css"),
        ":root {\n    --bg: #010203;\n    --fg: #040506;\n    --accent: #070809;\n}\n",
    )
    .unwrap();
    let colors = theme_colors(tmp.path(), "mine");
    assert_eq!(
        (
            colors.bg.as_str(),
            colors.fg.as_str(),
            colors.accent.as_str()
        ),
        ("#010203", "#040506", "#070809")
    );
}
