use super::*;

#[cfg(all(test, feature = "serve"))]
mod setup_token_tests {
    use super::*;
    use tempfile::TempDir;

    fn write_minimal_config(dir: &Path) {
        std::fs::write(
            dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost:8080"
"#,
        )
        .unwrap();
    }

    #[test]
    fn generate_writes_argon2_hash_to_secrets() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        assert!(
            SiteConfig::load(tmp.path())
                .unwrap()
                .setup_token_hash
                .is_none()
        );

        setup_token_generate(tmp.path()).unwrap();

        let hash = SiteConfig::load(tmp.path())
            .unwrap()
            .setup_token_hash
            .expect("setup token hash must be persisted");
        assert!(
            hash.starts_with("$argon2"),
            "setup token must be argon2id, got: {hash}",
        );
    }

    #[test]
    fn remove_clears_existing_hash() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        setup_token_generate(tmp.path()).unwrap();
        assert!(
            SiteConfig::load(tmp.path())
                .unwrap()
                .setup_token_hash
                .is_some()
        );

        setup_token_remove(tmp.path()).unwrap();

        assert!(
            SiteConfig::load(tmp.path())
                .unwrap()
                .setup_token_hash
                .is_none()
        );
    }

    #[test]
    fn remove_is_idempotent_when_no_token_present() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        // Removing when nothing's set must not error — the CLI just reports
        // "No setup token configured." and exits cleanly.
        setup_token_remove(tmp.path()).unwrap();
        setup_token_remove(tmp.path()).unwrap();
    }

    #[test]
    fn generate_overwrites_existing_hash() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        setup_token_generate(tmp.path()).unwrap();
        let first = SiteConfig::load(tmp.path())
            .unwrap()
            .setup_token_hash
            .unwrap();

        setup_token_generate(tmp.path()).unwrap();
        let second = SiteConfig::load(tmp.path())
            .unwrap()
            .setup_token_hash
            .unwrap();

        assert_ne!(first, second, "regenerated token must produce a fresh hash");
    }
}

#[cfg(test)]
mod addon_scaffold_tests {
    use super::*;
    use tempfile::TempDir;

    /// The upgrade path: an existing project (one that predates a built-in
    /// addon) receives it on the next startup, exactly as the default theme is
    /// restored. Without this, a shipped built-in would only reach freshly
    /// `init`-ed sites.
    #[test]
    fn restore_builtin_addons_writes_shipped_packages() {
        let tmp = TempDir::new().unwrap();
        restore_builtin_addons(tmp.path()).unwrap();

        let addon_dir = tmp.path().join("addons").join("crt-screen");
        assert!(
            addon_dir.join("style.css").exists(),
            "built-in crt-screen CSS must be restored"
        );
        assert!(
            addon_dir.join("addon.toml").exists(),
            "built-in crt-screen manifest must be restored"
        );
    }

    /// Immutable built-ins: a second restore overwrites without error, so the
    /// startup call is safe to run on every boot.
    #[test]
    fn restore_builtin_addons_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        restore_builtin_addons(tmp.path()).unwrap();
        restore_builtin_addons(tmp.path()).unwrap();
        assert!(
            tmp.path()
                .join("addons")
                .join("crt-screen")
                .join("style.css")
                .exists()
        );
    }

    /// `restore_builtin_addons`'s target (`addons/`) mixes the scaffold's
    /// built-in ids with user-authored addons — it must never prune, or the
    /// next startup would silently delete a user's own addon just because
    /// the scaffold doesn't happen to ship one with the same name.
    #[test]
    fn restore_builtin_addons_never_deletes_user_authored_addons() {
        let tmp = TempDir::new().unwrap();
        let user_addon = tmp.path().join("addons").join("my-custom-addon");
        std::fs::create_dir_all(&user_addon).unwrap();
        std::fs::write(user_addon.join("addon.toml"), "id = \"my-custom-addon\"\n").unwrap();

        restore_builtin_addons(tmp.path()).unwrap();

        assert!(
            user_addon.join("addon.toml").exists(),
            "a user-authored addon must survive restoring the built-ins"
        );
    }
}

#[cfg(test)]
mod theme_scaffold_tests {
    use super::*;
    use tempfile::TempDir;

    /// A true sync: a file left over from an older binary (a partial the
    /// scaffold has since retired) is deleted on restore, while every file
    /// the current scaffold ships stays intact. Regression for retired
    /// partials lingering in `themes/vanilla-base/` and breaking template
    /// loading.
    #[test]
    fn restore_default_theme_prunes_retired_files() {
        let tmp = TempDir::new().unwrap();
        let vanilla_base = tmp.path().join("themes").join("vanilla-base");

        // Seed a real vanilla-base first so we can plant leftovers into it.
        restore_default_theme(tmp.path()).unwrap();

        // A retired top-level file and a retired nested partial — files an
        // older scaffold shipped that the current one no longer does.
        std::fs::write(vanilla_base.join("retired.html"), "gone").unwrap();
        let retired_partial = vanilla_base.join("partials").join("retired-partial.html");
        std::fs::write(&retired_partial, "gone").unwrap();
        // A whole retired subdirectory too.
        let retired_dir = vanilla_base.join("retired-dir");
        std::fs::create_dir_all(&retired_dir).unwrap();
        std::fs::write(retired_dir.join("leftover.html"), "gone").unwrap();

        restore_default_theme(tmp.path()).unwrap();

        assert!(
            !vanilla_base.join("retired.html").exists(),
            "top-level retired file must be pruned"
        );
        assert!(
            !retired_partial.exists(),
            "retired nested partial must be pruned"
        );
        assert!(
            !retired_dir.exists(),
            "retired subdirectory must be pruned entirely"
        );

        // The scaffold's own files must be untouched by the sync.
        assert!(
            vanilla_base.join("base.html").exists(),
            "scaffold file base.html must remain"
        );
        assert!(
            vanilla_base.join("partials").join("hero.html").exists(),
            "scaffold partial hero.html must remain"
        );
    }

    /// Pruning is scoped to the single scaffold-owned theme directory being
    /// restored — a sibling user-authored theme (not part of the scaffold at
    /// all) is never even visited, let alone pruned.
    #[test]
    fn restore_default_theme_never_touches_sibling_user_themes() {
        let tmp = TempDir::new().unwrap();
        let user_theme = tmp.path().join("themes").join("my-custom-theme");
        std::fs::create_dir_all(&user_theme).unwrap();
        std::fs::write(
            user_theme.join("theme.toml"),
            "name = \"My Custom Theme\"\n",
        )
        .unwrap();
        std::fs::write(user_theme.join("page.html"), "<p>custom</p>").unwrap();

        restore_default_theme(tmp.path()).unwrap();

        assert!(
            user_theme.join("theme.toml").exists(),
            "a sibling user theme must survive"
        );
        assert!(
            user_theme.join("page.html").exists(),
            "a sibling user theme's files must survive"
        );
    }
}

#[cfg(test)]
mod theme_migrate_tests {
    use super::*;
    use tempfile::TempDir;

    // ── rewrite_numeric_index_access: all shapes, incl. non-matches ────────

    #[test]
    fn rewrites_bare_numeric_index() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0 }}"),
            Some("{{ items[0] }}".to_string())
        );
    }

    #[test]
    fn rewrites_numeric_index_with_trailing_field() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0.name }}"),
            Some("{{ items[0].name }}".to_string())
        );
    }

    #[test]
    fn rewrites_numeric_index_after_named_fields() {
        assert_eq!(
            rewrite_numeric_index_access("{{ sb.slots.0 }}"),
            Some("{{ sb.slots[0] }}".to_string())
        );
    }

    #[test]
    fn rewrites_numeric_index_after_named_fields_with_trailing_field() {
        assert_eq!(
            rewrite_numeric_index_access("{% if sb.slots.0.region == \"title\" %}"),
            Some("{% if sb.slots[0].region == \"title\" %}".to_string())
        );
    }

    #[test]
    fn rewrites_multi_digit_index() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.10 }}"),
            Some("{{ items[10] }}".to_string())
        );
    }

    #[test]
    fn rewrites_identifier_ending_in_a_digit() {
        // The identifier itself may end in a digit (item2) — only the
        // trailing `.0` attribute access gets bracketed.
        assert_eq!(
            rewrite_numeric_index_access("{{ item2.0 }}"),
            Some("{{ item2[0] }}".to_string())
        );
    }

    #[test]
    fn rewrites_multiple_occurrences_on_one_line() {
        assert_eq!(
            rewrite_numeric_index_access("{{ a.0 }} and {{ b.1 }}"),
            Some("{{ a[0] }} and {{ b[1] }}".to_string())
        );
    }

    #[test]
    fn does_not_rewrite_a_float_literal() {
        assert_eq!(rewrite_numeric_index_access("{{ 3.14 }}"), None);
    }

    #[test]
    fn does_not_rewrite_a_float_literal_in_an_expression() {
        assert_eq!(rewrite_numeric_index_access("{{ x + 3.14 }}"), None);
    }

    #[test]
    fn does_not_rewrite_already_bracketed_index() {
        assert_eq!(rewrite_numeric_index_access("{{ items[0] }}"), None);
    }

    #[test]
    fn does_not_rewrite_a_named_field_access() {
        assert_eq!(rewrite_numeric_index_access("{{ sb.name }}"), None);
    }

    #[test]
    fn does_not_rewrite_plain_text_with_no_dots() {
        assert_eq!(rewrite_numeric_index_access("{{ name }}"), None);
    }

    // ── Regression: corruption cases the rewriter produced before
    // span-scoping + quote-awareness existed (verified against the real
    // regex crate) — each must pass through UNCHANGED.

    #[test]
    fn does_not_touch_plain_html_outside_any_tera_span() {
        // The version string lives in plain markup, not inside {{ }}/{% %}
        // at all — only the adjacent Tera expression is ever eligible.
        let line = r#"<img src="v1.0/logo.png" alt="{{ page.title }}">"#;
        assert_eq!(rewrite_numeric_index_access(line), None);
    }

    #[test]
    fn does_not_touch_a_string_literal_inside_an_expression() {
        let line = r#"{{ "prefix.0" }}"#;
        assert_eq!(rewrite_numeric_index_access(line), None);
    }

    #[test]
    fn does_not_touch_a_string_literal_inside_an_if_statement() {
        let line = r#"{% if version == "v1.0" %}"#;
        assert_eq!(rewrite_numeric_index_access(line), None);
    }

    /// A line can carry BOTH plain text with a decimal-looking string AND a
    /// genuine numeric-index access — only the latter may change.
    #[test]
    fn rewrites_the_real_access_while_leaving_a_sibling_string_literal_alone() {
        let line = r#"<span data-v="1.0">{{ sb.slots.0 }}</span>"#;
        assert_eq!(
            rewrite_numeric_index_access(line),
            Some(r#"<span data-v="1.0">{{ sb.slots[0] }}</span>"#.to_string())
        );
    }

    // ── Regression: a chained numeric index must fully convert, not just
    // its first segment, and a fully-converted line must report clean on a
    // second scan (not silently drop the still-broken remainder).

    #[test]
    fn rewrites_a_two_level_chained_numeric_index_to_a_fixpoint() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.10.2 }}"),
            Some("{{ items[10][2] }}".to_string())
        );
    }

    #[test]
    fn rewrites_a_three_level_chained_numeric_index_to_a_fixpoint() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0.1.2 }}"),
            Some("{{ items[0][1][2] }}".to_string())
        );
    }

    #[test]
    fn rewrites_a_chained_index_with_a_trailing_named_field() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0.1.name }}"),
            Some("{{ items[0][1].name }}".to_string())
        );
    }

    /// The rescan-honesty half: a fully-converted line must report NOTHING
    /// on a second pass — a `sakka theme migrate` re-run after `--write`
    /// must not claim a theme is clean while a chained index is still half
    /// bracketed.
    #[test]
    fn a_fully_converted_chained_index_reports_clean_on_rescan() {
        let once = rewrite_numeric_index_access("{{ items.10.2 }}").unwrap();
        assert_eq!(once, "{{ items[10][2] }}");
        assert_eq!(
            rewrite_numeric_index_access(&once),
            None,
            "a fully-converted line must report no further findings on rescan"
        );
    }

    // ── line_uses_slice_filter ──────────────────────────────────────────

    #[test]
    fn detects_slice_filter_with_args() {
        assert!(line_uses_slice_filter(
            "{{ items | slice(start=0, end=3) }}"
        ));
    }

    #[test]
    fn detects_slice_filter_with_no_surrounding_space() {
        assert!(line_uses_slice_filter("{{items|slice(end=3)}}"));
    }

    #[test]
    fn does_not_detect_unrelated_filter() {
        assert!(!line_uses_slice_filter("{{ items | length }}"));
    }

    #[test]
    fn does_not_false_positive_on_a_filter_name_prefixed_with_slice() {
        // `slice` as a whole word only — a differently-named filter that
        // merely starts with "slice" must not match.
        assert!(!line_uses_slice_filter("{{ items | slicey }}"));
    }

    #[test]
    fn does_not_detect_slice_as_plain_text() {
        assert!(!line_uses_slice_filter("a slice of cake"));
    }

    /// Same quote-awareness contract as the numeric-index rewriter: `slice`
    /// appearing inside a string literal is data, not a filter chain.
    #[test]
    fn does_not_detect_slice_inside_a_string_literal() {
        assert!(!line_uses_slice_filter(r#"{{ "a | slice example" }}"#));
    }

    #[test]
    fn does_not_detect_slice_outside_any_tera_span() {
        assert!(!line_uses_slice_filter(
            "<!-- pipe the water | slice it -->"
        ));
    }

    // ── theme_migrate: end-to-end scan/report/write ─────────────────────

    fn write_scaffold_and_user_themes(tmp: &TempDir) {
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        restore_default_theme(tmp.path()).unwrap();

        let legacy = tmp.path().join("themes").join("legacy");
        std::fs::create_dir_all(legacy.join("partials")).unwrap();
        std::fs::write(
            legacy.join("page.html"),
            "<div>{{ sb.slots.0.name }}</div>\n<p>{{ items | slice(end=3) }}</p>\n",
        )
        .unwrap();
        std::fs::write(
            legacy.join("partials").join("card.html"),
            "<span>{{ card.0 }}</span>\n",
        )
        .unwrap();
    }

    /// Dry run reports every finding but changes nothing on disk, and never
    /// descends into the scaffold-shipped vanilla-base theme.
    #[test]
    fn migrate_dry_run_reports_without_writing() {
        let tmp = TempDir::new().unwrap();
        write_scaffold_and_user_themes(&tmp);
        let legacy_page = tmp.path().join("themes").join("legacy").join("page.html");
        let before = std::fs::read_to_string(&legacy_page).unwrap();

        theme_migrate(tmp.path(), false).unwrap();

        let after = std::fs::read_to_string(&legacy_page).unwrap();
        assert_eq!(before, after, "dry run must not modify any file");
    }

    /// `--write` rewrites every numeric-index finding in place, across
    /// multiple files in the same theme, while leaving `slice` untouched
    /// (report-only) and never touching the scaffold theme's own files.
    #[test]
    fn migrate_write_rewrites_numeric_index_only() {
        let tmp = TempDir::new().unwrap();
        write_scaffold_and_user_themes(&tmp);
        let vanilla_base_page = tmp
            .path()
            .join("themes")
            .join("vanilla-base")
            .join("base.html");
        let vanilla_base_before = std::fs::read_to_string(&vanilla_base_page).unwrap();

        theme_migrate(tmp.path(), true).unwrap();

        let page =
            std::fs::read_to_string(tmp.path().join("themes").join("legacy").join("page.html"))
                .unwrap();
        assert!(
            page.contains("{{ sb.slots[0].name }}"),
            "numeric index must be rewritten:\n{page}"
        );
        assert!(
            page.contains("{{ items | slice(end=3) }}"),
            "the slice filter usage must be left untouched (report-only):\n{page}"
        );

        let card = std::fs::read_to_string(
            tmp.path()
                .join("themes")
                .join("legacy")
                .join("partials")
                .join("card.html"),
        )
        .unwrap();
        assert!(
            card.contains("{{ card[0] }}"),
            "nested-file numeric index must be rewritten:\n{card}"
        );

        // The scaffold-shipped default theme is never scanned or touched.
        let vanilla_base_after = std::fs::read_to_string(&vanilla_base_page).unwrap();
        assert_eq!(
            vanilla_base_before, vanilla_base_after,
            "the scaffold-shipped default theme must never be touched by migrate"
        );
    }

    /// A project with only scaffold themes (no user themes at all) reports
    /// cleanly instead of erroring.
    #[test]
    fn migrate_with_no_user_themes_is_a_clean_noop() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        restore_default_theme(tmp.path()).unwrap();

        theme_migrate(tmp.path(), false).unwrap();
        theme_migrate(tmp.path(), true).unwrap();
    }
}

/// `sakka new` names longer than the site build accepts are cut at a word;
/// names that leave no slug are refused.
#[test]
fn new_names_get_a_slug_the_site_build_accepts() {
    assert_eq!(
        name_slug(&["words"; 19].join(" ")).unwrap(),
        ["words"; 16].join("-")
    );
    let error = name_slug("!!!").unwrap_err().to_string();
    assert!(error.contains("must not be empty"), "{error}");
}

/// Names with quotes and backslashes are written as TOML strings that read
/// back unchanged: the space and category names, and the post title.
#[test]
fn new_writes_names_with_quotes_and_backslashes_as_toml_that_reads_back() {
    let project = tempfile::tempdir().unwrap();
    let name = r#"Say "hi" \ back"#;
    new(
        project.path(),
        NewKind::Space {
            name: name.to_owned(),
        },
    )
    .unwrap();
    let space_dir = project.path().join("content/say-hi-back");
    let space: sakka_content::content::space::SpaceConfig =
        toml::from_str(&std::fs::read_to_string(space_dir.join("_space.toml")).unwrap()).unwrap();
    assert_eq!(space.name, name);

    new(
        project.path(),
        NewKind::Category {
            path: format!("say-hi-back/{name}"),
        },
    )
    .unwrap();
    let category: sakka_content::content::category::CategoryConfig = toml::from_str(
        &std::fs::read_to_string(space_dir.join("say-hi-back/_category.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(category.name, name);

    new(
        project.path(),
        NewKind::Post {
            path: "say-hi-back/say-hi-back".to_owned(),
            title: name.to_owned(),
        },
    )
    .unwrap();
    let raw = std::fs::read_to_string(space_dir.join("say-hi-back/say-hi-back.typ")).unwrap();
    let (frontmatter, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
    assert_eq!(frontmatter.title, name);
    assert!(frontmatter.draft, "a new post starts as a draft: {raw}");
    assert!(frontmatter.tags.is_empty(), "{raw}");
}

#[test]
fn new_post_renders_typst_punctuation_literally_in_the_heading() {
    let project = tempfile::tempdir().unwrap();
    let category = project.path().join("content/news/general");
    std::fs::create_dir_all(&category).unwrap();
    let title = r#"Writing *notes* about #draft, $x$, [[entry]], "quotes" \ back -- C++"#;

    new(
        project.path(),
        NewKind::Post {
            path: "news/general".to_owned(),
            title: title.to_owned(),
        },
    )
    .unwrap();

    let slug = name_slug(title).unwrap();
    let raw = std::fs::read_to_string(category.join(format!("{slug}.typ"))).unwrap();
    let (frontmatter, body) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
    assert_eq!(frontmatter.title, title);
    let html =
        sakka_content::compiler::typst_compiler::compile_typst(&body, &[], "", "/media").unwrap();
    assert!(html.contains(&format!("<h2>{title}</h2>")), "{html}");
    assert!(html.contains("<p>Write your content here.</p>"), "{html}");
}

/// The post template names its space and category in a TOML comment, so a
/// directory name that breaks the identifier rule is refused before anything
/// is written; the site build would leave such a post out anyway.
#[test]
fn new_post_refuses_a_space_or_category_that_breaks_the_identifier_rule() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("content/my space/general")).unwrap();
    std::fs::create_dir_all(project.path().join("content/news/my category")).unwrap();
    for (path, expected) in [
        (
            "my space/general",
            "Space 'my space' may contain only letters",
        ),
        (
            "news/my category",
            "Category 'my category' may contain only letters",
        ),
    ] {
        let error = new(
            project.path(),
            NewKind::Post {
                path: path.to_owned(),
                title: "Hello".to_owned(),
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains(expected), "{path}: {error}");
        assert!(
            !project
                .path()
                .join("content")
                .join(path)
                .join("hello.typ")
                .exists(),
            "{path}: no post is written"
        );
    }
}
