use super::*;

use crate::render::pages::{read_card_css, read_hero_css, read_section_css};

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn theme_css_inlines_imports_from_the_theme_chain() {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = tmp.path().join("base/static");
    let child = tmp.path().join("child/static");
    write(
        &base.join("style.css"),
        "@layer theme;\n@import url(\"style/cards.css\") layer(theme);\n@import url(\"extra.css\") layer(theme);\n",
    );
    write(&base.join("style/cards.css"), ".card { color: blue; }");
    write(&base.join("extra.css"), ".extra { color: green; }");
    // A later folder in the chain wins, as when the builder overlays it.
    write(&child.join("style/cards.css"), ".card { color: red; }");

    let css = read_bundled_theme_css(&base, &[base.clone(), child.clone()]).unwrap();
    assert!(css.contains(".card { color: red; }"), "{css}");
    assert!(!css.contains("color: blue"), "{css}");
    assert!(css.contains(".extra { color: green; }"), "{css}");
    assert!(!css.contains("@import"), "{css}");
}

#[test]
fn theme_css_reports_a_missing_import() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("static");
    write(
        &dir.join("style.css"),
        "@import url(\"style/gone.css\") layer(theme);",
    );
    let error = read_bundled_theme_css(&dir, std::slice::from_ref(&dir)).unwrap_err();
    assert_eq!(
        error.downcast_ref::<sakka_css::imports::ImportError>(),
        Some(&sakka_css::imports::ImportError::Missing(
            "style/gone.css".into()
        )),
    );
}

#[test]
fn theme_css_marker_blocks_are_found_in_imported_files() {
    let themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
    // The lightbox rules live in an imported file today; once the split moves
    // card, section and hero blocks into style/, the same holds for them.
    let css = read_bundled_theme_css(
        &themes.join("vanilla-base/static"),
        &[themes.join("vanilla-base/static")],
    )
    .unwrap();
    assert!(
        css.contains(".figure-lightbox"),
        "interactions.css is inlined"
    );

    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = tmp.path().join("mine/static");
    write(
        &static_dir.join("style.css"),
        "@layer theme;\n@import url(\"style/blocks.css\") layer(theme);\n",
    );
    write(
        &static_dir.join("style/blocks.css"),
        "/* >>> sakka-card:plain */\n.space-card--plain { color: red; }\n/* <<< sakka-card:plain */\n\
         /* >>> sakka-section:rows */\n.section--rows { gap: 1px; }\n/* <<< sakka-section:rows */\n\
         /* >>> sakka-hero:wide */\n.hero--wide { inset: 0; }\n/* <<< sakka-hero:wide */\n",
    );
    assert_eq!(
        read_card_css(tmp.path(), "mine", "plain"),
        ".space-card--plain { color: red; }"
    );
    assert_eq!(
        read_section_css(tmp.path(), "mine", "rows"),
        ".section--rows { gap: 1px; }"
    );
    assert_eq!(
        read_hero_css(tmp.path(), "mine", "wide"),
        ".hero--wide { inset: 0; }"
    );
}

/// The theme editor writes a saved card into the theme's own `style.css`. When
/// a copy of the same block also sits in an imported file, the saved one is
/// what the editor must read back (it is also the one that wins the cascade).
#[test]
fn theme_css_own_block_wins_over_an_imported_copy() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = tmp.path().join("mine/static");
    write(
        &static_dir.join("style.css"),
        "@layer theme;\n@import url(\"style/cards.css\") layer(theme);\n\
         /* >>> sakka-card:plain */\n.space-card--plain { color: green; }\n/* <<< sakka-card:plain */\n",
    );
    write(
        &static_dir.join("style/cards.css"),
        "/* >>> sakka-card:plain */\n.space-card--plain { color: red; }\n/* <<< sakka-card:plain */\n",
    );
    assert_eq!(
        read_card_css(tmp.path(), "mine", "plain"),
        ".space-card--plain { color: green; }"
    );
}

/// The builder skips symlinks when it copies a theme's `static/`, so a link
/// cannot publish a file from outside the theme. Bundling must not either.
#[test]
fn theme_css_does_not_follow_symlinks_out_of_the_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let secret = tmp.path().join("secret.css");
    write(&secret, ".secret { content: \"outside\"; }");
    let static_dir = tmp.path().join("mine/static");
    write(
        &static_dir.join("style.css"),
        "@import url(\"style/link.css\") layer(theme);\n.own {}\n",
    );
    std::fs::create_dir_all(static_dir.join("style")).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&secret, static_dir.join("style/link.css"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&secret, static_dir.join("style/link.css"));
    if linked.is_err() {
        eprintln!("skipped: this system does not allow creating symlinks");
        return;
    }
    let error = read_bundled_theme_css(&static_dir, std::slice::from_ref(&static_dir)).unwrap_err();
    assert_eq!(
        error.downcast_ref::<sakka_css::imports::ImportError>(),
        Some(&sakka_css::imports::ImportError::Missing(
            "style/link.css".into()
        )),
    );
}

/// The fallback that serves an unbundlable `style.css` as written must not
/// follow a link out of the theme either.
#[test]
fn theme_style_fallback_does_not_follow_a_symlink_out_of_the_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let secret = tmp.path().join("secret.css");
    write(&secret, ".secret { content: \"outside\"; }");
    let static_dir = tmp.path().join("themes/mine/static");
    std::fs::create_dir_all(&static_dir).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&secret, static_dir.join("style.css"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&secret, static_dir.join("style.css"));
    if linked.is_err() {
        eprintln!("skipped: this system does not allow creating symlinks");
        return;
    }
    let css = read_theme_style(&tmp.path().join("themes"), "mine");
    assert!(
        !css.as_deref().unwrap_or_default().contains(".secret"),
        "{css:?}"
    );
}

// ── Writing marker blocks into a theme's own files ─────────────────

/// A theme laid out like a copy of vanilla-base after the split: style.css
/// only imports, and the blocks live in style/cards.css and style/sections.css.
fn split_theme(dir: &Path) {
    write(
        &dir.join("style.css"),
        "@layer theme;\n@import url(\"style/base.css\") layer(theme);\n\
         @import url(\"style/cards.css\") layer(theme);\n\
         @import url(\"style/sections.css\") layer(theme);\n",
    );
    write(&dir.join("style/base.css"), ":root { --a: 1; }\n");
    write(
        &dir.join("style/cards.css"),
        "/* >>> sakka-card:glass */\n.space-card--glass { min-height: 16rem; }\n/* <<< sakka-card:glass */\n",
    );
    write(
        &dir.join("style/sections.css"),
        "/* >>> sakka-section:grid */\n.section--grid { gap: 1rem; }\n/* <<< sakka-section:grid */\n",
    );
}

#[test]
fn style_block_edits_go_to_the_file_that_holds_the_block() {
    let tmp = tempfile::TempDir::new().unwrap();
    split_theme(tmp.path());
    let edit =
        upsert_style_block(tmp.path(), "sakka-card", "glass", ".space-card--glass {}").unwrap();
    assert_eq!(
        edit,
        StyleBlockEdit {
            file: "style/cards.css".into(),
            css: "/* >>> sakka-card:glass */\n.space-card--glass {}\n/* <<< sakka-card:glass */\n"
                .into(),
        }
    );
    let edit = remove_style_block(tmp.path(), "sakka-section", "grid")
        .unwrap()
        .unwrap();
    assert_eq!(edit.file, "style/sections.css");
    assert!(!edit.css.contains("sakka-section:grid"), "{}", edit.css);
    assert_eq!(
        remove_style_block(tmp.path(), "sakka-card", "nope").unwrap(),
        None
    );
}

#[test]
fn a_new_style_block_joins_the_blocks_of_its_kind() {
    let tmp = tempfile::TempDir::new().unwrap();
    split_theme(tmp.path());
    let edit =
        upsert_style_block(tmp.path(), "sakka-section", "rows", ".section--rows {}").unwrap();
    assert_eq!(edit.file, "style/sections.css");
    assert!(
        edit.css.starts_with("/* >>> sakka-section:grid */"),
        "{}",
        edit.css
    );
    assert!(
        edit.css.ends_with(
            "/* >>> sakka-section:rows */\n.section--rows {}\n/* <<< sakka-section:rows */\n"
        ),
        "{}",
        edit.css
    );
}

/// A theme saved before the split keeps its blocks inside `@layer theme { }`
/// in style.css: an edit stays in place, and a new block is appended inside a
/// layer, never unlayered where it would outrank every theme rule.
#[test]
fn style_css_blocks_stay_in_place_and_new_ones_stay_layered() {
    let tmp = tempfile::TempDir::new().unwrap();
    let saved = "@layer theme;\n@import url(\"interactions.css\") layer(theme);\n\n@layer theme {\n\
                 /* >>> sakka-card:glass */\n.space-card--glass { min-height: 16rem; }\n/* <<< sakka-card:glass */\n\
                 } /* end @layer theme */\n";
    write(&tmp.path().join("style.css"), saved);
    write(&tmp.path().join("interactions.css"), ".lightbox {}\n");

    let edit =
        upsert_style_block(tmp.path(), "sakka-card", "glass", ".space-card--glass {}").unwrap();
    assert_eq!(edit.file, "style.css");
    assert_eq!(
        edit.css,
        saved.replace(
            ".space-card--glass { min-height: 16rem; }",
            ".space-card--glass {}"
        )
    );

    let edit =
        upsert_style_block(tmp.path(), "sakka-card", "plain", ".space-card--plain {}").unwrap();
    assert_eq!(edit.file, "style.css");
    assert_eq!(
        edit.css,
        format!(
            "{saved}\n@layer theme {{\n/* >>> sakka-card:plain */\n.space-card--plain {{}}\n/* <<< sakka-card:plain */\n}}\n"
        )
    );
    // Once written, the block is found inside its wrapper and edited there.
    write(&tmp.path().join("style.css"), &edit.css);
    let again = upsert_style_block(
        tmp.path(),
        "sakka-card",
        "plain",
        ".space-card--plain { x: 1 }",
    )
    .unwrap();
    assert_eq!(
        again.css,
        edit.css
            .replace(".space-card--plain {}", ".space-card--plain { x: 1 }")
    );

    // A theme with no style.css yet gets one with the block in a layer.
    let empty = tempfile::TempDir::new().unwrap();
    let edit = upsert_style_block(empty.path(), "sakka-card", "plain", ".p {}").unwrap();
    assert_eq!(
        edit,
        StyleBlockEdit {
            file: "style.css".into(),
            css:
                "@layer theme {\n/* >>> sakka-card:plain */\n.p {}\n/* <<< sakka-card:plain */\n}\n"
                    .into(),
        }
    );
}
