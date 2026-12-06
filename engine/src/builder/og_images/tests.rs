use super::*;
use crate::compiler_process::supervisor::CompilerService;
use crate::compiler_process::tests::support::{png_header, probe_path, test_png};
use crate::media_read::{LoadMediaRows, LoadedRows, RowFacts};
use std::collections::{HashMap, HashSet};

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
    card_site_with(posts, media, icon, None, None)
}

/// [`card_site`] with a cover for the space and a description for the site.
fn card_site_with(
    posts: &[(&str, Option<&str>)],
    media: &[(&str, Vec<u8>)],
    icon: Option<&str>,
    space_cover: Option<&str>,
    site_description: Option<String>,
) -> CardSite {
    let tmp = tempfile::TempDir::new().unwrap();
    let project = tmp.path().to_path_buf();
    let content = project.join("content");
    let category = content.join("journal").join("notes");
    std::fs::create_dir_all(&category).unwrap();
    let space_cover = space_cover
        .map(|cover| format!("cover = \"{cover}\"\n"))
        .unwrap_or_default();
    std::fs::write(
        content.join("journal/_space.toml"),
        format!("name = \"Journal\"\nspace_type = \"blog\"\n{space_cover}"),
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
        let path = project.join("media").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
    let themes = project.join("themes");
    terminal_themes(&themes);
    let output = project.join("public");
    std::fs::create_dir_all(&output).unwrap();
    let mut config = crate::builder::tests::minimal_config();
    config.icon = icon.map(str::to_string);
    config.description = site_description;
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
        self.build_with_rows(cards, &crate::media_read::NoMediaRows)
    }
    fn build_with_rows(
        &self,
        cards: &CompilerService,
        rows: &dyn LoadMediaRows,
    ) -> Result<Option<String>> {
        self.build_into_with_rows(cards, &self.output, rows)
    }
    /// Builds the cards into `output`, a new folder like a build generation.
    fn build_into(
        &self,
        cards: &CompilerService,
        output: &std::path::Path,
    ) -> Result<Option<String>> {
        self.build_into_with_rows(cards, output, &crate::media_read::NoMediaRows)
    }
    fn build_into_with_rows(
        &self,
        cards: &CompilerService,
        output: &std::path::Path,
        rows: &dyn LoadMediaRows,
    ) -> Result<Option<String>> {
        std::fs::create_dir_all(output)?;
        generate_og_images(
            &self.graph,
            &self.themes,
            &self.project,
            output,
            cards,
            rows,
        )
    }
    /// Loads the content graph again, after its sources changed.
    fn reload(&mut self) {
        let config = self.graph.config().clone();
        self.graph =
            ContentGraph::load(&self.project.join("content"), config, false, None).unwrap();
    }
    fn post_card(&self, slug: &str) -> std::path::PathBuf {
        self.output
            .join("blogs/journal/notes")
            .join(slug)
            .join("og-image.png")
    }
    fn add_space(&self, slug: &str, visibility: &str) {
        let space = self.project.join("content").join(slug);
        std::fs::create_dir_all(space.join("notes")).unwrap();
        std::fs::write(
            space.join("_space.toml"),
            format!("name = \"{slug}\"\nspace_type = \"blog\"\nvisibility = \"{visibility}\"\n"),
        )
        .unwrap();
        std::fs::write(space.join("notes/_category.toml"), "name = \"Notes\"\n").unwrap();
    }
    fn space_card(&self) -> std::path::PathBuf {
        self.output.join("blogs/journal/og-image.png")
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

struct FakeRows(LoadedRows);

impl LoadMediaRows for FakeRows {
    fn load(&self, _names: &[String]) -> anyhow::Result<LoadedRows> {
        Ok(LoadedRows {
            rows: self.0.rows.clone(),
            blocked: self.0.blocked.clone(),
        })
    }
}

fn fake_rows(rows: &[(&str, bool, bool)]) -> FakeRows {
    FakeRows(LoadedRows {
        rows: rows
            .iter()
            .map(|(name, is_private, on_this_disk)| {
                (
                    (*name).to_string(),
                    RowFacts {
                        is_private: *is_private,
                        on_this_disk: *on_this_disk,
                    },
                )
            })
            .collect::<HashMap<_, _>>(),
        blocked: HashSet::new(),
    })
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

    let uncovered = card_site(&[("with-cover", None)], &[], None);
    uncovered.build(&cards).unwrap();
    assert_ne!(
        std::fs::read(site.post_card("with-cover")).unwrap(),
        std::fs::read(uncovered.post_card("with-cover")).unwrap(),
        "the cover did not reach the card"
    );
}

/// The post card of `slug` in a site whose only post is `slug` without a
/// cover.
fn uncovered_card(slug: &str) -> Vec<u8> {
    let site = card_site(&[(slug, None)], &[], None);
    site.build(&CompilerService::standalone_cards()).unwrap();
    std::fs::read(site.post_card(slug)).unwrap()
}

#[test]
fn a_missing_cover_draws_the_card_without_it() {
    let site = card_site(&[("lost", Some("missing.png"))], &[], None);
    let cards = CompilerService::standalone_cards();
    assert_eq!(site.build(&cards).unwrap(), None);
    site.assert_cards(&["lost"]);
    assert_eq!(
        std::fs::read(site.post_card("lost")).unwrap(),
        uncovered_card("lost")
    );
}

#[test]
fn an_empty_cover_draws_the_card_without_it() {
    let site = card_site(
        &[("empty", Some("empty.png"))],
        &[("empty.png", Vec::new())],
        None,
    );
    let cards = CompilerService::standalone_cards();
    assert_eq!(site.build(&cards).unwrap(), None);
    site.assert_cards(&["empty"]);
    assert_eq!(
        std::fs::read(site.post_card("empty")).unwrap(),
        uncovered_card("empty")
    );
}

#[test]
fn a_missing_or_empty_space_cover_draws_the_space_card_without_it() {
    let uncovered = card_site(&[], &[], None);
    uncovered
        .build(&CompilerService::standalone_cards())
        .unwrap();
    let space_card =
        |site: &CardSite| std::fs::read(site.output.join("blogs/journal/og-image.png")).unwrap();
    for cover in ["missing.png", "empty.png"] {
        let site = card_site_with(&[], &[("empty.png", Vec::new())], None, Some(cover), None);
        assert_eq!(
            site.build(&CompilerService::standalone_cards()).unwrap(),
            None,
            "{cover}"
        );
        site.assert_cards(&[]);
        assert_eq!(space_card(&site), space_card(&uncovered), "{cover}");
    }
}

#[test]
fn covers_from_spaces_the_card_readers_cannot_open_are_left_out() {
    let mut site = card_site(
        &[
            ("own", Some("journal/cover.png")),
            ("gallery", Some("gallery/cover.png")),
            ("vault", Some("vault/cover.png")),
            ("traversal", Some("journal/../vault/cover.png")),
        ],
        &[
            ("journal/cover.png", test_png(1600, 900)),
            ("gallery/cover.png", test_png(1600, 900)),
            ("vault/cover.png", test_png(1600, 900)),
        ],
        None,
    );
    site.add_space("gallery", "public");
    site.add_space("vault", "private");
    site.reload();

    let cards = CompilerService::standalone_cards();
    assert_eq!(site.build(&cards).unwrap(), None);
    site.assert_cards(&["own", "gallery", "vault", "traversal"]);
    for slug in ["own", "gallery"] {
        assert_ne!(
            std::fs::read(site.post_card(slug)).unwrap(),
            uncovered_card(slug),
            "{slug}: the cover did not reach the card"
        );
    }
    for slug in ["vault", "traversal"] {
        assert_eq!(
            std::fs::read(site.post_card(slug)).unwrap(),
            uncovered_card(slug),
            "{slug}: a cover the card's readers cannot open was drawn"
        );
    }
}

#[test]
fn a_space_cover_from_a_private_space_is_left_out() {
    let cards = CompilerService::standalone_cards();
    let mut vault = card_site_with(
        &[("plain", None)],
        &[("vault/cover.png", test_png(1600, 900))],
        None,
        Some("vault/cover.png"),
        None,
    );
    vault.add_space("vault", "private");
    vault.reload();
    vault.build(&cards).unwrap();

    let own = card_site_with(
        &[("plain", None)],
        &[("journal/cover.png", test_png(1600, 900))],
        None,
        Some("journal/cover.png"),
        None,
    );
    own.build(&cards).unwrap();

    let bare = card_site_with(&[("plain", None)], &[], None, None, None);
    bare.build(&cards).unwrap();

    assert_eq!(
        std::fs::read(vault.space_card()).unwrap(),
        std::fs::read(bare.space_card()).unwrap()
    );
    assert_ne!(
        std::fs::read(own.space_card()).unwrap(),
        std::fs::read(bare.space_card()).unwrap()
    );
}

#[test]
fn a_plain_name_cover_with_a_private_row_is_left_out() {
    let site = card_site(
        &[("plain", Some("cover.png"))],
        &[("cover.png", test_png(1600, 900))],
        None,
    );
    let rows = fake_rows(&[("cover.png", true, true)]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("plain")).unwrap(),
        uncovered_card("plain")
    );
}

#[test]
fn a_private_file_of_the_cards_space_is_left_out() {
    let site = card_site(
        &[("private", Some("journal/cover.png"))],
        &[("journal/cover.png", test_png(1600, 900))],
        None,
    );
    let rows = fake_rows(&[("journal/cover.png", true, true)]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("private")).unwrap(),
        uncovered_card("private")
    );
}

#[test]
fn a_cover_on_another_backend_is_left_out() {
    let site = card_site(
        &[("remote", Some("cover.png"))],
        &[("cover.png", test_png(1600, 900))],
        None,
    );
    let rows = fake_rows(&[("cover.png", false, false)]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("remote")).unwrap(),
        uncovered_card("remote")
    );
}

#[test]
fn a_public_variant_is_drawn_before_its_private_original() {
    let site = card_site(
        &[("variant", Some("cover.webp"))],
        &[
            ("cover.webp", test_png(1600, 900)),
            ("cover.png", test_png(1600, 900)),
        ],
        None,
    );
    let rows = fake_rows(&[("cover.webp", false, true), ("cover.png", true, true)]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_ne!(
        std::fs::read(site.post_card("variant")).unwrap(),
        uncovered_card("variant")
    );
}

#[test]
fn a_private_file_by_another_spelling_is_left_out() {
    let site = card_site(
        &[("spelled", Some("SECRET.PNG"))],
        &[("secret.png", test_png(1600, 900))],
        None,
    );
    if !site.project.join("media/SECRET.PNG").exists() {
        println!("case-sensitive filesystem: nothing to check");
        return;
    }
    let rows = fake_rows(&[("secret.png", true, true)]);
    site.build_with_rows(&CompilerService::standalone_cards(), &rows)
        .unwrap();
    assert_eq!(
        std::fs::read(site.post_card("spelled")).unwrap(),
        uncovered_card("spelled")
    );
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
    assert_eq!(
        error,
        "social card for post 'blogs/journal/notes/too-wide' failed: \
         failed to decode cover image"
    );
}

#[test]
fn a_space_cover_over_the_limits_fails_the_build_naming_the_space() {
    let site = card_site_with(
        &[],
        &[("wide.png", png_header(20_001, 1))],
        None,
        Some("wide.png"),
        None,
    );
    let error = site
        .build(&CompilerService::standalone_cards())
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "social card for space 'blogs/journal' failed: failed to decode cover image"
    );
}

#[test]
fn a_site_card_that_cannot_be_drawn_fails_the_build() {
    let site = card_site_with(
        &[],
        &[],
        None,
        None,
        Some("x".repeat(crate::compiler_process::MAX_CARD_TEXT_BYTES + 1)),
    );
    let error = site
        .build(&CompilerService::standalone_cards())
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "site social card failed: Compiler input exceeds the size limit."
    );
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

#[test]
fn an_empty_icon_file_is_no_icon() {
    let site = card_site(
        &[("plain", None)],
        &[("icon.png", Vec::new())],
        Some("icon.png"),
    );
    assert_eq!(
        site.build(&CompilerService::standalone_cards()).unwrap(),
        None
    );
    site.assert_cards(&["plain"]);
}

#[test]
fn a_card_image_over_the_limit_is_too_large() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("cover.png");
    std::fs::write(&path, [1, 2, 3, 4, 5]).unwrap();
    assert!(matches!(read_card_image(&path, 4), CardImage::TooLarge));
    assert!(matches!(
        read_card_image(&path, 5),
        CardImage::Read(bytes) if *bytes == [1, 2, 3, 4, 5]
    ));
    std::fs::write(&path, []).unwrap();
    assert!(matches!(read_card_image(&path, 5), CardImage::Missing));
    let missing = dir.path().join("missing.png");
    assert!(matches!(read_card_image(&missing, 5), CardImage::Missing));
    assert!(matches!(
        CardImage::TooLarge.bytes(),
        Err(crate::compiler_process::CompileError::InputLimit)
    ));
}

#[test]
fn a_card_image_whose_length_is_over_the_limit_is_refused_without_reading() {
    // Reading would give three bytes, within the limit; only the length
    // refuses it.
    let image = read_card_bytes(std::io::Cursor::new([1, 2, 3]), Some(5), 4);
    assert!(matches!(image, CardImage::TooLarge));
}

#[test]
fn a_card_image_buffer_is_exactly_its_length() {
    let length = 3 * 1024 * 1024 + 7;
    let image = read_card_bytes(
        std::io::Cursor::new(vec![1u8; length]),
        Some(length as u64),
        MAX_STORED_IMAGE_BYTES,
    );
    let CardImage::Read(bytes) = image else {
        panic!("the image was not read");
    };
    assert_eq!((bytes.len(), bytes.capacity()), (length, length));

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("cover.png");
    std::fs::write(&path, vec![1u8; length]).unwrap();
    let CardImage::Read(bytes) = read_card_image(&path, MAX_STORED_IMAGE_BYTES) else {
        panic!("the file was not read");
    };
    assert_eq!((bytes.len(), bytes.capacity()), (length, length));
}

/// The cards of a [`card_site`] build in `output`: each post named, the space
/// and the site, with their paths relative to `output`.
fn cards_in(output: &std::path::Path, slugs: &[&str]) -> Vec<(String, Vec<u8>)> {
    slugs
        .iter()
        .map(|slug| format!("blogs/journal/notes/{slug}/og-image.png"))
        .chain(["blogs/journal/og-image.png".into(), "og-image.png".into()])
        .map(|card| {
            let png = std::fs::read(output.join(&card))
                .unwrap_or_else(|e| panic!("{}: {e}", output.join(&card).display()));
            (card, png)
        })
        .collect()
}

#[test]
fn a_second_build_into_a_new_generation_draws_no_cards() {
    let site = card_site(
        &[("with-cover", Some("cover.png")), ("plain", None)],
        &[
            ("cover.png", test_png(1600, 900)),
            ("icon.png", test_png(64, 64)),
        ],
        Some("icon.png"),
    );
    let cards = CompilerService::standalone_cards();
    let first = site.project.join("out1");
    assert_eq!(site.build_into(&cards, &first).unwrap(), None);
    let launches = cards.launches();
    assert!(launches > 0, "the first build drew no cards");

    let second = site.project.join("out2");
    assert_eq!(site.build_into(&cards, &second).unwrap(), None);
    assert_eq!(cards.launches(), launches, "the second build drew cards");
    assert_eq!(
        cards_in(&second, &["with-cover", "plain"]),
        cards_in(&first, &["with-cover", "plain"])
    );
}

/// The `.png` entries of the card store of `site`, by name.
fn stored_cards(site: &CardSite) -> std::collections::BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(site.project.join(".sakka-cards"))
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
        .map(|entry| {
            let png = std::fs::read(entry.path()).unwrap();
            (entry.file_name().to_string_lossy().into_owned(), png)
        })
        .collect()
}

#[test]
fn a_cover_replaced_under_the_same_name_redraws_its_card() {
    let site = card_site(
        &[("with-cover", Some("cover.png")), ("plain", None)],
        &[("cover.png", test_png(1600, 900))],
        None,
    );
    let cards = CompilerService::standalone_cards();
    let first = site.project.join("out1");
    site.build_into(&cards, &first).unwrap();
    let launches = cards.launches();

    std::fs::write(site.project.join("media/cover.png"), test_png(800, 450)).unwrap();
    let second = site.project.join("out2");
    site.build_into(&cards, &second).unwrap();
    assert_eq!(cards.launches(), launches + 1);
    let card = "blogs/journal/notes/with-cover/og-image.png";
    assert_ne!(
        std::fs::read(second.join(card)).unwrap(),
        std::fs::read(first.join(card)).unwrap()
    );
}

#[test]
fn a_changed_icon_redraws_every_card() {
    let site = card_site(
        &[("first", None), ("second", None)],
        &[("icon.png", test_png(64, 64))],
        Some("icon.png"),
    );
    let cards = CompilerService::standalone_cards();
    site.build_into(&cards, &site.project.join("out1")).unwrap();
    let launches = cards.launches();

    std::fs::write(site.project.join("media/icon.png"), test_png(48, 48)).unwrap();
    site.build_into(&cards, &site.project.join("out2")).unwrap();
    // Two posts, the space and the site.
    assert_eq!(cards.launches(), launches + 4);
}

#[test]
fn a_changed_title_redraws_only_its_card() {
    let mut site = card_site(&[("first", None), ("second", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    site.build_into(&cards, &site.project.join("out1")).unwrap();
    let launches = cards.launches();

    let post = site.project.join("content/journal/notes/second.typ");
    let source = std::fs::read_to_string(&post).unwrap();
    std::fs::write(&post, source.replace("Post second", "Retitled")).unwrap();
    site.reload();
    let second = site.project.join("out2");
    site.build_into(&cards, &second).unwrap();
    assert_eq!(cards.launches(), launches + 1);
    cards_in(&second, &["first", "second"]);
}

#[test]
fn the_store_keeps_only_the_last_builds_cards() {
    let mut site = card_site(&[("a", None), ("b", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    let first = site.project.join("out1");
    site.build_into(&cards, &first).unwrap();
    let before = stored_cards(&site);
    // Both posts, the space and the site.
    assert_eq!(before.len(), 4);

    std::fs::remove_file(site.project.join("content/journal/notes/b.typ")).unwrap();
    site.reload();
    site.build_into(&cards, &site.project.join("out2")).unwrap();
    let after = stored_cards(&site);
    assert_eq!(after.len(), 3, "{:?}", after.keys());
    let removed: Vec<_> = before
        .iter()
        .filter(|(name, _)| !after.contains_key(*name))
        .map(|(_, png)| png)
        .collect();
    let b_card = std::fs::read(first.join("blogs/journal/notes/b/og-image.png")).unwrap();
    assert_eq!(removed, [&b_card], "the entry removed is not b's card");
    let last = cards_in(&site.project.join("out2"), &["a"]);
    for (card, png) in last {
        assert!(after.values().any(|stored| *stored == png), "{card}");
    }
}

#[test]
fn a_leftover_temporary_file_is_removed() {
    let site = card_site(&[("only", None)], &[], None);
    let store = site.project.join(".sakka-cards");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join("leftover.tmp"), b"partial").unwrap();

    site.build(&CompilerService::standalone_cards()).unwrap();
    assert!(!store.join("leftover.tmp").exists());
    // The post, the space and the site.
    assert_eq!(stored_cards(&site).len(), 3);
}

#[test]
fn an_icon_warning_comes_back_from_a_cached_card() {
    let site = card_site(
        &[("first", None)],
        &[("icon.png", png_header(20_001, 20_001))],
        Some("icon.png"),
    );
    let cards = CompilerService::standalone_cards();
    let warning = site
        .build_into(&cards, &site.project.join("out1"))
        .unwrap()
        .expect("an icon warning");
    let launches = cards.launches();

    let second = site.project.join("out2");
    assert_eq!(
        site.build_into(&cards, &second).unwrap(),
        Some(warning),
        "the cached cards lost the warning"
    );
    assert_eq!(cards.launches(), launches);
    cards_in(&second, &["first"]);
}

#[test]
fn a_card_step_waits_while_another_holds_the_store() {
    let site = card_site(&[("first", None)], &[], None);
    let cards = CompilerService::standalone_cards();
    site.build_into(&cards, &site.project.join("out1")).unwrap();

    let lock = std::fs::File::open(site.project.join(".sakka-cards/lock")).unwrap();
    fs2::FileExt::lock_exclusive(&lock).unwrap();
    let second = site.project.join("out2");
    let (site, cards, output) = (&site, &cards, &second);
    std::thread::scope(|scope| {
        let (done, finished) = std::sync::mpsc::channel();
        scope.spawn(move || done.send(site.build_into(cards, output).map(drop)));
        assert!(
            finished
                .recv_timeout(std::time::Duration::from_secs(1))
                .is_err(),
            "the card step did not wait for the store"
        );
        drop(lock);
        finished
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("the card step did not finish once the store was free")
            .unwrap();
    });
    cards_in(&second, &["first"]);
}

mod card_cache;
