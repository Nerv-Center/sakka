use super::*;
use crate::compiler_process::supervisor::CompilerService;
use crate::compiler_process::tests::support::{png_header, probe_path, test_png};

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

/// A child with no tokens falls back to the stylesheet it publishes, which is
/// its parent's until the first edit and its own copy after that.
#[test]
fn og_theme_colors_of_a_child_without_tokens_stay_the_same_after_a_card_edit() {
    let tmp = tempfile::TempDir::new().unwrap();
    terminal_themes(tmp.path());
    std::fs::remove_file(tmp.path().join("terminal/tokens.json")).unwrap();
    let colors = || {
        let colors = theme_colors(tmp.path(), "terminal");
        (colors.bg, colors.fg, colors.accent)
    };
    let unedited = colors();
    let vanilla = theme_colors(tmp.path(), "vanilla-base");
    assert_eq!(unedited.0, vanilla.bg, "the parent's published colours");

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

    assert_eq!(colors(), unedited);
}

/// A token file that cannot be parsed is logged, on the card and on the page
/// alike: the colours come from the stylesheet and the build goes on.
#[test]
fn a_malformed_token_file_falls_back_to_the_stylesheet_colours() {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("mine");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::write(
        theme.join("static/style.css"),
        ":root {\n    --bg: #010203;\n    --fg: #040506;\n    --accent: #070809;\n}\n",
    )
    .unwrap();
    std::fs::write(theme.join("tokens.json"), "{").unwrap();

    let colors = theme_colors(tmp.path(), "mine");
    assert_eq!(
        (
            colors.bg.as_str(),
            colors.fg.as_str(),
            colors.accent.as_str()
        ),
        ("#010203", "#040506", "#070809")
    );

    let out = tmp.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("style.css"), ":root{}").unwrap();
    crate::builder::assets::inject_theme_identity(tmp.path(), "mine", &out).unwrap();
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

/// A project with one space, `journal`, one category, `notes`, and a post per
/// `(slug, cover)`, with `media` written under `<project>/media/`.
struct CardSite {
    _tmp: tempfile::TempDir,
    project: std::path::PathBuf,
    themes: std::path::PathBuf,
    output: std::path::PathBuf,
    graph: ContentGraph,
}

fn card_site(
    posts: &[(&str, Option<&str>)],
    media: &[(&str, Vec<u8>)],
    icon: Option<&str>,
) -> CardSite {
    let tmp = tempfile::TempDir::new().unwrap();
    let project = tmp.path().to_path_buf();
    let content = project.join("content");
    let category = content.join("journal").join("notes");
    std::fs::create_dir_all(&category).unwrap();
    std::fs::write(
        content.join("journal/_space.toml"),
        "name = \"Journal\"\nspace_type = \"blog\"\n",
    )
    .unwrap();
    std::fs::write(category.join("_category.toml"), "name = \"Notes\"\n").unwrap();
    for (slug, cover) in posts {
        let cover = cover
            .map(|cover| format!("cover = \"{cover}\"\n"))
            .unwrap_or_default();
        std::fs::write(
            category.join(format!("{slug}.typ")),
            format!(
                "---\ntitle = \"Post {slug}\"\ndate = \"2026-01-01\"\ntags = [\"a\", \"b\", \"c\", \"d\", \"e\"]\n{cover}---\n= Post"
            ),
        )
        .unwrap();
    }
    std::fs::create_dir_all(project.join("media")).unwrap();
    for (name, data) in media {
        std::fs::write(project.join("media").join(name), data).unwrap();
    }
    let themes = project.join("themes");
    terminal_themes(&themes);
    let output = project.join("public");
    std::fs::create_dir_all(&output).unwrap();
    let mut config = crate::builder::tests::minimal_config();
    config.icon = icon.map(str::to_string);
    let graph = ContentGraph::load(&content, config, false, None).unwrap();
    CardSite {
        _tmp: tmp,
        project,
        themes,
        output,
        graph,
    }
}

impl CardSite {
    fn build(&self, cards: &CompilerService) -> Result<Option<String>> {
        generate_og_images(
            &self.graph,
            &self.themes,
            &self.project,
            &self.output,
            &mut BuildCache::default(),
            cards,
        )
    }
    fn post_card(&self, slug: &str) -> std::path::PathBuf {
        self.output
            .join("blogs/journal/notes")
            .join(slug)
            .join("og-image.png")
    }
    /// Asserts that every post named, the space and the site have a card of
    /// the social card size.
    fn assert_cards(&self, slugs: &[&str]) {
        let cards = slugs.iter().map(|slug| self.post_card(slug)).chain([
            self.output.join("blogs/journal/og-image.png"),
            self.output.join("og-image.png"),
        ]);
        for card in cards {
            let png = std::fs::read(&card).unwrap_or_else(|e| panic!("{}: {e}", card.display()));
            assert_eq!(
                crate::compiler_process::tests::support::png_size(&png),
                (1200, 630),
                "{}",
                card.display()
            );
        }
    }
}

#[test]
fn cards_are_drawn_by_the_worker() {
    let site = card_site(
        &[("with-cover", Some("cover.png")), ("plain", None)],
        &[("cover.png", test_png(1600, 900))],
        None,
    );
    let cards = CompilerService::standalone_cards();
    assert_eq!(site.build(&cards).unwrap(), None);
    site.assert_cards(&["with-cover", "plain"]);
    assert_ne!(cards.last_pid(), 0);
}

#[test]
fn a_missing_cover_draws_the_card_without_it() {
    let site = card_site(&[("lost", Some("missing.png"))], &[], None);
    let cards = CompilerService::standalone_cards();
    assert_eq!(site.build(&cards).unwrap(), None);
    site.assert_cards(&["lost"]);
}

#[test]
fn a_cover_over_the_limits_fails_the_build_naming_the_post() {
    let site = card_site(
        &[("too-wide", Some("wide.png"))],
        &[("wide.png", png_header(20_001, 1))],
        None,
    );
    let error = site
        .build(&CompilerService::standalone_cards())
        .unwrap_err()
        .to_string();
    assert!(error.contains("social card for post '"), "{error}");
    assert!(error.contains("too-wide"), "{error}");
}

#[test]
fn a_crashing_card_worker_fails_the_build_naming_the_post() {
    let site = card_site(&[("crashed", None)], &[], None);
    let cards = CompilerService::fixture_limited(
        probe_path(),
        vec!["--fault-worker".into(), "crash".into()],
        crate::compiler_process::ProcessLimits::RASTER,
        std::time::Duration::from_secs(10),
    );
    let error = site.build(&cards).unwrap_err().to_string();
    assert!(error.contains("social card for post '"), "{error}");
    assert!(error.contains("crashed"), "{error}");
}

#[test]
fn a_stopped_card_pool_fails_the_build() {
    let site = card_site(&[("stopped", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    cards.shutdown();
    assert!(site.build(&cards).is_err());
}

#[test]
fn an_icon_over_the_limits_gives_cards_and_one_warning() {
    let site = card_site(
        &[("first", None), ("second", None)],
        &[("icon.png", png_header(20_001, 20_001))],
        Some("icon.png"),
    );
    let warning = site
        .build(&CompilerService::standalone_cards())
        .unwrap()
        .expect("an icon warning");
    assert!(
        warning.starts_with("site icon left out of the social card"),
        "{warning}"
    );
    site.assert_cards(&["first", "second"]);
}

/// The only test that holds the process-wide upload pool's permits.
#[test]
fn cards_render_while_the_upload_pool_is_full() {
    let uploads = crate::compiler_process::supervisor::raster_uploads();
    let permits: Vec<_> = (0..crate::compiler_process::RASTER_UPLOAD_PERMITS)
        .map(|_| uploads.try_reserve().unwrap())
        .collect();
    let site = card_site(&[("busy", None)], &[], None);
    assert_eq!(
        site.build(crate::compiler_process::supervisor::card_renderer())
            .unwrap(),
        None
    );
    site.assert_cards(&["busy"]);
    drop(permits);
}
