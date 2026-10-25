//! Theme card route tests.

use super::*;

// ── Tests: GET /themes/{name}/cards/{key} ─────────────────────────────────────

/// Public endpoint returns the card's `CardSpec` and its CSS block for an
/// existing card style. No authentication required.
#[tokio::test]
async fn get_card_returns_spec_and_css() {
    let tmp = TempDir::new().unwrap();

    // Seed a minimal theme with a `chapter` card entry and its CSS marker block.
    let theme_dir = tmp.path().join("themes").join("fixture-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");

    // Minimal theme.toml with a [cards.chapter] entry (style field is required).
    std::fs::write(
        theme_dir.join("theme.toml"),
        concat!(
            "name = \"Fixture\"\n",
            "\n",
            "[cards.chapter]\n",
            "style = \"chapter\"\n",
            "slots = [\n",
            "  { region = \"eyebrow\", source = \"card_label\" },\n",
            "  { region = \"body\",    source = \"visual\" },\n",
            "  { region = \"title\",   source = \"name\" },\n",
            "]\n",
        ),
    )
    .expect("write theme.toml");

    // Minimal style.css with the chapter sakka-card marker block.
    std::fs::write(
        theme_dir.join("static").join("style.css"),
        concat!(
            "/* >>> sakka-card:chapter */\n",
            ".space-card--chapter { display: block; }\n",
            "/* <<< sakka-card:chapter */\n",
        ),
    )
    .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request(
            "/themes/fixture-theme/cards/chapter",
            None, // Public endpoint — no auth required
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "get_card must return 200 for a known card style"
    );

    let body = body_bytes(resp).await;
    let parsed: serde_json::Value =
        serde_json::from_slice(&body).expect("response must be valid JSON");

    assert_eq!(
        parsed["spec"]["style"].as_str(),
        Some("chapter"),
        "spec.style must be \"chapter\"; got: {}",
        parsed["spec"]["style"]
    );

    let css = parsed["css"].as_str().expect("css field must be a string");
    assert!(
        css.contains(".space-card--chapter"),
        "css must contain the chapter card selector; got: {css:?}"
    );
}

/// Unknown card key → 404.
#[tokio::test]
async fn get_card_unknown_key_gets_404() {
    let tmp = TempDir::new().unwrap();

    // Theme dir with no cards in its manifest.
    let theme_dir = tmp.path().join("themes").join("empty-theme");
    std::fs::create_dir_all(&theme_dir).expect("create theme dir");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Empty\"\n").expect("write theme.toml");

    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/themes/empty-theme/cards/nonexistent", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "get_card must return 404 for an unknown card key"
    );
}

// ── Tests: PUT /themes/{name}/cards/{key} ────────────────────────────────────

/// Admin PUT upserts the card spec into theme.toml and the CSS into style.css.
#[tokio::test]
async fn put_card_upserts_structure_and_css() {
    let tmp = TempDir::new().unwrap();

    // Build a writable non-builtin theme with theme.toml and static/style.css.
    let theme_dir = tmp.path().join("themes").join("writable-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Writable\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-card", sakka_db::users::Role::Admin).await;
    let app = router(state.clone());

    let body = serde_json::json!({
        "spec": {
            "style": "mychapter",
            "slots": [
                { "region": "title", "source": "name" }
            ]
        },
        "css": ".space-card--mychapter .card-title { color: red; }"
    });

    let resp = app
        .oneshot(put_request(
            "/themes/writable-theme/cards/mychapter",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin PUT card must return 200; got {}",
        resp.status()
    );

    // Verify the spec landed in theme.toml via the catalog reader.
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_card_styles(&themes_dir, "writable-theme");
    assert!(
        styles.iter().any(|(k, _)| k == "mychapter"),
        "theme_card_styles must list 'mychapter' after PUT; got {styles:?}"
    );

    // Verify the CSS landed in style.css via the CSS reader.
    let css =
        sakka_content::render::pages::read_card_css(&themes_dir, "writable-theme", "mychapter");
    assert!(
        css.contains("color: red"),
        "read_card_css must contain 'color: red' after PUT; got {css:?}"
    );
}

/// PUT with an unknown CardSource variant → 422 (serde rejects the field at
/// deserialization, proving the allowlist security gate fires before the handler).
#[tokio::test]
async fn put_card_rejects_unknown_source() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-theme2");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Writable2\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "").expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-card2", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": {
            "style": "bad",
            "slots": [
                { "region": "title", "source": "secret_field" }
            ]
        },
        "css": ""
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-theme2/cards/bad",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with unknown CardSource must be rejected as 4xx; got {}",
        resp.status()
    );
}

/// PUT with a CSS body containing a sakka-card close marker → 4xx (marker
/// injection guard fires before any file I/O, preventing block corruption).
#[tokio::test]
async fn put_card_rejects_marker_in_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-theme3");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Writable3\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "").expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-card3", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": {
            "style": "evil",
            "slots": [
                { "region": "title", "source": "name" }
            ]
        },
        "css": ".x{}\n/* <<< sakka-card:evil */\n.injected{}"
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-theme3/cards/evil",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with a marker in CSS must be rejected as 4xx; got {}",
        resp.status()
    );
}

// ── Tests: DELETE /themes/{name}/cards/{key} ─────────────────────────────────

/// Admin DELETE removes the card's marker blocks from both files.
#[tokio::test]
async fn delete_card_removes_both_blocks() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("del-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Del\"\n").expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-del-card", sakka_db::users::Role::Admin).await;

    // First PUT the card so it exists.
    let put_body = serde_json::json!({
        "spec": {
            "style": "gone",
            "slots": [{ "region": "title", "source": "name" }]
        },
        "css": ".space-card--gone { display: block; }"
    });
    let put_resp = router(state.clone())
        .oneshot(put_request(
            "/themes/del-theme/cards/gone",
            Some(&token),
            put_body,
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK, "setup PUT must succeed");

    // Now DELETE it.
    let del_req = Request::builder()
        .method("DELETE")
        .uri("/themes/del-theme/cards/gone")
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let del_resp = router(state.clone()).oneshot(del_req).await.unwrap();
    assert_eq!(
        del_resp.status(),
        StatusCode::OK,
        "admin DELETE card must return 200; got {}",
        del_resp.status()
    );

    // Verify the spec is gone from the catalog.
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_card_styles(&themes_dir, "del-theme");
    assert!(
        !styles.iter().any(|(k, _)| k == "gone"),
        "theme_card_styles must NOT list 'gone' after DELETE; got {styles:?}"
    );

    // Verify the CSS block is gone.
    let css = sakka_content::render::pages::read_card_css(&themes_dir, "del-theme", "gone");
    assert!(
        css.is_empty(),
        "read_card_css for 'gone' must be empty after DELETE; got {css:?}"
    );
}

/// GET /spaces/{space}/invitations by a space-admin → 200 (handler runs).
#[tokio::test]
async fn space_invitations_list_space_admin_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let (uid, token) = create_test_user(&state.pool, "sa-list", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "listspace", "space-admin").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/listspace/invitations", Some(&token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin must get 200 on GET /spaces/{{space}}/invitations"
    );
}

// ── Tests: POST /themes/{name}/card-preview ──────────────────────────────────
//
// The editor's live preview: an admin POSTs the in-progress {key, spec, css} and
// gets back a self-contained HTML page rendering that card — reflecting unsaved
// edits, unlike the GET catalog tile. These verify the render carries the live
// key + the supplied css, that the restrictive CSP is set, and that a non-admin
// cannot reach it.

/// Admin POST with an in-progress {key, spec, css} → 200, and the rendered body
/// carries the live `space-card--<key>` class AND the supplied CSS inlined. The
/// preview is driven by the POSTed spec, not by any saved catalog entry — the key
/// "wip" is not in the theme catalog, so a styled render proves the ad-hoc path.
#[tokio::test]
async fn card_preview_admin_renders_inprogress_spec_and_css() {
    let tmp = TempDir::new().unwrap();
    // The preview needs the real card.html partial; restore the embedded
    // vanilla-base theme (which ships partials/cards/card.html).
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-card-preview",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state);

    let distinctive = ".space-card--wip{outline:7px dashed #ff00aa}";
    let body = serde_json::json!({
        "key": "wip",
        "spec": {
            "style": "ignored-by-server",
            "slots": [
                { "region": "title", "source": "name" },
                { "region": "body",  "source": "visual" }
            ]
        },
        "css": distinctive,
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/card-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin card-preview must return 200"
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
        "card-preview must set a restrictive CSP; got {csp:?}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in the preview CSP"
    );

    // The ad-hoc preview reflects UNSAVED editor state — it must never carry the
    // catalog tiles' Cache-Control, or a stale render could mask live edits.
    assert!(
        resp.headers()
            .get(axum::http::header::CACHE_CONTROL)
            .is_none(),
        "ad-hoc card-preview must not be cacheable"
    );

    let html = String::from_utf8(body_bytes(resp).await.to_vec()).expect("utf8 body");
    assert!(
        html.contains("space-card--wip"),
        "preview must render the live key on the card root; body: {}",
        &html[..html.len().min(400)]
    );
    assert!(
        html.contains(distinctive),
        "preview must inline the supplied in-progress CSS"
    );
    assert!(
        html.contains("Sample Space"),
        "preview renders the sample card content"
    );
}

/// A viewer (non-admin) POST to card-preview must be denied (non-2xx). The editor
/// is admin-only; the admin gate (enforce_policy middleware) must hold over the wire.
#[tokio::test]
async fn card_preview_viewer_denied() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "viewer-card-preview",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let body = serde_json::json!({
        "key": "wip",
        "spec": { "style": "wip", "slots": [ { "region": "title", "source": "name" } ] },
        "css": "",
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/card-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-admin must not get a 2xx from card-preview; got {}",
        resp.status()
    );
}

/// The saved-catalog preview tiles (GET card/section/hero/decorator previews)
/// must be browser-cacheable: the style pickers mount several iframes of the
/// same documents on every open (list minis + stage) and again on each reopen,
/// so without a Cache-Control every open refetches every render — a visible lag
/// on debug builds. A short private max-age lets all repeat mounts hit the
/// browser cache; theme edits go stale for at most that window (the editors'
/// live previews use the ad-hoc POST paths, which stay uncached — asserted in
/// `card_preview_admin_renders_inprogress_spec_and_css`).
#[tokio::test]
async fn catalog_preview_tiles_are_browser_cacheable() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(
        &state.pool,
        "admin-tile-cache",
        sakka_db::users::Role::Admin,
    )
    .await;

    let tiles = [
        "/themes/vanilla-base/card-styles/dominant/preview",
        "/themes/vanilla-base/section-styles/grid/preview",
        "/themes/vanilla-base/hero-styles/focus/preview",
        "/themes/vanilla-base/hero-decorators/rune/preview",
    ];
    for uri in tiles {
        let resp = router(state.clone())
            .oneshot(get_request(uri, Some(&token)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{uri} must render");

        let cache = resp
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        assert!(
            cache.contains("max-age=60") && cache.contains("private"),
            "{uri} must be briefly browser-cacheable (private, max-age=60); got {cache:?}"
        );
    }
}
