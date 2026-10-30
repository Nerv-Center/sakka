//! Router-level authorization regressions for admin-managed editor data.
//! These reads return stored source values, so they must require admin auth.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use crate::serve::AppState;

#[tokio::test]
async fn anonymous_cannot_read_admin_theme_config_blob() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "ctf",
        "private",
        &serde_json::json!({ "ctf_flag": "CTF{stored_editor_config}" }),
    )
    .await
    .unwrap();
    let state = std::sync::Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state);
    let request = Request::builder()
        .uri("/theme-configs/ctf/private?theme=vanilla-base")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(response.into_body(), 1024).await.unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("CTF{stored_editor_config}"));
}

#[tokio::test]
async fn anonymous_cannot_read_configured_editor_snippet() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'CTF'\nbase_url = ''\n[[snippets]]\nlabel = 'private'\ntemplate = 'CTF{editor_template}'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = std::sync::Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state);
    let request = Request::builder()
        .uri("/snippets")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("CTF{editor_template}"));
}

#[tokio::test]
async fn ordinary_user_cannot_read_admin_editor_values() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'CTF'\nbase_url = ''\n[[snippets]]\nlabel = 'private'\ntemplate = 'CTF{editor_template}'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "ctf",
        "private",
        &serde_json::json!({ "ctf_flag": "CTF{stored_editor_config}" }),
    )
    .await
    .unwrap();
    let password_hash = crate::api::auth::hash_password("test-password").unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "ctf-user",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let user_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &user_token, user_id, 3600)
        .await
        .unwrap();
    let state = std::sync::Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state);

    for uri in ["/theme-configs/ctf/private?theme=vanilla-base", "/snippets"] {
        let request = Request::builder()
            .uri(uri)
            .header("cookie", format!("sakka_session={user_token}"))
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }
}
