use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

mod inflight_publish;
mod inflight_save;
mod owned;

async fn app() -> (tempfile::TempDir, Arc<crate::serve::AppState>, String) {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("error")
        .with_test_writer()
        .try_init();
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Test'\nbase_url='http://localhost'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let pool = sakka_db::test_support::pool().await;
    for slug in ["news", "other", "secret"] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,$3)",
        ))
        .bind(slug)
        .bind(slug)
        .bind(if slug == "secret" {
            "private"
        } else {
            "public"
        })
        .execute(&pool)
        .await
        .unwrap();
        std::fs::create_dir_all(tmp.path().join("content").join(slug).join("general")).unwrap();
    }
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let (_, token) = user(&state.pool, "admin", sakka_db::users::Role::Admin).await;
    (tmp, state, token)
}
async fn user(pool: &sakka_db::Pool, name: &str, role: sakka_db::users::Role) -> (i64, String) {
    let id = sakka_db::users::create(pool, name, "unused-test-hash", role)
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604800)
        .await
        .unwrap();
    (id, token)
}
async fn call(
    state: Arc<crate::serve::AppState>,
    token: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("cookie", format!("sakka_session={token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 12 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(String::from_utf8_lossy(&bytes))),
    )
}
fn draft() -> Value {
    json!({"document":{"version":2,"sections":[{"id":"copy","name":"Copy","type":"text","body":"Private draft"}]}})
}

#[tokio::test]
async fn portal_get_does_not_migrate_and_saves_are_private_with_revision_conflicts() {
    let (tmp, state, token) = app().await;
    let (status, initial) = call(
        state.clone(),
        &token,
        "GET",
        "/spaces/news/portal/editor",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    assert_eq!(initial["revision"], 0);
    assert_eq!(initial["public_url"], "http://localhost/blogs/news/");
    assert!(
        sakka_db::space_portals::get(&state.pool, "news")
            .await
            .unwrap()
            .is_none()
    );
    let payload = json!({"draft":draft(),"expected_revision":0});
    let (status, saved) = call(
        state.clone(),
        &token,
        "PUT",
        "/spaces/news/portal/editor",
        payload.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["revision"], 1);
    assert_eq!(
        call(
            state.clone(),
            &token,
            "PUT",
            "/spaces/news/portal/editor",
            payload
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert!(
        sakka_db::space_portals::list_published(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!tmp.path().join("content/news/_portal.json").exists());
    assert!(
        sakka_db::pages::list_full(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn portal_routes_enforce_owner_customization_and_script_privileges() {
    let (_tmp, state, admin) = app().await;
    let (id, member) = user(&state.pool, "member", sakka_db::users::Role::User).await;
    let routes = [
        ("GET", "editor"),
        ("PUT", "editor"),
        ("GET", "catalog"),
        ("POST", "preview"),
        ("POST", "publish"),
        ("GET", "publications/unknown"),
    ];
    for role in ["reader", "author", "editor"] {
        sakka_db::permissions::set(&state.pool, id, "news", role)
            .await
            .unwrap();
        for (method, suffix) in routes {
            let (status, _) = call(
                state.clone(),
                &member,
                method,
                &format!("/spaces/news/portal/{suffix}"),
                json!({"draft":draft(),"expected_revision":0}),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role} {method} {suffix}");
        }
    }
    sakka_db::permissions::set(&state.pool, id, "news", "space-admin")
        .await
        .unwrap();
    assert_eq!(
        call(
            state.clone(),
            &member,
            "GET",
            "/spaces/other/portal/editor",
            json!(null)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            state.clone(),
            &member,
            "GET",
            "/spaces/news/portal/editor",
            json!(null)
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut value = draft();
    value["document"]["script"] = json!("admin-script");
    assert_eq!(
        call(
            state.clone(),
            &member,
            "PUT",
            "/spaces/news/portal/editor",
            json!({"draft":value,"expected_revision":0})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            state.clone(),
            &member,
            "POST",
            "/spaces/news/portal/preview",
            json!({"draft":draft(),"test_scripts":true})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    sakka_db::settings::set(
        &state.pool,
        &sakka_db::settings::space_customization_key("news"),
        "false",
    )
    .await
    .unwrap();
    for (method, suffix) in routes {
        let payload = if suffix == "preview" {
            json!({"draft":draft()})
        } else {
            json!({"draft":draft(),"expected_revision":0})
        };
        assert_eq!(
            call(
                state.clone(),
                &member,
                method,
                &format!("/spaces/news/portal/{suffix}"),
                payload
            )
            .await
            .0,
            StatusCode::FORBIDDEN,
            "locked {suffix}"
        );
    }
    assert_eq!(
        call(
            state.clone(),
            &admin,
            "GET",
            "/spaces/news/portal/editor",
            json!(null)
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn portal_rejects_foreign_identity_and_does_not_disclose_other_publications() {
    let (_tmp, state, token) = app().await;
    for field in ["theme", "space"] {
        let mut value = draft();
        value["document"][field] = json!("other");
        assert_eq!(
            call(
                state.clone(),
                &token,
                "PUT",
                "/spaces/news/portal/editor",
                json!({"draft":value,"expected_revision":0})
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    let value: sakka_content::space_portal::SpacePortalDraft =
        serde_json::from_value(draft()).unwrap();
    sakka_db::test_support::space_write(&state.pool, "other")
        .await
        .save_portal(&value, 0)
        .await
        .unwrap();
    let op = sakka_db::test_support::space_write(&state.pool, "other")
        .await
        .enqueue_portal_publication(1, "other-request")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        call(
            state.clone(),
            &token,
            "GET",
            &format!("/spaces/news/portal/publications/{}", op.id),
            json!(null)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn published_portal_rejects_legacy_layout_writes_but_allows_unrelated_settings() {
    let (_tmp, state, token) = app().await;
    let value = serde_json::from_value(draft()).unwrap();
    sakka_db::test_support::space_write(&state.pool, "news")
        .await
        .save_portal(&value, 0)
        .await
        .unwrap();
    let op = sakka_db::test_support::space_write(&state.pool, "news")
        .await
        .enqueue_portal_publication(1, "publish-news")
        .await
        .unwrap()
        .unwrap();
    sakka_db::publications::start(&state.pool, &op.id, "test-generation")
        .await
        .unwrap();
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    for (method, path, body) in [
        ("PUT", "/spaces/news", json!({"layout":"magazine"})),
        ("PUT", "/spaces/news", json!({"sections":[]})),
        ("PUT", "/spaces/news", json!({"space_type":"wiki"})),
        ("PATCH", "/settings/space/news", json!({"sections":"[]"})),
        ("PATCH", "/settings/space/news", json!({"layout":null})),
    ] {
        let (status, result) = call(state.clone(), &token, method, path, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}: {result}");
    }
    let (status, result) = call(
        state.clone(),
        &token,
        "PATCH",
        "/settings/space/news",
        json!({"description":"Updated description"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
}

#[tokio::test]
async fn portal_catalog_and_preview_filter_private_content_and_render_actual_draft() {
    let (tmp, state, token) = app().await;
    for (space, slug, fields) in [
        ("news", "visible", ""),
        ("news", "draft", "draft=true"),
        ("news", "private", "visibility='private'"),
        ("secret", "hidden", ""),
        ("other", "public", "byline='Writer'"),
    ] {
        std::fs::write(
            tmp.path()
                .join(format!("content/{space}/general/{slug}.typ")),
            format!("---\ntitle='{slug}'\ndate='2026-01-01'\n{fields}\n---\nArticle"),
        )
        .unwrap();
    }
    let (status, catalog) = call(
        state.clone(),
        &token,
        "GET",
        "/spaces/news/portal/catalog",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    let slugs: Vec<_> = catalog["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["slug"].as_str().unwrap())
        .collect();
    assert_eq!(slugs.len(), 2, "{catalog}");
    assert!(slugs.contains(&"visible") && slugs.contains(&"public"));
    assert!(
        !catalog["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["slug"] == "secret")
    );
    let (status, preview) = call(
        state.clone(),
        &token,
        "POST",
        "/spaces/news/portal/preview",
        json!({"draft":draft()}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/preview/html/{}",
                    preview["token"].as_str().unwrap()
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let csp = response
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(!csp.contains("'unsafe-eval'"));
    let html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("Private draft") && html.contains("portal-news"));
    assert!(!tmp.path().join("content/news/_portal.json").exists());
}
