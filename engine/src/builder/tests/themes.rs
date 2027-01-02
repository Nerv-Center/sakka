//! Builder themes regression tests.

use super::*;

mod identity;

#[tokio::test]
async fn build_requires_a_listed_theme_for_homepage_and_space() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("sakka.toml"),
        "title = 'Test'\nbase_url = 'https://example.com'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(root).unwrap();
    let themes = root.join("themes");
    let base = themes.join("vanilla-base/theme.toml");
    let manifest = fs::read_to_string(&base).unwrap();
    fs::write(
        base,
        format!("{manifest}\n[background]\neffect = 'stars'\n"),
    )
    .unwrap();
    for dir in [root.join("outside"), themes.join("Editorial")] {
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("theme.toml"),
            "inherits = 'vanilla-base'\n[background]\neffect = 'snow'\n[components.cards]\nimage_style = 'gallery'\n",
        )
        .unwrap();
    }

    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('news','News','blog')")
        .execute(&pool)
        .await
        .unwrap();
    let articles = root.join("content/news/articles");
    fs::create_dir_all(&articles).unwrap();
    fs::write(
        articles.join("hello.typ"),
        "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\n= Hello",
    )
    .unwrap();

    let output = root.join("public");
    let queue = crate::builder::BuildQueue::new(root.into(), output.clone(), pool.clone());
    for name in ["../outside", "editorial"] {
        sakka_db::settings::set(&pool, "site.homepage_theme", name)
            .await
            .unwrap();
        sakka_db::theme_assignments::set(&pool, "space.news", name)
            .await
            .unwrap();
        let report = queue.build().await.unwrap();
        let site = crate::publication::Snapshot::open(&output).unwrap();
        let js = fs::read_to_string(site.path().join("static/bg-config.js")).unwrap();
        let scopes: serde_json::Value = serde_json::from_str(
            js.strip_prefix("window.__sakka_bg_scopes=")
                .unwrap()
                .strip_suffix(';')
                .unwrap(),
        )
        .unwrap();
        assert_eq!(scopes["homepage"]["effect"], "stars", "{name}");
        let html = fs::read_to_string(site.path().join("blogs/news/index.html")).unwrap();
        assert!(html.contains("News") && !html.contains(&format!("/static/themes/{name}/")));
        assert!(report.theme_exclusions.iter().any(|entry| {
            entry.theme == name
                && entry.reason.contains("space.news")
                && entry.reason.contains("missing")
        }));
        let (theme, card, _) = resolve_space_theme(
            &pool,
            &themes,
            "space.news",
            "vanilla-base",
            &mut Default::default(),
        )
        .await
        .unwrap();
        assert_eq!(theme.as_deref(), Some("vanilla-base"));
        assert_eq!(card.as_deref(), Some("dominant"));
    }
    drop(queue);
    sakka_db::test_support::cleanup(pool).await;
}

#[test]
fn nested_theme_assets_overlay_all_ancestors() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    let output = tmp.path().join("out");
    write_theme_with_static(&themes, "base", "base {}");
    fs::write(themes.join("base/static/components.js"), "base script").unwrap();
    write_theme_with_static(&themes, "middle", "middle {}");
    fs::write(themes.join("middle/theme.toml"), "inherits = \"base\"\n").unwrap();
    fs::create_dir_all(themes.join("child")).unwrap();
    fs::write(themes.join("child/theme.toml"), "inherits = \"middle\"\n").unwrap();
    copy_theme_static_assets(&themes, &output, "child", &["child"]).unwrap();
    for target in [output.join("static"), output.join("static/themes/child")] {
        assert_eq!(
            fs::read_to_string(target.join("components.js")).unwrap(),
            "base script"
        );
        assert!(
            fs::read_to_string(target.join("style.css"))
                .unwrap()
                .contains("middle {}")
        );
    }
}

#[test]
fn merge_component_cfg_db_wins_manifest_fills() {
    let db = serde_json::json!({ "depth": "elevated" });
    let mut m = std::collections::BTreeMap::new();
    m.insert("depth".to_string(), "flat".to_string());
    m.insert("borders".to_string(), "none".to_string());
    let merged = merge_component_cfg(&db, Some(&m));
    assert_eq!(merged["depth"], "elevated", "db wins");
    assert_eq!(merged["borders"], "none", "manifest fills the gap");
    // nothing set + no manifest → empty object (generator defaults apply)
    let empty = merge_component_cfg(&serde_json::json!({}), None);
    assert_eq!(empty, serde_json::json!({}));
}

/// The real-world bug: a theme that fails to parse (here, a broken extra
/// theme a space is assigned to) must not take down the entire build.
/// The broken theme is excluded with an error logged, the build
/// completes, and the affected space renders on the default theme
/// instead of 500ing the whole site.
#[test]
fn build_survives_a_broken_non_default_theme() {
    let tmp = TempDir::new().unwrap();
    broken_theme_project(&tmp);
    let out_dir = tmp.path().join("public");

    let result = build(
        tmp.path(),
        &out_dir,
        false,
        &sakka_db::settings::SiteOverrides::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &std::collections::HashMap::new(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    );
    assert!(
        result.is_ok(),
        "a broken non-default theme must not fail the build: {result:?}"
    );

    let index_html = fs::read_to_string(out_dir.join("blogs").join("kernel").join("index.html"))
        .expect("the space assigned to the broken theme must still render");
    assert!(
        !index_html.contains("/static/themes/broken"),
        "the space must fall back to the default theme's static assets, not the excluded theme's:\n{index_html}"
    );
    assert!(
        index_html.contains("Kernel"),
        "the space's own content must still render:\n{index_html}"
    );

    let post_html = fs::read_to_string(
        out_dir
            .join("blogs")
            .join("kernel")
            .join("notes")
            .join("hello")
            .join("index.html"),
    )
    .expect("a post in the affected space must still render on the default theme");
    assert!(
        post_html.contains("Hello"),
        "the post content must still render:\n{post_html}"
    );
}

/// The other real-world bug: a `theme_assignments` row whose slug has no
/// directory under `themes/` at all (the theme was deleted after being
/// assigned) must not fail the build either — it warns and falls back to
/// the default theme, same as a broken theme's exclusion.
#[tokio::test]
async fn build_async_survives_a_dangling_theme_assignment() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();

    let space_dir = tmp.path().join("content").join("kernel").join("notes");
    fs::create_dir_all(&space_dir).unwrap();
    fs::write(
        space_dir.join("hello.typ"),
        "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\n= Hello",
    )
    .unwrap();

    let pool = sakka_db::test_support::pool().await;
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "kernel".into(),
            name: "Kernel".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();

    // Dangling: "ghost" has no directory under themes/ at all — e.g. the
    // theme was deleted after this space was assigned to it.
    sakka_db::theme_assignments::set(&pool, "space.kernel", "ghost")
        .await
        .unwrap();

    let out_dir = tmp.path().join("public");
    let result = crate::builder::BuildQueue::new(tmp.path().to_path_buf(), out_dir.clone(), pool)
        .build()
        .await;
    assert!(
        result.is_ok(),
        "a dangling theme_assignments row must not fail the build: {result:?}"
    );

    let snapshot = crate::publication::Snapshot::open(&out_dir).unwrap();
    let out_dir = snapshot.path();
    let index_html = fs::read_to_string(out_dir.join("blogs").join("kernel").join("index.html"))
        .expect("the space with a dangling assignment must still render");
    assert!(
        !index_html.contains("/static/themes/ghost"),
        "the space must fall back to the default theme's (vanilla-base) static assets:\n{index_html}"
    );
    assert!(
        index_html.contains("Kernel"),
        "the space's own content must still render:\n{index_html}"
    );
}

// ── resolve_space_theme: the dangling-assignment fallback in isolation ─
//
// `build_async_survives_a_dangling_theme_assignment` above proves the
// build doesn't crash — but that's actually commit 1's `load_lenient`
// exclusion mechanism doing the work one layer later; it still passes
// even with the `is_dir()` check below reverted to a bare `.ok()`. The
// tests below exercise `resolve_space_theme` directly so they fail on
// exactly that revert, by asserting the one thing nothing else
// backstops: the card-style fallback.

/// A dangling assignment falls back to the default theme AND that
/// theme's card style — not just a theme name that happens to render.
/// Reverting the `is_dir()` check (back to a bare `.ok()`) would let
/// "ghost" through as the effective theme; `theme_card_default` would
/// then resolve against a theme with no directory, no DB config, and no
/// manifest to read — silently `None` — so this assertion is what
/// catches that regression, not just "the build still succeeds".
#[tokio::test]
async fn resolve_space_theme_dangling_assignment_falls_back_card_default_too() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let themes_dir = tmp.path().join("themes");
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_assignments::set(&pool, "space.kernel", "ghost")
        .await
        .unwrap();

    let mut cache = std::collections::HashMap::new();
    let (theme, card_default, notice) = resolve_space_theme(
        &pool,
        &themes_dir,
        "space.kernel",
        "vanilla-base",
        &mut cache,
    )
    .await
    .unwrap();

    assert_eq!(
        theme.as_deref(),
        Some("vanilla-base"),
        "a dangling assignment must fall back to the default theme"
    );
    // vanilla-base's theme.toml declares [components.cards] image_style = "dominant".
    assert_eq!(
        card_default.as_deref(),
        Some("dominant"),
        "the card-default fallback must resolve against the DEFAULT theme's manifest, \
         not silently disappear because the dangling slug has no manifest of its own"
    );
    let notice = notice.expect("a dangling assignment must produce an exclusion notice");
    assert_eq!(notice.theme, "ghost");
    assert!(
        notice.reason.contains("space.kernel"),
        "the reason must name the scope: {}",
        notice.reason
    );
}

/// A space without its own assignment renders with the site default theme
/// the build resolved (the `site.default_theme` setting over `sakka.toml`),
/// not with a `default` row in `theme_assignments`.
#[tokio::test]
async fn resolve_space_theme_without_an_assignment_uses_the_site_default() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let themes_dir = tmp.path().join("themes");
    fs::create_dir_all(themes_dir.join("editorial")).unwrap();
    fs::write(
        themes_dir.join("editorial/theme.toml"),
        "name = \"Editorial\"\ninherits = \"vanilla-base\"\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;

    let mut cache = std::collections::HashMap::new();
    let (theme, _, notice) =
        resolve_space_theme(&pool, &themes_dir, "space.kernel", "editorial", &mut cache)
            .await
            .unwrap();

    assert_eq!(theme.as_deref(), Some("editorial"));
    assert!(notice.is_none());
}

/// The healthy case: a live assignment is used as-is, its own card
/// default resolves, and no exclusion notice is produced.
#[tokio::test]
async fn resolve_space_theme_live_assignment_is_used_as_is() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let themes_dir = tmp.path().join("themes");
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_assignments::set(&pool, "space.kernel", "vanilla-base")
        .await
        .unwrap();

    let mut cache = std::collections::HashMap::new();
    let (theme, card_default, notice) = resolve_space_theme(
        &pool,
        &themes_dir,
        "space.kernel",
        "vanilla-base",
        &mut cache,
    )
    .await
    .unwrap();

    assert_eq!(theme.as_deref(), Some("vanilla-base"));
    assert_eq!(card_default.as_deref(), Some("dominant"));
    assert!(
        notice.is_none(),
        "a live assignment must not produce an exclusion notice"
    );
}

#[test]
fn inject_theme_tokens_appends_identity_vars() {
    let tmp = TempDir::new().unwrap();
    let tokens_json = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scaffold/themes/vanilla-base/tokens.json"
    ));
    let original_css = ":root{--bg:#fff;}";
    let (themes_dir, out_dir) = setup_base_only_theme(&tmp, tokens_json, original_css);

    inject_theme_identity(&themes_dir, "mybase", &out_dir).unwrap();

    let result = fs::read_to_string(out_dir.join("style.css")).unwrap();

    // Original content is preserved (we append, not replace)
    assert!(
        result.contains("--bg:#fff;"),
        "original css must be preserved: {result}"
    );

    // Light identity token appended
    assert!(
        result.contains("--bg: #fafafa;"),
        "light --bg must be appended: {result}"
    );

    // Dark identity token appended
    assert!(
        result.contains("--bg: #141414;"),
        "dark --bg must be appended: {result}"
    );

    // Separator comment is present
    assert!(
        result.contains("/* identity */"),
        "sentinel comment must be present: {result}"
    );
}

#[test]
fn inject_theme_tokens_noop_when_no_tokens_json() {
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("bare");
    fs::create_dir_all(&theme_dir).unwrap();
    // No tokens.json, no identity.css — must be a no-op.
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let original_css = ":root{--fg:#000;}";
    fs::write(out_dir.join("style.css"), original_css).unwrap();

    inject_theme_identity(&themes_dir, "bare", &out_dir).unwrap();

    let result = fs::read_to_string(out_dir.join("style.css")).unwrap();
    assert_eq!(
        result, original_css,
        "style.css must be unchanged when no tokens.json"
    );
}

#[test]
fn inject_theme_tokens_emitted_block_comes_after_existing() {
    // The emitted identity-token `:root` block is appended, so it acts as
    // a cascade override over the static declarations that precede it.
    let tmp = TempDir::new().unwrap();
    let tokens_json = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scaffold/themes/vanilla-base/tokens.json"
    ));
    let original_css = ":root{--bg:#fff;}";
    let (themes_dir, out_dir) = setup_base_only_theme(&tmp, tokens_json, original_css);

    inject_theme_identity(&themes_dir, "mybase", &out_dir).unwrap();

    let result = fs::read_to_string(out_dir.join("style.css")).unwrap();

    // Both declarations must be present
    let orig_pos = result
        .find("--bg:#fff;")
        .expect("original declaration must be present");
    // The emitted token has a space after colon: `--bg: #fafafa;`
    let emitted_pos = result
        .find("--bg: #fafafa;")
        .expect("emitted --bg declaration must be present");

    assert!(
        orig_pos < emitted_pos,
        "original declaration (at byte {orig_pos}) must come BEFORE \
         the emitted token override (at byte {emitted_pos})"
    );
}

#[test]
fn inject_theme_tokens_output_survives_minify() {
    // After inject_theme_identity, the output style.css must be valid CSS
    // that the minifier can process without panicking, and the minified
    // result must still carry the identity token values.
    let tmp = TempDir::new().unwrap();
    let tokens_json = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scaffold/themes/vanilla-base/tokens.json"
    ));
    let (themes_dir, out_dir) = setup_base_only_theme(&tmp, tokens_json, ":root{--bg:#fff;}");

    inject_theme_identity(&themes_dir, "mybase", &out_dir).unwrap();

    let css = fs::read_to_string(out_dir.join("style.css")).unwrap();
    let result = sakka_css::minify(&css);
    assert!(
        result.warnings.is_empty(),
        "injected css parses clean: {:?}",
        result.warnings
    );
    let minified = result.css;

    assert!(!minified.is_empty(), "minified output must be non-empty");
    // Minifier strips spaces around colon: `--bg: #fafafa` → `--bg:#fafafa`
    assert!(
        minified.contains("--bg:#fafafa"),
        "minified output must contain the emitted --bg token value; got:\n{minified}"
    );
}

#[test]
fn inject_theme_tokens_graceful_on_malformed_tokens() {
    // When tokens.json is malformed the function must not panic and must
    // leave style.css completely unchanged.
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("broken");
    fs::create_dir_all(&theme_dir).unwrap();
    fs::write(theme_dir.join("tokens.json"), "{ broken").unwrap();

    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let original_css = ":root{--bg:#fff;}";
    fs::write(out_dir.join("style.css"), original_css).unwrap();

    // Must not panic
    inject_theme_identity(&themes_dir, "broken", &out_dir).unwrap();

    let result = fs::read_to_string(out_dir.join("style.css")).unwrap();
    assert_eq!(
        result, original_css,
        "style.css must be unchanged when tokens.json is malformed; got:\n{result}"
    );
}

#[test]
fn inject_theme_identity_emits_base_plus_delta() {
    // A child theme's delta tokens override the base values; base-only
    // tokens are inherited unchanged.
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");

    // Base theme: vanilla-base tokens.json (has --bg: #fafafa, --max-width: 48rem)
    let base_dir = themes_dir.join("base");
    fs::create_dir_all(&base_dir).unwrap();
    let base_tokens = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scaffold/themes/vanilla-base/tokens.json"
    ));
    fs::write(base_dir.join("tokens.json"), base_tokens).unwrap();

    // Child theme: inherits "base", overrides color.paper → #0d100e.
    let child_dir = themes_dir.join("child");
    fs::create_dir_all(&child_dir).unwrap();
    fs::write(child_dir.join("theme.toml"), "inherits = \"base\"\n").unwrap();
    // Minimal delta: only override the paper token.
    let delta_tokens = r##"{
  "color": {
"paper": { "$type": "color", "$value": "#0d100e", "$extensions": { "sakka": { "cssVar": "--bg", "dark": "#0d100e" } } }
  }
}"##;
    fs::write(child_dir.join("tokens.json"), delta_tokens).unwrap();

    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("style.css"), ":root{}").unwrap();

    inject_theme_identity(&themes_dir, "child", &out_dir).unwrap();

    let result = fs::read_to_string(out_dir.join("style.css")).unwrap();

    // Delta override: child's --bg replaces base's #fafafa.
    assert!(
        result.contains("--bg: #0d100e;"),
        "child delta must override --bg to #0d100e; got:\n{result}"
    );
    // Inherited token: --max-width comes from the base unchanged.
    assert!(
        result.contains("--max-width: 48rem;"),
        "inherited --max-width from base must be present; got:\n{result}"
    );
    // Base value (#fafafa) must NOT appear — delta completely replaces it.
    assert!(
        !result.contains("--bg: #fafafa;"),
        "base --bg (#fafafa) must be absent when child overrides it; got:\n{result}"
    );
}

#[test]
fn inject_theme_identity_appends_skin() {
    // A theme with an identity.css in its root gets that CSS appended to
    // style.css after the token block (or as the sole appended content).
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    let theme_dir = themes_dir.join("skinned");
    fs::create_dir_all(&theme_dir).unwrap();
    // No tokens.json — skin only.
    fs::write(theme_dir.join("identity.css"), ".post{color:red}").unwrap();

    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("style.css"), ":root{}").unwrap();

    inject_theme_identity(&themes_dir, "skinned", &out_dir).unwrap();

    let result = fs::read_to_string(out_dir.join("style.css")).unwrap();
    assert!(
        result.contains(".post{color:red}"),
        "identity.css skin must be appended to style.css; got:\n{result}"
    );
}

#[test]
fn requested_preview_theme_gets_its_stylesheet() {
    // An explicitly requested theme gets a built stylesheet even when no
    // published page uses it. Editor previews build into a private directory.
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    let out_dir = tmp.path().join("out");

    write_theme_with_static(&themes_dir, "vanilla-base", ":root{--used:1}");
    write_theme_with_static(&themes_dir, "terminal", ":root{--unused:1}");

    // "vanilla-base" is the default (used) theme; "terminal" is unreferenced.
    copy_theme_static_assets(
        &themes_dir,
        &out_dir,
        "vanilla-base",
        &["vanilla-base", "terminal"],
    )
    .unwrap();

    // The unused theme still has a namespaced stylesheet built from its source.
    let unused = out_dir
        .join("static")
        .join("themes")
        .join("terminal")
        .join("style.css");
    let unused_css = fs::read_to_string(&unused)
        .unwrap_or_else(|_| panic!("unused theme must get a stylesheet at {}", unused.display()));
    assert!(unused_css.contains("--unused:1"), "got:\n{unused_css}");

    // The default theme is built both namespaced and at the /static root.
    let used = out_dir
        .join("static")
        .join("themes")
        .join("vanilla-base")
        .join("style.css");
    assert!(fs::read_to_string(&used).unwrap().contains("--used:1"));
    let root = out_dir.join("static").join("style.css");
    assert!(fs::read_to_string(&root).unwrap().contains("--used:1"));
}

#[test]
fn production_build_does_not_publish_unassigned_theme_assets() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'https://example.com'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let themes_dir = tmp.path().join("themes");
    write_theme_with_static(&themes_dir, "unpublished", "CTF{unpublished_theme_css}");
    let out_dir = tmp.path().join("public");
    build(
        tmp.path(),
        &out_dir,
        false,
        &sakka_db::settings::SiteOverrides::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        &std::collections::HashMap::new(),
        &crate::media_read::NoMediaRows,
        Default::default(),
    )
    .unwrap();
    assert!(out_dir.join("static/style.css").is_file());
    assert!(
        !out_dir.join("static/themes/unpublished").exists(),
        "unused theme assets must not enter the published output"
    );
}

#[test]
fn invalid_unused_inheritance_does_not_abort_asset_publication() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    let output = tmp.path().join("out");
    write_theme_with_static(&themes, "valid", ":root{--valid:1}");
    write_theme_with_static(&themes, "broken", ":root{--broken:1}");
    fs::write(themes.join("broken/theme.toml"), "inherits = 'missing'").unwrap();

    copy_theme_static_assets(&themes, &output, "valid", &["valid", "broken"]).unwrap();
    assert!(output.join("static/themes/valid/style.css").is_file());
    assert!(!output.join("static/themes/broken").exists());
    assert!(copy_theme_static_assets(&themes, &output, "broken", &["broken"]).is_err());
}

#[tokio::test]
#[cfg(feature = "serve")]
async fn structure_resolution_overlays_default_scope_override() {
    // The build resolves manifest defaults ⊕ the theme's "structure"
    // default-scope override, so a stored override reaches the rendered site.
    let tmp = TempDir::new().unwrap();
    let project_dir = tmp.path();
    let themes_dir = project_dir.join("themes");
    write_theme_with_structure(&themes_dir, "termo");
    // A second theme with no manifest contributes nothing to the map.
    fs::create_dir_all(themes_dir.join("plain")).unwrap();

    let pool = sakka_db::test_support::pool().await;

    // No override yet → manifest defaults surface (chrome=on, scanlines=on).
    let resolved = resolve_structure_by_theme(project_dir, &pool)
        .await
        .unwrap();
    let termo = resolved.get("termo").expect("structured theme present");
    assert_eq!(termo.get("chrome").map(String::as_str), Some("on"));
    assert_eq!(termo.get("scanlines").map(String::as_str), Some("on"));
    assert!(
        !resolved.contains_key("plain"),
        "theme without structure is absent"
    );

    // Persist a site-wide override flipping chrome off; the resolved map
    // must reflect it while leaving the un-overridden variant at its default.
    let delta: std::collections::BTreeMap<String, String> =
        [("chrome".to_string(), "off".to_string())].into();
    sakka_db::theme_configs::set(
        &pool,
        "termo",
        "default",
        "structure",
        &serde_json::to_value(&delta).unwrap(),
    )
    .await
    .unwrap();

    let resolved = resolve_structure_by_theme(project_dir, &pool)
        .await
        .unwrap();
    let termo = resolved.get("termo").unwrap();
    assert_eq!(
        termo.get("chrome").map(String::as_str),
        Some("off"),
        "default-scope override must win over the manifest default"
    );
    assert_eq!(
        termo.get("scanlines").map(String::as_str),
        Some("on"),
        "un-overridden variant keeps its manifest default"
    );
}

#[test]
fn base_theme_does_not_link_a_well_known_protocol_path() {
    let template = include_str!("../../../scaffold/themes/vanilla-base/base.html");
    assert!(!template.contains("/.well-known/traffic-advice"));
}

#[cfg(unix)]
#[tokio::test]
async fn resolve_space_theme_reads_the_card_default_off_the_runtime_thread() {
    const MANIFEST: &str = "name = \"Editorial\"\n\n[components.cards]\nimage_style = \"banner\"\n";
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    fs::create_dir_all(themes_dir.join("editorial")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_assignments::set(&pool, "space.kernel", "editorial")
        .await
        .unwrap();
    let request = {
        let (pool, themes_dir) = (pool.clone(), themes_dir.clone());
        async move {
            let mut cache = std::collections::HashMap::new();
            resolve_space_theme(&pool, &themes_dir, "space.kernel", "editorial", &mut cache).await
        }
    };
    let manifest = themes_dir.join("editorial/theme.toml");
    let (theme, card_default, notice) =
        crate::test_fifo::assert_reads_off_runtime(&manifest, MANIFEST.as_bytes(), request)
            .await
            .unwrap();
    assert_eq!(theme.as_deref(), Some("editorial"));
    assert_eq!(card_default.as_deref(), Some("banner"));
    assert!(notice.is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn structure_resolution_reads_manifests_off_the_runtime_thread() {
    let tmp = TempDir::new().unwrap();
    let project_dir = tmp.path().to_path_buf();
    write_theme_with_structure(&project_dir.join("themes"), "termo");
    let manifest = project_dir.join("themes/termo/theme.toml");
    let contents = fs::read(&manifest).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let request = {
        let pool = pool.clone();
        async move { resolve_structure_by_theme(&project_dir, &pool).await }
    };
    let resolved = crate::test_fifo::assert_reads_off_runtime(&manifest, &contents, request)
        .await
        .unwrap();
    let termo = resolved.get("termo").expect("structured theme present");
    assert_eq!(termo.get("chrome").map(String::as_str), Some("on"));
}

#[cfg(unix)]
#[tokio::test]
async fn component_vars_read_manifests_off_the_runtime_thread() {
    const MANIFEST: &str = "name = \"Flat\"\n\n[components.cards]\ndepth = \"flat\"\n";
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    fs::create_dir_all(themes_dir.join("flat")).unwrap();
    let output = tmp.path().join("out");
    let style = output.join("static/themes/flat/style.css");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    fs::write(&style, "body {}\n").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let request = {
        let (pool, themes_dir) = (pool.clone(), themes_dir.clone());
        async move {
            crate::builder::enrichment::append_component_vars(&output, &themes_dir, &pool, "flat")
                .await
        }
    };
    let manifest = themes_dir.join("flat/theme.toml");
    crate::test_fifo::assert_reads_off_runtime(&manifest, MANIFEST.as_bytes(), request)
        .await
        .unwrap();
    let css = fs::read_to_string(&style).unwrap();
    assert!(css.starts_with("body {}\n"), "{css}");
    assert!(css.contains("--shadow: none;"), "{css}");
}

/// The component styles step returns only once its appends have reached the
/// stylesheets, so the steps after it read and append to finished files.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn component_vars_finish_their_appends_before_returning() {
    let tmp = TempDir::new().unwrap();
    let themes_dir = tmp.path().join("themes");
    fs::create_dir_all(themes_dir.join("flat")).unwrap();
    let output = tmp.path().join("out");
    let style = output.join("static/themes/flat/style.css");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let request = async move {
        crate::builder::enrichment::append_component_vars(&output, &themes_dir, &pool, "flat").await
    };
    let (appended, written) = crate::test_fifo::assert_write_finishes(&style, request).await;
    appended.unwrap();
    let written = String::from_utf8(written).unwrap();
    assert!(written.contains("/* component vars"), "{written}");
}
