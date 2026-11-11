use super::*;
use serde_json::json;
use tempfile::TempDir;

async fn put_appearance(
    state: &Arc<AppState>,
    auth: &AuthUser,
    name: &str,
    scope: &str,
    key: &str,
    body: Value,
) -> Result<Json<SavedFlagScope>, ApiError> {
    let headers = crate::api::settings_scoped::test_headers_for(state, auth.id).await;
    sakka_db::operators::grant(&state.pool, auth.id).await?;
    super::put_appearance(state, auth, &headers, name, scope, key, body).await
}

/// The site default and homepage themes a build resolved.
fn site(default: &str, homepage: &str) -> crate::site_themes::SiteThemes {
    crate::site_themes::SiteThemes {
        default: default.to_string(),
        homepage: homepage.to_string(),
    }
}

fn write_theme(themes: &std::path::Path) {
    let t = themes.join("cosmos");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(
        t.join("theme.toml"),
        "name = \"Cosmos\"\n\n[background]\neffect = \"starfield\"\nstars = 600\n",
    )
    .unwrap();
}

/// A background config whose only payload is the backdrop (effect "none")
/// must still be emitted to bg-config.js - the old effect-only keep filter
/// silently dropped backdrop-only scopes and no backdrop ever reached the
/// client.
#[tokio::test]
async fn backdrop_only_background_is_emitted() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes);
    let pool = sakka_db::test_support::pool().await;

    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "default",
        BACKGROUND_KEY,
        &serde_json::json!({
            "effect": "none",
            "backdrop": { "image": "test-mascot.png", "height": "80vh",
                          "fade": "medium", "mode": "scroll", "visible": true }
        }),
    )
    .await
    .unwrap();

    let map = resolve_scope_map(
        &pool,
        &themes,
        &site("vanilla-base", "vanilla-base"),
        BACKGROUND_KEY,
    )
    .await
    .unwrap();
    let v = map
        .get("default")
        .expect("backdrop-only scope must be kept");
    assert_eq!(
        v.pointer("/backdrop/image").and_then(|x| x.as_str()),
        Some("test-mascot.png")
    );

    // ...but an invisible or media-less backdrop still emits nothing.
    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "default",
        BACKGROUND_KEY,
        &serde_json::json!({
            "effect": "none",
            "backdrop": { "image": "x.png", "visible": false }
        }),
    )
    .await
    .unwrap();
    let map = resolve_scope_map(
        &pool,
        &themes,
        &site("vanilla-base", "vanilla-base"),
        BACKGROUND_KEY,
    )
    .await
    .unwrap();
    assert!(
        map.get("default").is_none(),
        "hidden backdrop is not emitted"
    );
}

#[tokio::test]
async fn resolve_background_cascades_default_then_space() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes);
    let pool = sakka_db::test_support::pool().await;

    // No overrides yet → manifest default surfaces.
    let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
        .await
        .unwrap();
    assert_eq!(
        v.get("effect").and_then(|x| x.as_str()),
        Some("starfield"),
        "manifest default"
    );

    // A site-wide (default-scope) override is inherited by a space scope.
    sakka_db::theme_configs::set(
        &pool,
        "cosmos",
        "default",
        BACKGROUND_KEY,
        &json!({"effect": "lava"}),
    )
    .await
    .unwrap();
    let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
        .await
        .unwrap();
    assert_eq!(
        v.get("effect").and_then(|x| x.as_str()),
        Some("lava"),
        "default inherited by space"
    );

    // The space's own override wins — whole-object replace, not merge.
    sakka_db::theme_configs::set(
        &pool,
        "cosmos",
        "space.kernel",
        BACKGROUND_KEY,
        &json!({"effect": "prism"}),
    )
    .await
    .unwrap();
    let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
        .await
        .unwrap();
    assert_eq!(
        v.get("effect").and_then(|x| x.as_str()),
        Some("prism"),
        "space wins"
    );
    assert!(v.get("stars").is_none(), "whole-object replace, not merge");
}

fn write_terminal_theme(themes: &std::path::Path) {
    let t = themes.join("terminal");
    std::fs::create_dir_all(&t).unwrap();
    // terminal ships effect = "none" so its scopes should be excluded
    std::fs::write(
        t.join("theme.toml"),
        "name = \"Terminal\"\n\n[background]\neffect = \"none\"\n",
    )
    .unwrap();
}

fn space_row(slug: &str) -> sakka_db::spaces::SpaceRow {
    sakka_db::spaces::SpaceRow {
        slug: slug.to_string(),
        name: slug.to_string(),
        description: None,
        theme: None,
        space_type: "blog".to_string(),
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
    }
}

#[tokio::test]
async fn resolve_scope_map_theme_aware_filters_none() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes); // cosmos: effect = "starfield"
    write_terminal_theme(&themes); // terminal: effect = "none"
    let pool = sakka_db::test_support::pool().await;

    // cosmos is the site default (→ "default" and "homepage" scopes use it).
    // The "kernel" space is assigned the terminal theme (effect = none → excluded).
    sakka_db::theme_assignments::set(&pool, "space.kernel", "terminal")
        .await
        .unwrap();
    sakka_db::spaces::insert(&pool, &space_row("kernel"))
        .await
        .unwrap();

    let map = resolve_scope_map(&pool, &themes, &site("cosmos", "cosmos"), BACKGROUND_KEY)
        .await
        .unwrap();

    // "default" scope → cosmos → starfield → included
    assert!(
        map.contains_key("default"),
        "default (cosmos/starfield) should be included"
    );
    assert_eq!(
        map["default"].get("effect").and_then(|e| e.as_str()),
        Some("starfield"),
    );
    // "space.kernel" → terminal → none → excluded
    assert!(
        !map.contains_key("space.kernel"),
        "terminal/none should be excluded"
    );
}

#[test]
fn appearance_value_is_safe_accepts_real_values_rejects_injection() {
    // Realistic background + decoration values pass.
    assert!(appearance_value_is_safe(&json!({
        "effect": "starfield", "stars": 600, "drift": "left", "parallax": true
    })));
    assert!(appearance_value_is_safe(&json!([
        {"url": "/media/clouds.png", "placement": "wallpaper", "size": "cover",
         "position": "top center", "blend": "multiply", "opacity": 80, "visible": true}
    ])));
    // A CSS-breakout in any string field is rejected.
    assert!(!appearance_value_is_safe(
        &json!({"effect": "x; } body{display:none"})
    ));
    assert!(!appearance_value_is_safe(
        &json!([{"customSize": "1px;} html{}"}])
    ));
    assert!(!appearance_value_is_safe(&json!({"target": "<script>"})));
}

// ── appearance_value_within_limits (FINDING 8: size/key-count/depth cap) ──

#[test]
fn appearance_value_within_limits_rejects_many_keys_accepts_normal_backdrop() {
    // Thousands of individually-valid short keys must still be rejected
    // as a whole — `appearance_value_is_safe` alone would accept this,
    // since every leaf string is short and injection-free.
    let mut huge = serde_json::Map::new();
    for i in 0..5000 {
        huge.insert(format!("k{i}"), json!(1));
    }
    let huge = Value::Object(huge);
    assert!(
        appearance_value_is_safe(&huge),
        "every leaf is individually safe"
    );
    assert!(
        !appearance_value_within_limits(&huge),
        "thousands of keys must be rejected by the size/count cap"
    );

    // A normal backdrop-carrying background blob is unaffected.
    let normal = json!({
        "effect": "none",
        "backdrop": { "image": "test-mascot.png", "height": "80vh",
                      "fade": "medium", "mode": "scroll", "visible": true }
    });
    assert!(
        appearance_value_within_limits(&normal),
        "a normal backdrop blob must pass"
    );
}

#[test]
fn appearance_value_within_limits_rejects_deep_nesting() {
    // 20 levels of nesting exceeds the depth cap even though each level
    // has exactly one key (node count stays tiny).
    let mut v = json!("leaf");
    for _ in 0..20 {
        v = json!({ "n": v });
    }
    assert!(
        !appearance_value_within_limits(&v),
        "excess nesting depth must be rejected"
    );
}

#[test]
fn appearance_value_within_limits_rejects_oversized_bytes() {
    // 400 keys stays under the 512-node cap, isolating the byte-size cap:
    // each ~200-char value is individually well under the 256-char
    // per-string limit, but 400 of them serialize past 64 KiB together.
    let mut big = serde_json::Map::new();
    for i in 0..400 {
        big.insert(format!("k{i}"), json!("x".repeat(200)));
    }
    let big = Value::Object(big);
    assert!(
        appearance_value_is_safe(&big),
        "every leaf string is under the 256-char cap"
    );
    assert!(
        !appearance_value_within_limits(&big),
        "oversized serialized value must be rejected by the byte cap"
    );
}

// ── backdrop_height_is_valid (FINDING 5-server: write-boundary height grammar) ──

#[test]
fn backdrop_height_is_valid_matches_reader_grammar() {
    for v in ["92vh", "600px", "40rem"] {
        assert!(backdrop_height_is_valid(v), "should accept {v:?}");
    }
    for v in ["100%", "92VH", "0px", "calc(100vh - 4rem)"] {
        assert!(!backdrop_height_is_valid(v), "should reject {v:?}");
    }
}

#[test]
fn backdrop_height_is_valid_rejects_other_zero_and_malformed_forms() {
    for v in [
        "0vh", "0rem", "0.0px", "00vh", ".5vh", "92.vh", "12345px", "",
    ] {
        assert!(!backdrop_height_is_valid(v), "should reject {v:?}");
    }
    // A tiny but genuinely non-zero height is accepted.
    assert!(
        backdrop_height_is_valid("0.5vh"),
        "0.5vh is non-zero, should accept"
    );
}

// ── put_appearance write-boundary integration (FINDING 5-server + 8) ──

async fn put_test_state(tmp: &std::path::Path) -> Arc<AppState> {
    std::fs::create_dir_all(tmp.join("themes").join("cosmos")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool).await)
}

fn test_auth() -> AuthUser {
    AuthUser {
        id: 1,
        username: "tester".to_string(),
        role: "admin".to_string(),
    }
}

#[tokio::test]
async fn put_background_rejects_invalid_backdrop_height_at_write_boundary() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;
    let auth = test_auth();

    // Grammar-invalid heights are rejected before ever reaching storage.
    for bad_height in ["100%", "92VH", "0px", "calc(100vh - 4rem)"] {
        let body = json!({
            "effect": "none",
            "backdrop": { "image": "mascot.png", "height": bad_height, "visible": true }
        });
        let err = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, body)
            .await
            .expect_err(&format!("height {bad_height:?} must be rejected"));
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }
    assert!(
        sakka_db::theme_configs::get(&state.pool, "cosmos", "default", BACKGROUND_KEY)
            .await
            .unwrap()
            .is_none(),
        "no rejected write may have reached storage"
    );

    // A grammar-valid height is accepted and actually persisted.
    let good = json!({
        "effect": "none",
        "backdrop": { "image": "mascot.png", "height": "80vh", "visible": true }
    });
    let _ = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, good)
        .await
        .expect("valid backdrop height must be accepted");
    let stored = sakka_db::theme_configs::get(&state.pool, "cosmos", "default", BACKGROUND_KEY)
        .await
        .unwrap()
        .expect("value stored");
    assert_eq!(
        stored.pointer("/backdrop/height").and_then(Value::as_str),
        Some("80vh")
    );
}

#[tokio::test]
async fn put_background_ignores_height_when_absent_or_empty() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;
    let auth = test_auth();

    // No `backdrop` object at all — untouched by the new check.
    let no_backdrop = json!({ "effect": "starfield" });
    let _ = put_appearance(
        &state,
        &auth,
        "cosmos",
        "default",
        BACKGROUND_KEY,
        no_backdrop,
    )
    .await
    .expect("a background without backdrop must be unaffected");

    // `backdrop.height` present but empty — treated as "unset", not rejected.
    let empty_height = json!({
        "effect": "none",
        "backdrop": { "image": "mascot.png", "height": "", "visible": true }
    });
    let _ = put_appearance(
        &state,
        &auth,
        "cosmos",
        "default",
        BACKGROUND_KEY,
        empty_height,
    )
    .await
    .expect("an empty backdrop height must not be rejected");
}

#[tokio::test]
async fn put_background_rejects_oversized_value_at_write_boundary() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;
    let auth = test_auth();

    // Thousands of short, individually-valid keys must be rejected as a whole.
    let mut huge = serde_json::Map::new();
    for i in 0..5000 {
        huge.insert(format!("k{i}"), json!("v"));
    }
    let err = put_appearance(
        &state,
        &auth,
        "cosmos",
        "default",
        BACKGROUND_KEY,
        Value::Object(huge),
    )
    .await
    .expect_err("oversized value must be rejected");
    assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);

    // A normal backdrop-carrying background blob is unaffected.
    let normal = json!({
        "effect": "none",
        "backdrop": { "image": "mascot.png", "height": "80vh", "fade": "medium",
                      "mode": "scroll", "visible": true }
    });
    let _ = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, normal)
        .await
        .expect("normal backdrop blob must be accepted");
}

// ── backdrop_media_path_is_valid (FINDING 3: backdrop.image/video reach a
// DOM <img>/<video src>, not a CSS value — is_safe_css_value is the wrong
// check for them) ──

#[test]
fn backdrop_media_path_is_valid_matches_dom_src_sink() {
    // A real retina-suffix filename must be accepted — is_safe_css_value
    // rejected it solely because of the bare '@', which is meaningless in
    // a DOM `.src` sink.
    assert!(backdrop_media_path_is_valid("hero@2x.png"));
    assert!(
        backdrop_media_path_is_valid("bg/hero.png"),
        "subdirectories are allowed"
    );

    // `..` traversal sequences are rejected — even though the browser would
    // normalize `/media/../` off-origin, a media reference has no business
    // climbing out of the media root.
    assert!(
        !backdrop_media_path_is_valid("../../../etc/passwd"),
        "traversal is rejected"
    );
    assert!(
        !backdrop_media_path_is_valid("bg/../secret.png"),
        "embedded traversal is rejected"
    );

    // Protocol-relative and absolute URLs must be rejected — backgrounds.js's
    // mediaUrl() treats anything matching ^(https?:|/) as already a full URL
    // and uses it verbatim, so these are an off-site fetch on every visitor's
    // page load. is_safe_css_value accepted both (no CSS metacharacters).
    assert!(!backdrop_media_path_is_valid("//evil.example/beacon.gif"));
    assert!(!backdrop_media_path_is_valid("https://tracker/x.png"));
    assert!(!backdrop_media_path_is_valid("http://tracker/x.png"));
}

#[test]
fn appearance_value_is_safe_applies_backdrop_media_rule_not_css_rule() {
    // Through the actual write-boundary guard (not just the leaf helper):
    // a background value carrying a retina-suffix backdrop image passes...
    assert!(appearance_value_is_safe(&json!({
        "effect": "none",
        "backdrop": { "image": "hero@2x.png", "visible": true }
    })));
    // ...but the identical '@' in a non-backdrop field is still CSS-unsafe
    // (rejected) — the relaxed rule is scoped to backdrop.image/video only.
    assert!(!appearance_value_is_safe(
        &json!({"effect": "x@import evil"})
    ));
    // An off-site backdrop.video is rejected even though it carries no CSS
    // metacharacter at all.
    assert!(!appearance_value_is_safe(&json!({
        "effect": "none",
        "backdrop": { "video": "https://tracker.example/beacon.mp4", "visible": true }
    })));
}

#[tokio::test]
async fn put_background_accepts_at_sign_rejects_offsite_backdrop_media_at_write_boundary() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;
    let auth = test_auth();

    // A legitimate retina-suffix filename — previously rejected by
    // is_safe_css_value solely because of the '@'.
    let good = json!({
        "effect": "none",
        "backdrop": { "image": "hero@2x.png", "visible": true }
    });
    let _ = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, good)
        .await
        .expect("a retina-suffix backdrop image must be accepted");
    let stored = sakka_db::theme_configs::get(&state.pool, "cosmos", "default", BACKGROUND_KEY)
        .await
        .unwrap()
        .expect("value stored");
    assert_eq!(
        stored.pointer("/backdrop/image").and_then(Value::as_str),
        Some("hero@2x.png")
    );

    // Off-site / protocol-relative backdrop media — previously ACCEPTED by
    // is_safe_css_value (no CSS metacharacters), an off-site beacon vector
    // fetched on every public visitor's page load.
    for bad_media in ["//evil.example/beacon.gif", "https://tracker.example/x.png"] {
        let body = json!({
            "effect": "none",
            "backdrop": { "image": bad_media, "visible": true }
        });
        let err = put_appearance(&state, &auth, "cosmos", "default", BACKGROUND_KEY, body)
            .await
            .expect_err(&format!(
                "off-site backdrop image {bad_media:?} must be rejected"
            ));
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    // A normal relative path with a subdirectory is accepted.
    let good_subdir = json!({
        "effect": "none",
        "backdrop": { "image": "bg/hero.png", "visible": true }
    });
    let _ = put_appearance(
        &state,
        &auth,
        "cosmos",
        "default",
        BACKGROUND_KEY,
        good_subdir,
    )
    .await
    .expect("a plain relative backdrop path must be accepted");
}

#[tokio::test]
async fn resolve_scope_map_drops_css_unsafe_values() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes); // cosmos
    let pool = sakka_db::test_support::pool().await;

    // A malicious background as if written through the generic config door.
    sakka_db::theme_configs::set(
        &pool,
        "cosmos",
        "default",
        BACKGROUND_KEY,
        &json!({"effect": "starfield", "target": "body{} html{display:none"}),
    )
    .await
    .unwrap();

    let map = resolve_scope_map(&pool, &themes, &site("cosmos", "cosmos"), BACKGROUND_KEY)
        .await
        .unwrap();
    // Only the unsafe value is dropped; the rest of the scope still renders.
    assert_eq!(map.get("default"), Some(&json!({"effect": "starfield"})));
}

// ── Decoration media names ───────────────────────────────────────────

fn apostrophe_layer() -> Value {
    json!({
        "id": "a", "placement": "wallpaper", "visible": true,
        "url": "/media/Bob's%20banner.png", "filename": "Bob's banner.png",
        "size": "cover", "position": "center center"
    })
}

/// Media names keep apostrophes (`sanitize_filename` keeps them and
/// `encodeURIComponent` leaves them alone), so a layer's url and filename are
/// media references and display text, not CSS values.
#[tokio::test]
async fn a_decoration_with_an_apostrophe_in_its_file_name_saves_and_renders() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;

    let _ = put_appearance(
        &state,
        &test_auth(),
        "cosmos",
        "default",
        DECORATION_KEY,
        json!([apostrophe_layer()]),
    )
    .await
    .expect("an apostrophe in a media name is accepted");

    let map = resolve_scope_map(
        &state.pool,
        &state.project_dir.join("themes"),
        &site("cosmos", "cosmos"),
        DECORATION_KEY,
    )
    .await
    .unwrap();
    assert_eq!(map.get("default"), Some(&json!([apostrophe_layer()])));
}

/// A row saved before a stricter check must not lose the whole scope: only the
/// value that fails is left out of the emitted config.
#[tokio::test]
async fn an_old_decoration_with_one_bad_value_loses_only_that_value() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes);
    let pool = sakka_db::test_support::pool().await;
    let mut bad = apostrophe_layer();
    bad["size"] = json!("x(");
    bad["id"] = json!("b");
    sakka_db::theme_configs::set(
        &pool,
        "cosmos",
        "default",
        DECORATION_KEY,
        &json!([apostrophe_layer(), bad]),
    )
    .await
    .unwrap();

    let map = resolve_scope_map(&pool, &themes, &site("cosmos", "cosmos"), DECORATION_KEY)
        .await
        .unwrap();

    let mut expected_bad = apostrophe_layer();
    expected_bad["id"] = json!("b");
    expected_bad.as_object_mut().unwrap().remove("size");
    assert_eq!(
        map.get("default"),
        Some(&json!([apostrophe_layer(), expected_bad]))
    );
}

#[tokio::test]
async fn a_rejected_appearance_save_names_the_field() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;
    let mut bad = apostrophe_layer();
    bad["size"] = json!("x(");

    let error = put_appearance(
        &state,
        &test_auth(),
        "cosmos",
        "default",
        DECORATION_KEY,
        json!([apostrophe_layer(), bad]),
    )
    .await
    .expect_err("an unbalanced size is rejected");

    assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
    assert!(format!("{error:?}").contains("[1].size"), "{error:?}");
}

#[test]
fn decoration_media_urls_are_checked_as_urls() {
    let layer = |url: &str| json!([{ "url": url, "placement": "wallpaper" }]);
    assert!(appearance_value_is_safe(&layer("/media/a(1).png")));
    assert!(appearance_value_is_safe(&layer(
        "https://cdn.example/x.png"
    )));
    for url in [
        "//evil.example/x.png",
        "javascript:alert(1)",
        "/media/a\"b.png",
        "/media/a b.png",
        "/media/a
b",
    ] {
        assert!(!appearance_value_is_safe(&layer(url)), "{url:?}");
    }
}
#[tokio::test]
async fn resolve_scope_map_propagates_database_failure() {
    let pool = sakka_db::test_support::pool().await;
    pool.close().await;
    assert!(
        resolve_scope_map(
            &pool,
            Path::new("."),
            &site("vanilla-base", "vanilla-base"),
            BACKGROUND_KEY
        )
        .await
        .is_err()
    );
}

// ── Saving publishes ─────────────────────────────────────────────────────────

/// The background effect, backdrop and decoration are written into the built
/// site, so each save must request the rebuild that publishes it.
#[tokio::test]
async fn saving_background_or_decoration_requests_one_rebuild_each() {
    let tmp = TempDir::new().unwrap();
    let state = put_test_state(tmp.path()).await;
    let auth = test_auth();
    let saves = [
        (BACKGROUND_KEY, json!({ "effect": "grain" })),
        (
            BACKGROUND_KEY,
            json!({ "backdrop": { "image": "mascot.png", "height": "80vh", "visible": true } }),
        ),
        (DECORATION_KEY, json!([{ "image": "leaf.png" }])),
        (DECORATION_KEY, Value::Null),
    ];
    for (key, body) in saves {
        let before = state.build_queue.requested();
        let _ = put_appearance(&state, &auth, "cosmos", "default", key, body.clone())
            .await
            .unwrap();
        assert_eq!(
            state.build_queue.requested(),
            before + 1,
            "{key} save {body} must request one rebuild"
        );
    }
}

/// The homepage takes its background from the theme it renders with, the
/// `site.homepage_theme` setting, not from a `theme_assignments` row.
#[tokio::test]
async fn the_homepage_background_comes_from_the_homepage_theme() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes); // cosmos, starfield by default
    let pool = sakka_db::test_support::pool().await;

    let map = resolve_scope_map(
        &pool,
        &themes,
        &site("vanilla-base", "cosmos"),
        BACKGROUND_KEY,
    )
    .await
    .unwrap();

    assert_eq!(map["homepage"]["effect"], "starfield");
    assert!(!map.contains_key("default"));
}

#[cfg(unix)]
#[tokio::test]
async fn scope_map_reads_manifest_defaults_off_the_runtime_thread() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes);
    let manifest = themes.join("cosmos/theme.toml");
    let contents = std::fs::read(&manifest).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let request = {
        let (pool, themes) = (pool.clone(), themes.clone());
        async move { resolve_scope_map(&pool, &themes, &site("cosmos", "cosmos"), BACKGROUND_KEY).await }
    };
    let map = crate::test_fifo::assert_reads_off_runtime(&manifest, &contents, request)
        .await
        .unwrap();
    assert_eq!(map["default"]["effect"], "starfield");
    assert_eq!(map["homepage"]["effect"], "starfield");
}

#[cfg(unix)]
#[tokio::test]
async fn appearance_reads_the_manifest_default_off_the_runtime_thread() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_theme(&themes);
    let manifest = themes.join("cosmos/theme.toml");
    let contents = std::fs::read(&manifest).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let request = {
        let (pool, themes) = (pool.clone(), themes.clone());
        async move { resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY).await }
    };
    let v = crate::test_fifo::assert_reads_off_runtime(&manifest, &contents, request)
        .await
        .unwrap();
    assert_eq!(v["effect"], "starfield");
    assert_eq!(v["stars"], 600);
}
