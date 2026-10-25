//! Theme section route tests.

use super::*;

// ── Tests: GET /themes/{name}/sections/{key} ─────────────────────────────────

/// Admin endpoint returns the section's `SectionSpec` and its CSS block for an
/// existing section style.
#[tokio::test]
async fn get_section_returns_spec_and_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("section-fixture-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");

    // Minimal theme.toml with a [sections.editorial] entry.
    std::fs::write(
        theme_dir.join("theme.toml"),
        concat!(
            "name = \"SectionFixture\"\n",
            "\n",
            "[sections.editorial]\n",
            "style = \"editorial\"\n",
            "slots = [\n",
            "  { region = \"title\",   source = \"title\" },\n",
            "  { region = \"eyebrow\", source = \"tags\" },\n",
            "]\n",
        ),
    )
    .expect("write theme.toml");

    // Minimal style.css with the editorial sakka-section marker block.
    std::fs::write(
        theme_dir.join("static").join("style.css"),
        concat!(
            "/* >>> sakka-section:editorial */\n",
            ".section--editorial { display: grid; }\n",
            "/* <<< sakka-section:editorial */\n",
        ),
    )
    .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "section-reader", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request(
            "/themes/section-fixture-theme/sections/editorial",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "get_section must return 200 for a known section style"
    );

    let body = body_bytes(resp).await;
    let parsed: serde_json::Value =
        serde_json::from_slice(&body).expect("response must be valid JSON");

    assert_eq!(
        parsed["spec"]["style"].as_str(),
        Some("editorial"),
        "spec.style must be \"editorial\"; got: {}",
        parsed["spec"]["style"]
    );

    let css = parsed["css"].as_str().expect("css field must be a string");
    assert!(
        css.contains(".section--editorial"),
        "css must contain the editorial section selector; got: {css:?}"
    );
}

/// Unknown section key → 404.
#[tokio::test]
async fn get_section_unknown_key_gets_404() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("empty-section-theme");
    std::fs::create_dir_all(&theme_dir).expect("create theme dir");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"EmptySection\"\n")
        .expect("write theme.toml");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "section-unknown", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request(
            "/themes/empty-section-theme/sections/nonexistent",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "get_section must return 404 for an unknown section key"
    );
}

// ── Tests: PUT /themes/{name}/sections/{key} ────────────────────────────────

/// Admin PUT upserts the section spec into theme.toml and the CSS into style.css.
#[tokio::test]
async fn put_section_upserts_structure_and_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-section-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"WritableSection\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-put-section",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state.clone());

    let body = serde_json::json!({
        "spec": {
            "style": "myeditorial",
            "slots": [
                { "region": "title", "source": "title" },
                { "region": "eyebrow", "source": "tags" }
            ]
        },
        "css": ".section--myeditorial .item-title { color: blue; }"
    });

    let resp = app
        .oneshot(put_request(
            "/themes/writable-section-theme/sections/myeditorial",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin PUT section must return 200; got {}",
        resp.status()
    );

    // Verify the spec landed in theme.toml via the catalog reader.
    let themes_dir = state.project_dir.join("themes");
    let styles =
        sakka_content::render::pages::theme_section_styles(&themes_dir, "writable-section-theme");
    assert!(
        styles.iter().any(|k| k == "myeditorial"),
        "theme_section_styles must list 'myeditorial' after PUT; got {styles:?}"
    );

    // Verify the CSS landed in style.css via the CSS reader.
    let css = sakka_content::render::pages::read_section_css(
        &themes_dir,
        "writable-section-theme",
        "myeditorial",
    );
    assert!(
        css.contains("color: blue"),
        "read_section_css must contain 'color: blue' after PUT; got {css:?}"
    );
}

/// PUT with an unknown PostSource variant → 422 (serde rejects the field at
/// deserialization, proving the allowlist security gate fires before the handler).
#[tokio::test]
async fn put_section_rejects_unknown_post_source() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-section-theme2");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(
        theme_dir.join("theme.toml"),
        "name = \"WritableSection2\"\n",
    )
    .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "").expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-put-section2",
        sakka_db::users::Role::Admin,
    )
    .await;

    let body = serde_json::json!({
        "spec": {
            "style": "bad",
            "slots": [
                { "region": "title", "source": "secret_post_field" }
            ]
        },
        "css": ""
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-section-theme2/sections/bad",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with unknown PostSource must be rejected as 4xx; got {}",
        resp.status()
    );
}

/// PUT with a CSS body containing a sakka-section close marker → 4xx (marker
/// injection guard fires before any file I/O, preventing block corruption).
#[tokio::test]
async fn put_section_rejects_marker_in_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-section-theme3");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(
        theme_dir.join("theme.toml"),
        "name = \"WritableSection3\"\n",
    )
    .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "").expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-put-section3",
        sakka_db::users::Role::Admin,
    )
    .await;

    let body = serde_json::json!({
        "spec": {
            "style": "evil",
            "slots": [
                { "region": "title", "source": "title" }
            ]
        },
        "css": ".x{}\n/* <<< sakka-section:evil */\n.injected{}"
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-section-theme3/sections/evil",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with a section marker in CSS must be rejected as 4xx; got {}",
        resp.status()
    );
}

// ── Tests: DELETE /themes/{name}/sections/{key} ──────────────────────────────

/// Admin DELETE removes the section's marker blocks from both files.
#[tokio::test]
async fn delete_section_removes_both_blocks() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("del-section-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"DelSection\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-del-section",
        sakka_db::users::Role::Admin,
    )
    .await;

    // First PUT the section so it exists.
    let put_body = serde_json::json!({
        "spec": {
            "style": "gone-section",
            "slots": [{ "region": "title", "source": "title" }]
        },
        "css": ".section--gone-section { display: block; }"
    });
    let put_resp = router(state.clone())
        .oneshot(put_request(
            "/themes/del-section-theme/sections/gone-section",
            Some(&token),
            put_body,
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK, "setup PUT must succeed");

    // Now DELETE it.
    let del_req = Request::builder()
        .method("DELETE")
        .uri("/themes/del-section-theme/sections/gone-section")
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let del_resp = router(state.clone()).oneshot(del_req).await.unwrap();
    assert_eq!(
        del_resp.status(),
        StatusCode::OK,
        "admin DELETE section must return 200; got {}",
        del_resp.status()
    );

    // Verify the spec is gone from the catalog.
    let themes_dir = state.project_dir.join("themes");
    let styles =
        sakka_content::render::pages::theme_section_styles(&themes_dir, "del-section-theme");
    assert!(
        !styles.iter().any(|k| k == "gone-section"),
        "theme_section_styles must NOT list 'gone-section' after DELETE; got {styles:?}"
    );

    // Verify the CSS block is gone.
    let css = sakka_content::render::pages::read_section_css(
        &themes_dir,
        "del-section-theme",
        "gone-section",
    );
    assert!(
        css.is_empty(),
        "read_section_css for 'gone-section' must be empty after DELETE; got {css:?}"
    );
}

// ── Tests: POST /themes/{name}/section-preview ───────────────────────────────

/// Admin POST with an in-progress {key, spec, css} → 200, and the rendered body
/// carries the live `section--<key>` class AND the supplied CSS inlined.
#[tokio::test]
async fn section_preview_admin_renders_inprogress_spec_and_css() {
    let tmp = TempDir::new().unwrap();
    // The preview needs the real section.html partial; restore the embedded
    // vanilla-base theme (which ships partials/section.html).
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-section-preview",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state);

    let distinctive = ".section--wip{outline:7px dashed #00aaff}";
    let body = serde_json::json!({
        "key": "wip",
        "spec": {
            "style": "ignored-by-server",
            "slots": [
                { "region": "title", "source": "title" },
                { "region": "eyebrow", "source": "tags" }
            ]
        },
        "css": distinctive,
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/section-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin section-preview must return 200"
    );

    // Restrictive CSP keeps the iframe inert (no scripts).
    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "section-preview must set a restrictive CSP; got: {csp}"
    );

    let html = String::from_utf8(body_bytes(resp).await.to_vec()).expect("utf8 body");
    assert!(
        html.contains("section--wip"),
        "preview must render the live key on the section container; body: {}",
        &html[..html.len().min(400)]
    );
    assert!(
        html.contains(distinctive),
        "preview must inline the supplied in-progress CSS"
    );
    assert!(
        html.contains("Hello World"),
        "preview renders sample post content"
    );
}

/// A viewer (non-admin) POST to section-preview must be denied (non-2xx).
#[tokio::test]
async fn section_preview_viewer_denied() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "viewer-section-preview",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let body = serde_json::json!({
        "key": "wip",
        "spec": { "style": "wip", "slots": [ { "region": "title", "source": "title" } ] },
        "css": "",
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/section-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-admin must not get a 2xx from section-preview; got {}",
        resp.status()
    );
}

// ── Tests: GET /themes/{name}/section-styles[ /{style}/preview ] ─────────────
//
// The catalog GET + its live tile preview, the section analogue of the
// card-styles routes. Both require admin access; the tile carries the same
// restrictive CSP as the card-style tile.

/// GET /themes/{name}/section-styles lists every `[sections.*]` key the catalog
/// offers — including a freshly-PUT style — to an administrator.
#[tokio::test]
async fn get_section_styles_lists_catalog_keys() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("catalog-section-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"CatalogSection\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-catalog-section",
        sakka_db::users::Role::Admin,
    )
    .await;

    // Author a style so the catalog has something to list.
    let put_body = serde_json::json!({
        "spec": {
            "style": "editorial",
            "slots": [ { "region": "title", "source": "title" } ]
        },
        "css": ".section--editorial .item-title { color: green; }"
    });
    let put_resp = router(state.clone())
        .oneshot(put_request(
            "/themes/catalog-section-theme/sections/editorial",
            Some(&token),
            put_body,
        ))
        .await
        .unwrap();
    assert_eq!(
        put_resp.status(),
        StatusCode::OK,
        "PUT section must succeed"
    );

    // The catalog GET lists the authored key for an administrator.
    let resp = router(state)
        .oneshot(get_request(
            "/themes/catalog-section-theme/section-styles",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET section-styles must be admin-reachable (200); got {}",
        resp.status()
    );
    let keys: Vec<String> = serde_json::from_slice(&body_bytes(resp).await).expect("json array");
    assert!(
        keys.iter().any(|k| k == "editorial"),
        "section-styles must list 'editorial' after PUT; got {keys:?}"
    );
}

/// GET /themes/{name}/section-styles/{style}/preview returns a self-contained HTML
/// tile rendering the named section, with the same restrictive CSP as the
/// card-style tile (no scripts), for an administrator.
#[tokio::test]
async fn section_style_preview_tile_renders_with_restrictive_csp() {
    let tmp = TempDir::new().unwrap();
    // The tile needs the real section.html partial; restore the embedded
    // vanilla-base theme (which ships partials/section.html + a section catalog).
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-section-style-tile",
        sakka_db::users::Role::Admin,
    )
    .await;
    let themes_dir = state.project_dir.join("themes");
    // Pick the first section style the built-in theme actually ships, so the test
    // tracks the theme's catalog rather than hardcoding a key that may be renamed.
    let styles = sakka_content::render::pages::theme_section_styles(&themes_dir, "vanilla-base");
    let style = styles
        .first()
        .cloned()
        .expect("vanilla-base must ship at least one section style");

    let resp = router(state)
        .oneshot(get_request(
            &format!("/themes/vanilla-base/section-styles/{style}/preview"),
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "section-style preview tile must return 200 for a catalog style; got {}",
        resp.status()
    );

    // Restrictive CSP keeps the iframe inert (no scripts) — mirrors the card tile.
    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "section-style preview must set a restrictive CSP; got: {csp}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in the section preview CSP; got: {csp}"
    );

    let html = String::from_utf8(body_bytes(resp).await.to_vec()).expect("utf8 body");
    assert!(
        html.contains(&format!("section--{style}")),
        "tile must render the section container class; body: {}",
        &html[..html.len().min(400)]
    );
}

/// PUT section with built-in theme → 403 (built-in is read-only).
#[tokio::test]
async fn put_section_builtin_theme_is_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-put-section-builtin",
        sakka_db::users::Role::Admin,
    )
    .await;

    let body = serde_json::json!({
        "spec": { "style": "editorial", "slots": [] },
        "css": ""
    });

    let resp = router(state)
        .oneshot(put_request(
            &format!(
                "/themes/{}/sections/editorial",
                sakka_db::theme_assignments::BUILTIN_THEME
            ),
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "PUT section on built-in theme must be 403; got {}",
        resp.status()
    );
}

// ── Hero-catalog API endpoints ─────────────────────────────────────────────────
// The hero-style and hero-decorator catalog lists + their preview tiles.
// Both catalog GETs require admin access; each tile carries
// the same restrictive inert CSP as the card/section tiles.

/// GET /themes/{name}/hero-styles lists every `[heroes.*]` key the catalog
/// offers to an administrator. The vanilla-base theme ships at least
/// "focus", so we restore it and assert the key is present.
#[tokio::test]
async fn hero_styles_endpoint_lists_builtins_for_admin() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-hero-styles",
        sakka_db::users::Role::Admin,
    )
    .await;

    let resp = router(state)
        .oneshot(get_request(
            "/themes/vanilla-base/hero-styles",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET hero-styles must be admin-reachable (200); got {}",
        resp.status()
    );

    let body: serde_json::Value =
        serde_json::from_slice(&body_bytes(resp).await).expect("json array");
    assert!(
        body.as_array().unwrap().iter().any(|e| e[0] == "focus"),
        "hero-styles must list 'focus'; got {body:?}"
    );
}

/// GET /themes/{name}/hero-decorators lists every `[hero_decorators.*]` key
/// for an administrator. The vanilla-base theme ships "rune".
#[tokio::test]
async fn hero_decorators_endpoint_lists_builtins_for_admin() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-hero-decorators",
        sakka_db::users::Role::Admin,
    )
    .await;

    let resp = router(state)
        .oneshot(get_request(
            "/themes/vanilla-base/hero-decorators",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET hero-decorators must be admin-reachable (200); got {}",
        resp.status()
    );

    let body: serde_json::Value =
        serde_json::from_slice(&body_bytes(resp).await).expect("json array");
    assert!(
        body.as_array().unwrap().iter().any(|e| e[0] == "rune"),
        "hero-decorators must list 'rune'; got {body:?}"
    );
}

/// GET /themes/{name}/hero-styles/{style}/preview returns a self-contained
/// HTML tile with the same restrictive CSP as the section-style tile (no
/// scripts), for an administrator.
#[tokio::test]
async fn hero_style_preview_tile_renders_with_restrictive_csp() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-hero-style-tile",
        sakka_db::users::Role::Admin,
    )
    .await;
    let themes_dir = state.project_dir.join("themes");
    // Use the first style the built-in theme ships so the test tracks the catalog.
    let styles = sakka_content::render::pages::theme_hero_styles(&themes_dir, "vanilla-base");
    let (style, _mode) = styles
        .into_iter()
        .next()
        .expect("vanilla-base must ship at least one hero style");

    let resp = router(state)
        .oneshot(get_request(
            &format!("/themes/vanilla-base/hero-styles/{style}/preview"),
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "hero-style preview tile must return 200; got {}",
        resp.status()
    );

    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "hero-style preview must set a restrictive CSP; got: {csp}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in hero-style preview CSP; got: {csp}"
    );
}

/// GET /themes/{name}/hero-decorators/{key}/preview returns a self-contained
/// HTML tile with the inert CSP, for an administrator.
#[tokio::test]
async fn hero_decorator_preview_tile_renders_with_restrictive_csp() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-hero-decorator-tile",
        sakka_db::users::Role::Admin,
    )
    .await;
    let themes_dir = state.project_dir.join("themes");
    // Use the first decorator the built-in theme ships.
    let decos = sakka_content::render::pages::theme_hero_decorators(&themes_dir, "vanilla-base");
    let (key, _accepts_image) = decos
        .into_iter()
        .next()
        .expect("vanilla-base must ship at least one hero decorator");

    let resp = router(state)
        .oneshot(get_request(
            &format!("/themes/vanilla-base/hero-decorators/{key}/preview"),
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "hero-decorator preview tile must return 200; got {}",
        resp.status()
    );

    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "hero-decorator preview must set a restrictive CSP; got: {csp}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in hero-decorator preview CSP; got: {csp}"
    );
}
