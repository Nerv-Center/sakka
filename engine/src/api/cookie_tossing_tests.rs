//! Release-shaped session-cookie precedence regression.

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

async fn identity(app: &Router, cookie: &str) -> (StatusCode, Option<String>) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/me")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let name = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["username"]
        .as_str()
        .map(str::to_string);
    (status, name)
}

#[tokio::test]
async fn https_session_cookie_cannot_be_shadowed_by_sibling_domain_cookie() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let victim = sakka_db::users::create(
        &pool,
        "victim-admin",
        "synthetic-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let attacker = sakka_db::users::create(
        &pool,
        "cookie-attacker",
        "synthetic-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::sessions::create(&pool, "victim-session", victim, 3600)
        .await
        .unwrap();
    sakka_db::sessions::create(&pool, "attacker-session", attacker, 3600)
        .await
        .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
    state.dev_mode = false;
    state.is_https = true;
    state.api_token_hash = Some("synthetic-global-token-hash".into());
    let app = super::router(Arc::new(state));

    // A sibling host can set Domain=example.test, Path=/api. That cookie
    // precedes the host's Path=/ cookie in common browser serialization.
    let planted = "sakka_session=attacker-session";
    let received = identity(
        &app,
        "sakka_session=attacker-session; __Host-sakka_session=victim-session",
    )
    .await;
    println!("victim request after sibling cookie injection: {received:?}");
    assert_eq!(received, (StatusCode::OK, Some("victim-admin".into())));
    assert_eq!(identity(&app, planted).await.0, StatusCode::UNAUTHORIZED);
    let set_cookie = super::auth::session_cookie_text("victim-session", true);
    assert!(set_cookie.starts_with("__Host-sakka_session=victim-session;"));
    assert!(set_cookie.contains("; Secure"));
    assert!(set_cookie.contains("; Path=/;"));
    assert!(!set_cookie.contains("Domain="));
    assert_eq!(
        identity(
            &app,
            "__Host-sakka_session=attacker-session; __Host-sakka_session=victim-session"
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED,
    );
}
