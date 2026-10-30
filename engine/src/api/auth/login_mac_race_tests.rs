//! Real-router password login race against a committed network deny.

use super::*;
use axum::{Router, body::Body, http::Request, routing::post};
use tower::ServiceExt;

#[tokio::test]
async fn held_password_login_cannot_insert_session_after_wan_deny() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let hash = hash_password("correct-password123").unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "raced-password-login",
        &hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let router = Router::new()
        .route("/api/auth/login", post(login))
        .layer(Extension(ClientIp(Some("203.0.113.55".into()))))
        .with_state(state.clone());
    let (started, resume) = credential_race_tests::install("login-session", "raced-password-login");
    let held = tokio::spawn(async move {
        router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"raced-password-login","password":"correct-password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    let response = held.await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}
