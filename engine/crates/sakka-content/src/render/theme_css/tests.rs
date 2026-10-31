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
    split_theme(&tmp.path().join("mine/static"));
    let edit = upsert_style_block(
        tmp.path(),
        "mine",
        "sakka-card",
        "glass",
        ".space-card--glass {}",
    )
    .unwrap();
    assert_eq!(
        edit,
        StyleBlockEdit {
            file: "style/cards.css".into(),
            css: "/* >>> sakka-card:glass */\n.space-card--glass {}\n/* <<< sakka-card:glass */\n"
                .into(),
        }
    );
    let edit = remove_style_block(tmp.path(), "mine", "sakka-section", "grid")
        .unwrap()
        .unwrap();
    assert_eq!(edit.file, "style/sections.css");
    assert!(!edit.css.contains("sakka-section:grid"), "{}", edit.css);
    assert_eq!(
        remove_style_block(tmp.path(), "mine", "sakka-card", "nope").unwrap(),
        None
    );
}

#[test]
fn a_new_style_block_joins_the_blocks_of_its_kind() {
    let tmp = tempfile::TempDir::new().unwrap();
    split_theme(&tmp.path().join("mine/static"));
    let edit = upsert_style_block(
        tmp.path(),
        "mine",
        "sakka-section",
        "rows",
        ".section--rows {}",
    )
    .unwrap();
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
    write(&tmp.path().join("mine/static/style.css"), saved);
    write(
        &tmp.path().join("mine/static/interactions.css"),
        ".lightbox {}\n",
    );

    let edit = upsert_style_block(
        tmp.path(),
        "mine",
        "sakka-card",
        "glass",
        ".space-card--glass {}",
    )
    .unwrap();
    assert_eq!(edit.file, "style.css");
    assert_eq!(
        edit.css,
        saved.replace(
            ".space-card--glass { min-height: 16rem; }",
            ".space-card--glass {}"
        )
    );

    let edit = upsert_style_block(
        tmp.path(),
        "mine",
        "sakka-card",
        "plain",
        ".space-card--plain {}",
    )
    .unwrap();
    assert_eq!(edit.file, "style.css");
    assert_eq!(
        edit.css,
        format!(
            "{saved}\n@layer theme {{\n/* >>> sakka-card:plain */\n.space-card--plain {{}}\n/* <<< sakka-card:plain */\n}}\n"
        )
    );
    // Once written, the block is found inside its wrapper and edited there.
    write(&tmp.path().join("mine/static/style.css"), &edit.css);
    let again = upsert_style_block(
        tmp.path(),
        "mine",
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
    let edit = upsert_style_block(empty.path(), "mine", "sakka-card", "plain", ".p {}").unwrap();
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

// ── A first style write on a theme that inherits its stylesheet ─────

/// `base` with a split stylesheet, and `child` inheriting it with a just-created
/// empty `static/`, as the card and section writes leave it.
fn child_of_split_base(themes: &Path) -> std::path::PathBuf {
    split_theme(&themes.join("base/static"));
    write(&themes.join("base/theme.toml"), "name = \"Base\"\n");
    write(
        &themes.join("child/theme.toml"),
        "name = \"Child\"\ninherits = \"base\"\n",
    );
    let static_dir = themes.join("child/static");
    std::fs::create_dir_all(&static_dir).unwrap();
    static_dir
}

const CHILD_BLOCK: &str =
    "@layer theme {\n/* >>> sakka-card:glass */\n.g {}\n/* <<< sakka-card:glass */\n}\n";

#[test]
fn a_first_style_write_follows_the_inherited_imports_and_order() {
    let tmp = tempfile::TempDir::new().unwrap();
    child_of_split_base(tmp.path());
    let inherited = std::fs::read_to_string(tmp.path().join("base/static/style.css")).unwrap();

    let edit = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}").unwrap();

    assert_eq!(
        edit,
        StyleBlockEdit {
            file: "style.css".into(),
            css: format!("{inherited}\n{CHILD_BLOCK}"),
        }
    );
    // Written, the file bundles the ancestor's parts and reads like any other.
    let static_dir = tmp.path().join("child/static");
    write(&static_dir.join("style.css"), &edit.css);
    let bundled = read_theme_style(tmp.path(), "child").unwrap();
    assert!(bundled.contains(":root { --a: 1; }"), "{bundled}");
    assert!(
        bundled.contains(".section--grid { gap: 1rem; }"),
        "{bundled}"
    );
    assert!(!bundled.contains("@import"), "{bundled}");
    assert_eq!(read_card_css(tmp.path(), "child", "glass"), ".g {}");

    // Removing the block leaves the imports behind.
    let removed = remove_style_block(tmp.path(), "child", "sakka-card", "glass")
        .unwrap()
        .unwrap();
    assert_eq!(removed.file, "style.css");
    assert!(removed.css.starts_with(&inherited), "{}", removed.css);
    assert!(!removed.css.contains("sakka-card:glass"), "{}", removed.css);
}

#[test]
fn a_first_style_write_copies_the_nearest_ancestor() {
    let tmp = tempfile::TempDir::new().unwrap();
    child_of_split_base(tmp.path());
    let near =
        "@layer theme {\n/* >>> sakka-card:glass */\n.near {}\n/* <<< sakka-card:glass */\n}\n";
    write(&tmp.path().join("child/static/style.css"), near);
    write(
        &tmp.path().join("grandchild/theme.toml"),
        "name = \"Grandchild\"\ninherits = \"child\"\n",
    );

    // A block the ancestor's file holds is replaced in the copy, not repeated.
    let edit =
        upsert_style_block(tmp.path(), "grandchild", "sakka-card", "glass", ".g {}").unwrap();
    assert_eq!(edit.file, "style.css");
    assert_eq!(edit.css, CHILD_BLOCK);
}

/// A part file the child already overrides is its to edit, and no `style.css`
/// is needed: the ancestor's keeps applying and imports the child's part.
#[test]
fn a_first_style_write_uses_a_part_file_the_theme_already_has() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    write(
        &static_dir.join("style/cards.css"),
        "/* >>> sakka-card:glass */\n.mine {}\n/* <<< sakka-card:glass */\n",
    );
    assert_eq!(read_card_css(tmp.path(), "child", "glass"), ".mine {}");

    let edit = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}").unwrap();

    assert_eq!(edit.file, "style/cards.css");
    assert_eq!(
        edit.css,
        "/* >>> sakka-card:glass */\n.g {}\n/* <<< sakka-card:glass */\n"
    );
    write(&static_dir.join(&edit.file), &edit.css);
    assert_eq!(read_card_css(tmp.path(), "child", "glass"), ".g {}");
}

/// The answer for an inherited block does not depend on whether the theme has
/// been edited: the same block before and after an edit to another key.
#[test]
fn an_inherited_block_reads_the_same_before_and_after_an_edit() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    let inherited = ".section--grid { gap: 1rem; }";
    assert_eq!(
        read_section_css(tmp.path(), "child", "grid"),
        inherited,
        "unedited"
    );

    let edit = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}").unwrap();
    write(&static_dir.join(&edit.file), &edit.css);

    assert_eq!(
        read_section_css(tmp.path(), "child", "grid"),
        inherited,
        "edited"
    );
}

/// A theme's own `style.css` replaces its parent's, so a block only the parent
/// holds does not apply to it and reads as nothing.
#[test]
fn a_replaced_stylesheet_reads_no_inherited_block() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    write(&static_dir.join("style.css"), ".mine { color: red; }\n");

    assert_eq!(read_section_css(tmp.path(), "child", "grid"), "");
}

/// The block reader goes through `read_inside` like the writer: a linked
/// `style.css` that resolves outside the theme is not read.
#[test]
fn the_block_reader_does_not_follow_a_symlink_out_of_the_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let outside = tmp.path().join("outside.css");
    write(
        &outside,
        "/* >>> sakka-card:glass */\n.secret {}\n/* <<< sakka-card:glass */\n",
    );
    let static_dir = tmp.path().join("themes/mine/static");
    std::fs::create_dir_all(&static_dir).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, static_dir.join("style.css"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, static_dir.join("style.css"));
    if linked.is_err() {
        // Creating a link needs a privilege this Windows account may not hold.
        return;
    }

    assert_eq!(
        read_card_css(&tmp.path().join("themes"), "mine", "glass"),
        ""
    );
}

#[test]
fn a_theme_with_no_ancestor_stylesheet_gets_only_the_block() {
    let tmp = tempfile::TempDir::new().unwrap();
    write(&tmp.path().join("base/theme.toml"), "name = \"Base\"\n");
    write(
        &tmp.path().join("child/theme.toml"),
        "name = \"Child\"\ninherits = \"base\"\n",
    );
    std::fs::create_dir_all(tmp.path().join("child/static")).unwrap();

    for theme in ["base", "child"] {
        let edit = upsert_style_block(tmp.path(), theme, "sakka-card", "glass", ".g {}").unwrap();
        assert_eq!(edit.css, CHILD_BLOCK, "{theme}");
    }
}

/// With the parent absent there is no telling what the theme inherits, and a
/// block-only file would hide the parent's stylesheet once it is back.
#[test]
fn a_theme_with_a_missing_parent_is_refused() {
    let tmp = tempfile::TempDir::new().unwrap();
    write(
        &tmp.path().join("child/theme.toml"),
        "name = \"Child\"\ninherits = \"gone\"\n",
    );

    let error = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}")
        .unwrap_err()
        .to_string();

    assert!(error.contains("not installed"), "{error}");
    assert!(error.contains("inherits"), "{error}");
}

/// A manifest that cannot be parsed reads as "no parent" elsewhere, which here
/// would write the same block-only file. This holds at any level of the chain.
#[test]
fn a_theme_with_an_unparsable_manifest_is_refused() {
    let tmp = tempfile::TempDir::new().unwrap();
    write(&tmp.path().join("child/theme.toml"), "inherits = [\n");
    let error = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}")
        .unwrap_err()
        .to_string();
    assert!(error.contains("theme.toml"), "{error}");
    assert!(error.contains("cannot be read or is not valid"), "{error}");
    assert!(!error.contains(&*tmp.path().to_string_lossy()), "{error}");

    write(
        &tmp.path().join("child/theme.toml"),
        "name = \"Child\"\ninherits = \"middle\"\n",
    );
    write(&tmp.path().join("middle/theme.toml"), "inherits = [\n");
    let error = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}")
        .unwrap_err()
        .to_string();
    assert!(error.contains("'middle'"), "{error}");
}

/// The build's copy skips a symlinked `style.css`, so the ancestor past it is
/// the one the theme publishes.
#[test]
fn a_first_style_write_passes_over_a_symlinked_ancestor_stylesheet() {
    let tmp = tempfile::TempDir::new().unwrap();
    child_of_split_base(tmp.path());
    let inherited = std::fs::read_to_string(tmp.path().join("base/static/style.css")).unwrap();
    let elsewhere = tmp.path().join("child/static/elsewhere.css");
    write(&elsewhere, ".elsewhere {}\n");
    write(
        &tmp.path().join("grandchild/theme.toml"),
        "name = \"Grandchild\"\ninherits = \"child\"\n",
    );
    let link = tmp.path().join("child/static/style.css");
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&elsewhere, &link);
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&elsewhere, &link);
    if linked.is_err() {
        // Creating a link needs a privilege this Windows account may not hold.
        return;
    }

    let edit =
        upsert_style_block(tmp.path(), "grandchild", "sakka-card", "glass", ".g {}").unwrap();

    assert!(edit.css.starts_with(&inherited), "{}", edit.css);
    assert!(!edit.css.contains(".elsewhere"), "{}", edit.css);
}

/// Writing only the block when the ancestor's file cannot be read would drop
/// every inherited rule, so the write fails instead.
#[test]
fn an_unreadable_ancestor_stylesheet_fails_the_write() {
    let tmp = tempfile::TempDir::new().unwrap();
    child_of_split_base(tmp.path());
    std::fs::write(tmp.path().join("base/static/style.css"), [0xff, 0xfe]).unwrap();

    assert!(upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}").is_err());
}

/// A zero-byte `style.css` is still the theme's own: the theme asked for no
/// inherited rules, so none are brought in.
#[test]
fn a_zero_byte_own_stylesheet_stays_the_themes_own() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    write(&static_dir.join("style.css"), "");

    let edit = upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}").unwrap();

    assert_eq!(edit.file, "style.css");
    assert_eq!(edit.css, CHILD_BLOCK);
}

/// Removal finds the block where the editor reads it, in a part the child
/// overrides, and leaves the ancestor's entry in charge.
#[test]
fn removing_a_block_edits_a_part_file_the_theme_already_has() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    write(
        &static_dir.join("style/cards.css"),
        "/* >>> sakka-card:glass */\n.mine {}\n/* <<< sakka-card:glass */\n.kept {}\n",
    );

    let edit = remove_style_block(tmp.path(), "child", "sakka-card", "glass")
        .unwrap()
        .unwrap();

    assert_eq!(
        edit,
        StyleBlockEdit {
            file: "style/cards.css".into(),
            css: ".kept {}\n".into(),
        }
    );
}

/// A block only the chain supplies is not the theme's to remove, and removing
/// it must not create a `style.css`, wherever in the ancestor it sits.
#[test]
fn removing_a_block_only_the_chain_supplies_changes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    assert_eq!(
        remove_style_block(tmp.path(), "child", "sakka-section", "grid").unwrap(),
        None,
        "in the ancestor's part"
    );

    write(&static_dir.join("style.css"), CHILD_BLOCK);
    write(
        &tmp.path().join("grandchild/theme.toml"),
        "name = \"Grandchild\"\ninherits = \"child\"\n",
    );
    assert_eq!(
        remove_style_block(tmp.path(), "grandchild", "sakka-card", "glass").unwrap(),
        None,
        "in the ancestor's style.css"
    );
}

/// Unlike a write, a removal cannot hide inherited rules, so a parent that does
/// not resolve does not stop it.
#[test]
fn removing_a_block_on_a_theme_with_a_missing_parent_changes_nothing() {
    let tmp = tempfile::TempDir::new().unwrap();
    write(
        &tmp.path().join("child/theme.toml"),
        "name = \"Child\"\ninherits = \"gone\"\n",
    );

    assert_eq!(
        remove_style_block(tmp.path(), "child", "sakka-card", "glass").unwrap(),
        None
    );
}

/// An own `style.css` that cannot be read is not replaced by the ancestor's.
#[test]
fn an_unreadable_own_stylesheet_is_not_replaced() {
    let tmp = tempfile::TempDir::new().unwrap();
    let static_dir = child_of_split_base(tmp.path());
    std::fs::write(static_dir.join("style.css"), [0xff, 0xfe]).unwrap();

    assert!(upsert_style_block(tmp.path(), "child", "sakka-card", "glass", ".g {}").is_err());
    assert_eq!(
        std::fs::read(static_dir.join("style.css")).unwrap(),
        [0xff, 0xfe]
    );
}
