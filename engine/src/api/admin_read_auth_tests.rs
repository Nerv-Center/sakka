//! Real-router regressions for administrative reads exposed to anonymous callers.
//! Synthetic markers stand for unpublished configuration and private metadata.

use std::io::Write;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use crate::serve::AppState;

fn config(tmp: &std::path::Path) {
    std::fs::write(
        tmp.join("sakka.toml"),
        "title = 'CTF'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
}

async fn app(tmp: &std::path::Path, pool: sakka_db::Pool) -> Router {
    let state = std::sync::Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        dev_mode: false,
        ..crate::serve::test_app_state(tmp, pool).await
    });
    crate::api::router(state)
}

async fn anonymous_get(app: &Router, uri: &str) -> (StatusCode, String) {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn public_settings_omit_unpublished_admin_runtime_values() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let pool = sakka_db::test_support::pool().await;
    sakka_db::settings::set(&pool, "security.abuseipdb_daily_quota", "12345")
        .await
        .unwrap();
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::SITE_CUSTOM_SNIPPETS,
        r#"[{"id":"ctf","type":"css","enabled":false,"code":"CTF{unpublished_snippet}"}]"#,
    )
    .await
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/ctf-unpublished-theme")).unwrap();
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/settings").await;
    assert_eq!(status, StatusCode::OK); // public branding still loads
    let response: serde_json::Value = serde_json::from_str(&body).unwrap();
    let runtime = response["runtime_settings"].as_object().unwrap();
    assert!(!runtime.contains_key("security.abuseipdb_daily_quota"));
    assert!(!runtime.contains_key("site.custom_snippets"));
    assert!(!body.contains("CTF{unpublished_snippet}"));
    assert!(!body.contains("ctf-unpublished-theme"));
}

#[tokio::test]
async fn viewer_settings_omit_editor_project_path_and_theme_catalog() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    std::fs::create_dir_all(tmp.path().join("themes/ctf-unpublished-theme")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let viewer_id = sakka_db::users::create(
        &pool,
        "viewer",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, viewer_id, 3600)
        .await
        .unwrap();
    let app = app(tmp.path(), pool).await;
    let request = Request::builder()
        .uri("/settings")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let response: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(response["themes"], serde_json::json!([]));
    assert!(response.get("project_root_uri").is_none());
}

#[tokio::test]
async fn space_admin_theme_catalog_follows_customization_policy() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    std::fs::create_dir_all(tmp.path().join("themes/ctf-unpublished-theme")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "space-admin",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&pool, user_id, "proof", "space-admin")
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, user_id, 3600)
        .await
        .unwrap();
    let app = app(tmp.path(), pool.clone()).await;
    let request = || {
        Request::builder()
            .uri("/settings")
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(request()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["themes"], serde_json::json!(["ctf-unpublished-theme"]));
    assert!(json.get("project_root_uri").is_some());

    sakka_db::settings::set(
        &pool,
        &sakka_db::settings::space_customization_key("proof"),
        "false",
    )
    .await
    .unwrap();
    let response = app.oneshot(request()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["themes"], serde_json::json!([]));
    assert!(json.get("project_root_uri").is_some());
}

#[tokio::test]
async fn media_backend_catalog_is_admin_only() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    std::fs::OpenOptions::new()
        .append(true)
        .open(tmp.path().join("sakka.toml"))
        .unwrap()
        .write_all(b"\n[media.backends.ctf-private-cdn]\ntype = 'local'\n")
        .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let viewer_id = sakka_db::users::create(
        &pool,
        "backend-viewer",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let viewer_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &viewer_token, viewer_id, 3600)
        .await
        .unwrap();
    let admin_id = sakka_db::users::create(
        &pool,
        "backend-admin",
        "fake-password-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let admin_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &admin_token, admin_id, 3600)
        .await
        .unwrap();
    let app = app(tmp.path(), pool).await;

    let (status, body) = anonymous_get(&app, "/media/backends").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("ctf-private-cdn"));
    for (token, expected) in [
        (&viewer_token, StatusCode::FORBIDDEN),
        (&admin_token, StatusCode::OK),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/media/backends")
                    .header("cookie", format!("sakka_session={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(
            body.windows(b"ctf-private-cdn".len())
                .any(|bytes| bytes == b"ctf-private-cdn"),
            expected == StatusCode::OK
        );
    }
}

#[tokio::test]
async fn media_backend_catalog_names_the_default_backend() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    std::fs::OpenOptions::new()
        .append(true)
        .open(tmp.path().join("sakka.toml"))
        .unwrap()
        .write_all(
            b"\n[media.backends.local]\ntype = 'local'\n[media.backends.ctf-private-cdn]\ntype = 'local'\n",
        )
        .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let admin_id = sakka_db::users::create(
        &pool,
        "backend-default-admin",
        "fake-password-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let admin_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &admin_token, admin_id, 3600)
        .await
        .unwrap();
    let app = app(tmp.path(), pool).await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/media/backends")
                .header("cookie", format!("sakka_session={admin_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "default_backend": "local",
            "backends": ["ctf-private-cdn", "local"],
            "s3_backends": [],
            "upload_backend": "local",
            "private_upload_backend": "local"
        })
    );
}

#[tokio::test]
async fn anonymous_cannot_enumerate_private_space_theme_assignments() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_assignments::set(&pool, "space.ctf-private-space", "vanilla-base")
        .await
        .unwrap();
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/theme-assignments").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("ctf-private-space"));
}

#[tokio::test]
async fn anonymous_cannot_read_the_home_portal_draft() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let pool = sakka_db::test_support::pool().await;
    let draft: sakka_content::home_portal::HomePortalDraft =
        serde_json::from_value(serde_json::json!({"document": {"version": 3, "sections": [
            {"id": "copy", "name": "Copy", "type": "text", "body": "CTF{portal_draft}"}
        ]}}))
        .unwrap();
    let mut writer = sakka_db::test_support::rule_writer(&pool).await;
    writer.save_home_portal(&draft, 0).await.unwrap().unwrap();
    writer.commit().await.unwrap();
    let app = app(tmp.path(), pool).await;
    for uri in ["/admin/home/portal/editor", "/admin/home/portal/catalog"] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains("CTF{portal_draft}"), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_read_unpublished_theme_manifest() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let theme = tmp.path().join("themes/ctf-unpublished");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "name = 'CTF{manifest_source}'\n").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/themes/ctf-unpublished/manifest").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("CTF{manifest_source}"));
}

#[tokio::test]
async fn anonymous_cannot_read_unpublished_theme_style_source() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let theme = tmp.path().join("themes/ctf-unpublished");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::write(
        theme.join("theme.toml"),
        concat!(
            "name = 'Unpublished'\n",
            "[cards.chapter]\n",
            "style = 'chapter'\n",
            "slots = [{ region = 'title', source = 'name' }]\n",
            "[sections.editorial]\n",
            "style = 'editorial'\n",
            "slots = [{ region = 'title', source = 'title' }]\n",
        ),
    )
    .unwrap();
    std::fs::write(
        theme.join("static/style.css"),
        concat!(
            "/* >>> sakka-card:chapter */\n",
            ".space-card--chapter { --private-note: 'CTF{card_draft}'; }\n",
            "/* <<< sakka-card:chapter */\n",
            "/* >>> sakka-section:editorial */\n",
            ".section--editorial { --private-note: 'CTF{section_draft}'; }\n",
            "/* <<< sakka-section:editorial */\n",
        ),
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    for (uri, marker) in [
        ("/themes/ctf-unpublished/cards/chapter", "CTF{card_draft}"),
        (
            "/themes/ctf-unpublished/sections/editorial",
            "CTF{section_draft}",
        ),
    ] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains(marker), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_enumerate_installed_bundles() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let lib = tmp.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("note-me.typ"), "// @frozen\n").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/bundles").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("\"installed\":true"));
}

#[tokio::test]
async fn anonymous_cannot_enumerate_installed_packages() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let lib = tmp.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("note-me.typ"), "// @frozen\n").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/packages?q=note-me&per_page=100").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("\"installed\":true"));
}

#[tokio::test]
async fn anonymous_cannot_read_unpublished_component_settings_or_fixture() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "component",
        "spoiler",
        &serde_json::json!({ "reveal_label": "CTF{component_editor_draft}" }),
    )
    .await
    .unwrap();
    let app = app(tmp.path(), pool).await;
    for uri in ["/components/spoiler/config", "/components/spoiler/fixture"] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains("CTF{component_editor_draft}"), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_read_layout_editor_state() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let pool = sakka_db::test_support::pool().await;
    sakka_db::settings::set(&pool, sakka_db::settings::LAYOUT_MAX_WIDTH, "73")
        .await
        .unwrap();
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/layout").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("\"max_width\":73"));
}

#[tokio::test]
async fn anonymous_cannot_read_theme_editor_overrides() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let theme = tmp.path().join("themes/ctf-private");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(
        theme.join("theme.toml"),
        "name = 'CTF Private'\n[structure]\nchrome = { control = 'toggle', label = 'Chrome', default = 'on' }\n",
    )
    .unwrap();
    std::fs::write(
        theme.join("tokens.json"),
        r##"{"color":{"accent":{"$type":"color","$value":"#2563eb","$extensions":{"sakka":{"cssVar":"--accent"}}}}}"##,
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    for (key, value) in [
        ("tokens", serde_json::json!({"color.accent": "#123abc"})),
        ("structure", serde_json::json!({"chrome": "off"})),
        (
            "background",
            serde_json::json!({"effect": "none", "private_note": "ctf-background-private"}),
        ),
        (
            "decoration",
            serde_json::json!([{"filename": "ctf-decoration-private", "url": "https://example.invalid/image.png"}]),
        ),
    ] {
        sakka_db::theme_configs::set(&pool, "ctf-private", "default", key, &value)
            .await
            .unwrap();
    }
    let app = app(tmp.path(), pool).await;
    for (uri, marker) in [
        ("/themes/ctf-private/tokens?scope=default", "#123abc"),
        (
            "/themes/ctf-private/structure?scope=default",
            "\"chrome\":\"off\"",
        ),
        (
            "/themes/ctf-private/background?scope=default",
            "ctf-background-private",
        ),
        (
            "/themes/ctf-private/decoration?scope=default",
            "ctf-decoration-private",
        ),
    ] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains(marker), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_enumerate_unpublished_themes() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    std::fs::create_dir_all(tmp.path().join("themes/ctf-unpublished-inventory")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/themes").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("ctf-unpublished-inventory"));
}

#[tokio::test]
async fn anonymous_cannot_list_unpublished_theme_fonts() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let fonts = tmp.path().join("themes/ctf-private/static/fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scaffold/themes/vanilla-base/static/fonts/PlayfairDisplay-Regular.woff2"
        ),
        fonts.join("CTFPrivate-Regular.woff2"),
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/themes/ctf-private/fonts").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("CTFPrivate-Regular.woff2"));
}

#[tokio::test]
async fn anonymous_cannot_read_unpublished_card_style_catalog_or_preview() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    let theme = tmp.path().join("themes/ctf-private");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::write(
        theme.join("theme.toml"),
        concat!(
            "name = 'Private'\n",
            "[cards.ctfprivate]\n",
            "style = 'ctfprivate'\n",
            "slots = [{ region = 'title', source = 'name' }]\n",
        ),
    )
    .unwrap();
    std::fs::write(
        theme.join("static/style.css"),
        ".space-card--ctfprivate { color: #123abc; }\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    for uri in [
        "/themes/ctf-private/card-styles",
        "/themes/ctf-private/card-styles/ctfprivate/preview",
    ] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains("ctfprivate"), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_read_theme_section_style_catalog_or_preview() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let theme = tmp.path().join("themes/ctf-private");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(
        theme.join("theme.toml"),
        concat!(
            "name = 'Private'\n",
            "inherits = 'vanilla-base'\n",
            "[sections.ctfsection]\n",
            "style = 'ctfsection'\n",
            "slots = [{ region = 'title', source = 'title' }]\n",
        ),
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    for uri in [
        "/themes/ctf-private/section-styles",
        "/themes/ctf-private/section-styles/ctfsection/preview",
    ] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains("ctfsection"), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_read_theme_hero_catalogs_or_previews() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let theme = tmp.path().join("themes/ctf-private");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(
        theme.join("theme.toml"),
        concat!(
            "name = 'Private'\n",
            "inherits = 'vanilla-base'\n",
            "[heroes.ctfhero]\n",
            "style = 'ctfhero'\n",
            "mode = 'focus'\n",
            "slots = [{ region = 'title', source = 'title' }]\n",
            "[hero_decorators.ctfdeco]\n",
            "style = 'ctfdeco'\n",
            "accepts_image = false\n",
        ),
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    for (uri, marker) in [
        ("/themes/ctf-private/hero-styles", "ctfhero"),
        ("/themes/ctf-private/hero-decorators", "ctfdeco"),
        ("/themes/ctf-private/hero-styles/ctfhero/preview", "ctfhero"),
        (
            "/themes/ctf-private/hero-decorators/ctfdeco/preview",
            "ctfdeco",
        ),
    ] {
        let (status, body) = anonymous_get(&app, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(!body.contains(marker), "{uri}");
    }
}

#[tokio::test]
async fn anonymous_cannot_render_unassigned_theme_partial() {
    let tmp = tempfile::TempDir::new().unwrap();
    config(tmp.path());
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let source = tmp.path().join("themes/vanilla-base");
    let theme = tmp.path().join("themes/ctf-unassigned");
    crate::commands::copy_dir_recursive(&source, &theme).unwrap();
    let partial = theme.join("partials/home_spaces.html");
    let mut html = std::fs::read_to_string(&partial).unwrap();
    html.push_str("\n<span hidden>CTF{unassigned_partial}</span>\n");
    std::fs::write(partial, html).unwrap();

    let pool = sakka_db::test_support::pool().await;
    let app = app(tmp.path(), pool).await;
    let (status, body) = anonymous_get(&app, "/themes/ctf-unassigned/home-spaces-preview").await;
    assert!(!body.contains("CTF{unassigned_partial}"));
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
