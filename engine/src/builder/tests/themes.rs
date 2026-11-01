//! Builder themes regression tests.

use super::*;

mod identity;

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
        "[]",
        &[],
        None,
        false,
        None,
        &std::collections::HashMap::new(),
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
        "[]",
        &[],
        None,
        false,
        None,
        &std::collections::HashMap::new(),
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

// ── Stylesheet order ──────────────────────────────────────────────────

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
