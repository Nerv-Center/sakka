//! Real-router TOTP redemption race against a committed network deny.

use super::*;
use axum::{Router, body::Body, http::Request, routing::post};
use tower::ServiceExt;

#[tokio::test]
async fn held_totp_verify_cannot_claim_code_or_session_after_wan_deny() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let user_id = sakka_db::users::create(
        &pool,
        "raced-totp-login",
        "synthetic-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let Secret::Encoded(encoded) = Secret::Raw(vec![0x65; 20]).to_encoded() else {
        unreachable!()
    };
    sakka_db::totp::set_secret(&pool, user_id, &encoded)
        .await
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let mfa_token = crate::api::auth::issue_mfa_challenge(
        &state,
        user_id,
        "synthetic-password-hash".into(),
        sakka_db::admission::FirstFactor::Password,
        0,
    )
    .await;
    let code = totp_from_base32(&encoded)
        .unwrap()
        .generate_current()
        .unwrap();
    let router = Router::new()
        .route("/api/auth/totp/verify", post(verify))
        .layer(crate::api::origin_from("203.0.113.56"))
        .with_state(state);
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("totp-session", "raced-totp-login");
    let held = tokio::spawn(async move {
        router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/totp/verify")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({"mfa_token": mfa_token, "code": code}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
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
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM totp_code_claims WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((sessions, claims), (0, 0));
}
