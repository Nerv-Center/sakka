//! Production-auth router regressions for reader-facing content discovery.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tempfile::TempDir;
use tower::ServiceExt;

use super::*;

async fn anonymous_get(app: &Router, path: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn authenticated_get(app: &Router, path: &str, token: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn anonymous_discovery_excludes_unpublished_posts_and_unlisted_tags() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let category_dir = tmp.path().join("content/proof/general");
    std::fs::create_dir_all(&category_dir).unwrap();
    for (slug, title, attributes, body) in [
        ("listed", "Listed", "visibility = 'public'\n", "Listed body"),
        (
            "future",
            "CTF{future_title}",
            "visibility = 'public'\npublish_at = '2099-01-01T00:00:00Z'\ntags = ['CTF{future_tag}']\n",
            "CTF{future_body}",
        ),
        (
            "draft",
            "CTF{draft_title}",
            "draft = true\nvisibility = 'private'\n",
            "CTF{draft_body}",
        ),
        (
            "unlisted",
            "Unlisted",
            "visibility = 'unlisted'\ntags = ['CTF{unlisted_tag}']\n",
            "Unlisted body",
        ),
    ] {
        std::fs::write(
            category_dir.join(format!("{slug}.typ")),
            format!("---\ntitle = '{title}'\ndate = '2026-01-01'\n{attributes}---\n= {body}\n"),
        )
        .unwrap();
    }

    let pool = sakka_db::test_support::pool().await;
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "proof".into(),
            name: "Proof".into(),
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
    sakka_db::categories::insert(
        &pool,
        &sakka_db::categories::CategoryRow {
            space: "proof".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    sakka_db::posts::sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();
    let outsider_id = sakka_db::users::create(
        &pool,
        "outsider",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let outsider_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &outsider_token, outsider_id, 3600)
        .await
        .unwrap();
    let token_hash = auth::hash_password("production-proof-token").unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(token_hash),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = router(state.clone());

    for path in ["/posts", "/spaces/proof/general/posts", "/tags"] {
        let (status, body) = anonymous_get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(!body.contains("CTF{"), "{path} leaked: {body}");
    }
    let (status, body) = anonymous_get(&app, "/spaces/proof/categories").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()[0]["post_count"],
        1
    );

    let (status, body) = anonymous_get(&app, "/spaces/proof/general/posts/future").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "future post leaked: {body}");
    let (status, body) = anonymous_get(&app, "/spaces/proof/general/posts/unlisted").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "unlisted URL should remain readable: {body}"
    );

    for path in [
        "/posts/readable",
        "/spaces/proof/posts",
        "/spaces/proof/posts/light",
    ] {
        let (status, body) = authenticated_get(&app, path, &outsider_token).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(!body.contains("CTF{"), "{path} leaked: {body}");
        assert!(
            !body.contains("Unlisted"),
            "{path} discovered unlisted post: {body}"
        );
    }
}

#[tokio::test]
async fn anonymous_css_only_exposes_rendered_public_scopes() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let addon_dir = tmp.path().join("addons/header-accent");
    std::fs::create_dir_all(&addon_dir).unwrap();
    let scaffold_addon =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scaffold/addons/header-accent");
    for file in ["addon.toml", "style.css"] {
        std::fs::copy(scaffold_addon.join(file), addon_dir.join(file)).unwrap();
    }

    let pool = sakka_db::test_support::pool().await;
    let base = sakka_db::spaces::SpaceRow {
        slug: "public-proof".into(),
        name: "Public Proof".into(),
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
    };
    sakka_db::spaces::insert(&pool, &base).await.unwrap();
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "private-proof".into(),
            name: "Private Proof".into(),
            visibility: "private".parse().unwrap(),
            ..base
        },
    )
    .await
    .unwrap();
    for (scope, color) in [
        ("space.public-proof", "#12ab34"),
        ("space.private-proof", "#123abc"),
    ] {
        sakka_db::theme_configs::set(
            &pool,
            "vanilla-base",
            scope,
            "tokens",
            &serde_json::json!({"color.accent": color}),
        )
        .await
        .unwrap();
        sakka_db::addon_placements::place(
            &pool,
            scope,
            "site-header",
            "header-accent",
            &serde_json::json!({"color": color}),
        )
        .await
        .unwrap();
    }
    sakka_db::theme_configs::set(
        &pool,
        "terminal",
        "default",
        "tokens",
        &serde_json::json!({"color.accent": "#abcdef"}),
    )
    .await
    .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("production-proof-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = router(state);
    for path in [
        "/theme-tokens.css?theme=vanilla-base&scope=space.private-proof",
        "/theme-tokens.css?theme=terminal&scope=default",
        "/addons.css?scope=space.private-proof",
    ] {
        let (status, body) = anonymous_get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(
            !body.contains("#123abc"),
            "{path} leaked private CSS: {body}"
        );
        assert!(
            !body.contains("#abcdef"),
            "{path} leaked unused theme CSS: {body}"
        );
    }
    for path in [
        "/theme-tokens.css?theme=vanilla-base&scope=space.public-proof",
        "/addons.css?scope=space.public-proof",
    ] {
        let (status, body) = anonymous_get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(
            body.contains("#12ab34"),
            "{path} omitted public CSS: {body}"
        );
    }
}

#[tokio::test]
async fn unpublished_theme_assets_require_a_scoped_preview_token() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let unpublished = tmp.path().join("themes/unpublished/static");
    std::fs::create_dir_all(unpublished.join("img")).unwrap();
    std::fs::write(
        unpublished.join("style.css"),
        ".proof { background: url(/static/themes/unpublished/img/proof.svg); }
         .external { background: url(https://attacker.invalid/static/themes/unpublished/img/proof.svg); }",
    )
    .unwrap();
    std::fs::write(
        unpublished.join("img/proof.svg"),
        "<svg>CTF{unpublished_theme_asset}</svg>",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let admin_id = sakka_db::users::create(
        &pool,
        "proof-admin",
        "fake-password-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let viewer_id = sakka_db::users::create(
        &pool,
        "proof-viewer",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let admin_token = sakka_auth::generate_token();
    let viewer_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &admin_token, admin_id, 3600)
        .await
        .unwrap();
    sakka_db::sessions::create(&pool, &viewer_token, viewer_id, 3600)
        .await
        .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("production-proof-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = router(state.clone());
    let payload = serde_json::json!({
        "theme": "unpublished",
        "html": "<html><head><link href='/static/themes/unpublished/style.css' rel='stylesheet'></head><body><img src='https://attacker.invalid/static/themes/unpublished/img/proof.svg'></body></html>"
    })
    .to_string();
    let submit = |token: &str| {
        Request::builder()
            .method("POST")
            .uri("/preview/html")
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::from(payload.clone()))
            .unwrap()
    };
    let viewer_response = app.clone().oneshot(submit(&viewer_token)).await.unwrap();
    assert_eq!(viewer_response.status(), StatusCode::FORBIDDEN);
    let admin_response = app.clone().oneshot(submit(&admin_token)).await.unwrap();
    assert_eq!(admin_response.status(), StatusCode::OK);
    let body = to_bytes(admin_response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let token = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, html) = anonymous_get(&app, &format!("/preview/html/{token}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains(&format!("/preview/assets/{token}/unpublished/style.css")),
        "{html}"
    );
    let html_keeps_external_url =
        html.contains("https://attacker.invalid/static/themes/unpublished/img/proof.svg");
    let (status, css) = anonymous_get(
        &app,
        &format!("/preview/assets/{token}/unpublished/style.css"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        css.contains(&format!(
            "/preview/assets/{token}/unpublished/img/proof.svg"
        )),
        "{css}"
    );
    let css_keeps_external_url =
        css.contains("https://attacker.invalid/static/themes/unpublished/img/proof.svg");
    assert!(
        html_keeps_external_url && css_keeps_external_url,
        "external URLs must not receive the preview token: html={html_keeps_external_url}, css={css_keeps_external_url}"
    );
    let (status, asset) = anonymous_get(
        &app,
        &format!("/preview/assets/{token}/unpublished/img/proof.svg"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(asset.contains("CTF{unpublished_theme_asset}"));
    let (status, _) = anonymous_get(
        &app,
        &format!("/preview/assets/{token}/vanilla-base/style.css"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let hash = auth::sha256_hex(&token);
    state
        .preview_store
        .lock()
        .await
        .get_mut(&hash)
        .unwrap()
        .created_at = std::time::Instant::now() - std::time::Duration::from_secs(61);
    let (status, _) = anonymous_get(
        &app,
        &format!("/preview/assets/{token}/unpublished/style.css"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn published_post_does_not_expose_its_private_git_history_to_viewer() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let post_path = tmp.path().join("content/proof/general/listed.typ");
    std::fs::create_dir_all(post_path.parent().unwrap()).unwrap();
    std::fs::write(
        &post_path,
        "---\ntitle = 'Private draft'\ndate = '2026-01-01'\n\
         draft = true\nvisibility = 'private'\n---\n= CTF{historic_draft_blob}\n",
    )
    .unwrap();
    let changed = ["content/proof/general/listed.typ"];
    let draft_commit =
        sakka_git::commit_to_codename(tmp.path(), "history-proof", &changed, "Draft revision")
            .unwrap()
            .unwrap();
    std::fs::write(
        &post_path,
        "---\ntitle = 'Published'\ndate = '2026-01-01'\n\
         visibility = 'public'\n---\n= Public body\n",
    )
    .unwrap();
    sakka_git::commit_to_codename(tmp.path(), "history-proof", &changed, "Publish revision")
        .unwrap()
        .unwrap();

    let pool = sakka_db::test_support::pool().await;
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "proof".into(),
            name: "Proof".into(),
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
            git_remote: Some("history-proof".into()),
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();
    sakka_db::categories::insert(
        &pool,
        &sakka_db::categories::CategoryRow {
            space: "proof".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let viewer_id = sakka_db::users::create(
        &pool,
        "history-viewer",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let author_id = sakka_db::users::create(
        &pool,
        "history-author",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let current_source = std::fs::read_to_string(&post_path).unwrap();
    let (frontmatter, _) =
        sakka_content::content::frontmatter::parse_frontmatter(&current_source).unwrap();
    let post = sakka_db::posts::row_from_fm(
        "proof",
        "general",
        "listed",
        &frontmatter,
        &post_path,
        Some(author_id),
    );
    sakka_db::posts::upsert(&pool, &post).await.unwrap();
    sakka_db::posts::record_history_start(
        &pool,
        "proof",
        "general",
        "listed",
        &draft_commit.to_string(),
        author_id,
    )
    .await
    .unwrap();
    sakka_db::posts::sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();
    let admin_id = sakka_db::users::create(
        &pool,
        "history-admin",
        "fake-password-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let viewer_token = sakka_auth::generate_token();
    let author_token = sakka_auth::generate_token();
    let admin_token = sakka_auth::generate_token();
    for (token, id) in [
        (&viewer_token, viewer_id),
        (&author_token, author_id),
        (&admin_token, admin_id),
    ] {
        sakka_db::sessions::create(&pool, token, id, 3600)
            .await
            .unwrap();
    }
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("production-proof-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = router(state);
    let (status, current) =
        authenticated_get(&app, "/spaces/proof/general/posts/listed", &viewer_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!current.contains("CTF{historic_draft_blob}"));

    for path in [
        "/git/history/proof/general/listed".to_string(),
        format!("/git/version/{draft_commit}/proof/general/listed"),
        format!("/git/diff/{draft_commit}/proof/general/listed"),
    ] {
        let (status, body) = authenticated_get(&app, &path, &viewer_token).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
        assert!(!body.contains("CTF{historic_draft_blob}"), "{path}: {body}");
        let (status, author_body) = authenticated_get(&app, &path, &author_token).await;
        assert_eq!(status, StatusCode::OK, "{path}: {author_body}");
        let (status, admin_body) = authenticated_get(&app, &path, &admin_token).await;
        assert_eq!(status, StatusCode::OK, "{path}: {admin_body}");
        if path.contains("/version/") || path.contains("/diff/") {
            assert!(author_body.contains("CTF{historic_draft_blob}"));
            assert!(admin_body.contains("CTF{historic_draft_blob}"));
        }
    }
}

#[tokio::test]
async fn new_post_owner_cannot_read_prior_owners_reused_path_history() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let post_path = tmp.path().join("content/proof/general/listed.typ");
    std::fs::create_dir_all(post_path.parent().unwrap()).unwrap();
    std::fs::write(
        &post_path,
        "---\ntitle = 'Prior draft'\ndate = '2026-01-01'\n\
         draft = true\nvisibility = 'private'\n---\n= CTF{prior_owners_private_draft}\n",
    )
    .unwrap();
    let changed = ["content/proof/general/listed.typ"];
    let old_commit =
        sakka_git::commit_to_codename(tmp.path(), "history-proof", &changed, "Prior draft")
            .unwrap()
            .unwrap();

    let pool = sakka_db::test_support::pool().await;
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "proof".into(),
            name: "Proof".into(),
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
            git_remote: Some("history-proof".into()),
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();
    sakka_db::categories::insert(
        &pool,
        &sakka_db::categories::CategoryRow {
            space: "proof".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let old_owner = sakka_db::users::create(
        &pool,
        "prior-owner",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let new_owner = sakka_db::users::create(
        &pool,
        "new-owner",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let source = std::fs::read_to_string(&post_path).unwrap();
    let (frontmatter, _) = sakka_content::content::frontmatter::parse_frontmatter(&source).unwrap();
    let old_post = sakka_db::posts::row_from_fm(
        "proof",
        "general",
        "listed",
        &frontmatter,
        &post_path,
        Some(old_owner),
    );
    sakka_db::posts::upsert(&pool, &old_post).await.unwrap();
    std::fs::remove_file(&post_path).unwrap();
    sakka_git::commit_to_codename(tmp.path(), "history-proof", &changed, "Delete prior post")
        .unwrap()
        .unwrap();
    sakka_db::posts::delete(&pool, "proof", "general", "listed")
        .await
        .unwrap();

    std::fs::write(
        &post_path,
        "---\ntitle = 'New public post'\ndate = '2026-01-01'\n\
         visibility = 'public'\n---\n= New owner's public body\n",
    )
    .unwrap();
    let new_commit =
        sakka_git::commit_to_codename(tmp.path(), "history-proof", &changed, "New public post")
            .unwrap()
            .unwrap();
    let source = std::fs::read_to_string(&post_path).unwrap();
    let (frontmatter, _) = sakka_content::content::frontmatter::parse_frontmatter(&source).unwrap();
    let new_post = sakka_db::posts::row_from_fm(
        "proof",
        "general",
        "listed",
        &frontmatter,
        &post_path,
        Some(new_owner),
    );
    sakka_db::posts::upsert(&pool, &new_post).await.unwrap();
    sakka_db::posts::record_history_start(
        &pool,
        "proof",
        "general",
        "listed",
        &new_commit.to_string(),
        new_owner,
    )
    .await
    .unwrap();

    let owner_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &owner_token, new_owner, 3600)
        .await
        .unwrap();
    let admin_id = sakka_db::users::create(
        &pool,
        "history-recovery-admin",
        "fake-password-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let admin_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &admin_token, admin_id, 3600)
        .await
        .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("production-proof-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = router(state);
    let (status, current) =
        authenticated_get(&app, "/spaces/proof/general/posts/listed", &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!current.contains("CTF{prior_owners_private_draft}"));

    let (status, history) =
        authenticated_get(&app, "/git/history/proof/general/listed", &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(history.contains(&new_commit.to_string()));
    assert!(!history.contains(&old_commit.to_string()));
    for path in [
        format!("/git/version/{old_commit}/proof/general/listed"),
        format!("/git/diff/{old_commit}/proof/general/listed"),
    ] {
        let (status, body) = authenticated_get(&app, &path, &owner_token).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert!(!body.contains("CTF{prior_owners_private_draft}"));
    }
    let (status, current_version) = authenticated_get(
        &app,
        &format!("/git/version/{new_commit}/proof/general/listed"),
        &owner_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(current_version.contains("New owner's public body"));

    let (status, old_for_admin) = authenticated_get(
        &app,
        &format!("/git/version/{old_commit}/proof/general/listed"),
        &admin_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(old_for_admin.contains("CTF{prior_owners_private_draft}"));

    std::fs::write(&post_path, "Uncommitted replacement").unwrap();
    let (status, history) =
        authenticated_get(&app, "/git/history/proof/general/listed", &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history, "[]");
    let (status, _) = authenticated_get(
        &app,
        &format!("/git/version/{new_commit}/proof/general/listed"),
        &owner_token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn owner_history_excludes_predecessor_when_delete_and_create_share_commit() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Proof'\nbase_url = 'http://localhost'\n",
    )
    .unwrap();
    let post_path = tmp.path().join("content/proof/general/reused.typ");
    std::fs::create_dir_all(post_path.parent().unwrap()).unwrap();
    let changed = ["content/proof/general/reused.typ"];
    std::fs::write(
        &post_path,
        "---\ntitle = 'Prior draft'\ndate = '2026-01-01'\n\
         draft = true\nvisibility = 'private'\n---\n= CTF{batched_delete_private_draft}\n",
    )
    .unwrap();
    let old_commit =
        sakka_git::commit_to_codename(tmp.path(), "history-proof", &changed, "Prior draft")
            .unwrap()
            .unwrap();

    let pool = sakka_db::test_support::pool().await;
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "proof".into(),
            name: "Proof".into(),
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
            git_remote: Some("history-proof".into()),
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();
    sakka_db::categories::insert(
        &pool,
        &sakka_db::categories::CategoryRow {
            space: "proof".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let prior_owner = sakka_db::users::create(
        &pool,
        "prior-race-owner",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let owner = sakka_db::users::create(
        &pool,
        "new-race-owner",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let source = std::fs::read_to_string(&post_path).unwrap();
    let (frontmatter, _) = sakka_content::content::frontmatter::parse_frontmatter(&source).unwrap();
    sakka_db::posts::upsert(
        &pool,
        &sakka_db::posts::row_from_fm(
            "proof",
            "general",
            "reused",
            &frontmatter,
            &post_path,
            Some(prior_owner),
        ),
    )
    .await
    .unwrap();

    // The delete and create requests can be coalesced before the Git queue
    // flushes. Git records a modification, with no intervening deletion.
    std::fs::remove_file(&post_path).unwrap();
    sakka_db::posts::delete(&pool, "proof", "general", "reused")
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, owner, "proof", "author")
        .await
        .unwrap();
    let owner_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &owner_token, owner, 3600)
        .await
        .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("production-proof-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = router(state);
    let created = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/spaces/proof/general/posts")
                .header("cookie", format!("sakka_session={owner_token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "title": "New public post", "slug": "reused", "body": "New owner's body",
                        "draft": false, "visibility": "public"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let new_commit = sakka_git::codename_file_history(
        tmp.path(),
        "history-proof",
        "proof/general/reused.typ",
        10,
    )
    .unwrap()[0]
        .full_id
        .clone();
    let (status, history) =
        authenticated_get(&app, "/git/history/proof/general/reused", &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(history.contains(&new_commit.to_string()));
    assert!(!history.contains(&old_commit.to_string()));
    for path in [
        format!("/git/version/{old_commit}/proof/general/reused"),
        format!("/git/diff/{old_commit}/proof/general/reused"),
    ] {
        let (status, body) = authenticated_get(&app, &path, &owner_token).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert!(!body.contains("CTF{batched_delete_private_draft}"));
    }
    let restore = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/git/restore")
                .header("cookie", format!("sakka_session={owner_token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "space": "proof", "category": "general", "slug": "reused",
                        "version_id": old_commit.to_string()
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(restore.status(), StatusCode::NOT_FOUND);
    let (status, current) =
        authenticated_get(&app, "/spaces/proof/general/posts/reused", &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!current.contains("CTF{batched_delete_private_draft}"));
}
