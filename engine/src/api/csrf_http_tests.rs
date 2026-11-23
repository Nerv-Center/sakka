//! Real-router proof that browser cookie writes require the site's origin.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use tower::ServiceExt;

use crate::serve::AppState;

async fn fixture_with_config(
    dev_mode: bool,
    public_base_url: &str,
) -> (axum::Router, String, tempfile::TempDir) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let hash = crate::api::auth::hash_password("test-global-token").unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "csrf-admin",
        &crate::api::auth::hash_password("test-password-12345").unwrap(),
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&pool, user_id).await.unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, user_id, 604800)
        .await
        .unwrap();
    let state = std::sync::Arc::new(AppState {
        api_token_hash: Some(hash),
        dev_mode,
        public_base_url: public_base_url.into(),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    (crate::api::router(state), token, tmp)
}

async fn fixture() -> (axum::Router, String, tempfile::TempDir) {
    fixture_with_config(false, "http://localhost:48611").await
}

async fn send(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: &str,
    origin: Option<&str>,
    fetch_site: Option<&str>,
) -> StatusCode {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "localhost:48611")
        .header("cookie", format!("sakka_session={token}"));
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    if let Some(fetch_site) = fetch_site {
        request = request.header("sec-fetch-site", fetch_site);
    }
    app.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn foreign_same_site_page_cannot_trigger_admin_build_or_logout() {
    let (app, token, _tmp) = fixture().await;
    let foreign = Some("http://localhost:48612");
    for route in ["/build", "/auth/logout"] {
        assert_eq!(
            send(
                &app,
                Method::POST,
                route,
                &token,
                foreign,
                Some("same-site")
            )
            .await,
            StatusCode::FORBIDDEN,
            "{route} accepted a same-site foreign-origin cookie request",
        );
    }
    assert_eq!(
        send(&app, Method::GET, "/auth/me", &token, None, None).await,
        StatusCode::OK,
        "rejected logout must leave the admin session active",
    );
}

#[tokio::test]
async fn browser_fetch_metadata_blocks_cross_origin_cookie_write_without_origin() {
    let (app, token, _tmp) = fixture().await;
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/auth/logout",
            &token,
            None,
            Some("same-site")
        )
        .await,
        StatusCode::FORBIDDEN,
    );
}

#[tokio::test]
async fn same_origin_cookie_write_and_originless_script_still_work() {
    let (app, token, _tmp) = fixture().await;
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/build",
            &token,
            Some("http://localhost:48611"),
            Some("same-origin"),
        )
        .await,
        StatusCode::ACCEPTED,
    );
    assert_eq!(
        send(&app, Method::POST, "/auth/logout", &token, None, None).await,
        StatusCode::NO_CONTENT,
    );
}

#[tokio::test]
async fn vite_origin_remains_allowed_only_in_local_dev_mode() {
    let (app, token, _tmp) = fixture_with_config(true, "").await;
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/auth/logout",
            &token,
            Some("http://localhost:5173"),
            Some("same-site"),
        )
        .await,
        StatusCode::NO_CONTENT,
    );
}

#[tokio::test]
async fn bearer_client_without_cookie_keeps_cross_origin_access() {
    let (app, _, _tmp) = fixture().await;
    let request = Request::builder()
        .method(Method::DELETE)
        .uri("/admin/honeypot/192.0.2.1")
        .header("authorization", "Bearer test-global-token")
        .header("origin", "http://localhost:48612")
        .extension(crate::api::local_peer())
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::OK,);
}
