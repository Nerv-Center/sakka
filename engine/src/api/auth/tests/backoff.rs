//! Login backoff delay bounds.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn oversized_login_username_is_rejected_before_backoff_storage() {
    let tmp = tempfile::TempDir::new().unwrap();
    super::write_test_config(tmp.path(), false, None);
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
    state.api_token_hash = Some(crate::api::auth::hash_password("synthetic-api-token").unwrap());
    let backoff = state.login_backoff.clone();
    let app = crate::api::router_from(std::sync::Arc::new(state), "203.0.113.77").layer(
        axum::Extension(crate::api::ClientIp(Some("203.0.113.77".into()))),
    );
    let username = format!("ctf_login_growth_{}", "x".repeat(1024 * 1024));
    let body = serde_json::json!({
        "username": username,
        "password": "synthetic wrong password"
    });
    let request = Request::builder()
        .method("POST")
        .uri("/auth/login")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    backoff.record_failure(&username);
    assert_eq!(backoff.delay_for(&username), std::time::Duration::ZERO);
}

#[tokio::test]
async fn wrong_password_attempts_cannot_delay_the_victims_correct_login() {
    let tmp = tempfile::TempDir::new().unwrap();
    super::write_test_config(tmp.path(), false, None);
    let pool = sakka_db::test_support::pool().await;
    let hash = crate::api::auth::hash_password("Synthetic-Password-2839!").unwrap();
    sakka_db::users::create(&pool, "victim", &hash, sakka_db::users::Role::User)
        .await
        .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
    state.api_token_hash = Some(crate::api::auth::hash_password("synthetic-api-token").unwrap());
    let backoff = state.login_backoff.clone();
    let app = crate::api::router_from(std::sync::Arc::new(state), "127.0.0.1").layer(
        axum::Extension(crate::api::ClientIp(Some("127.0.0.1".into()))),
    );

    for _ in 0..2 {
        let request = Request::builder()
            .method("POST")
            .uri("/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"username":"victim","password":"wrong-password"}"#,
            ))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    let request = Request::builder()
        .method("POST")
        .uri("/auth/login")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"username":"victim","password":"wrong-password"}"#,
        ))
        .unwrap();
    let failed_started = std::time::Instant::now();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(failed_started.elapsed() >= std::time::Duration::from_millis(900));

    // Raise the recorded delay to eight seconds without adding more slow HTTP
    // failures. A correct login must not wait for this attacker-controlled delay.
    backoff.record_failure("victim");
    backoff.record_failure("victim");
    assert!(backoff.delay_for("victim") >= std::time::Duration::from_secs(8));

    let request = Request::builder()
        .method("POST")
        .uri("/auth/login")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"username":"victim","password":"Synthetic-Password-2839!"}"#,
        ))
        .unwrap();
    let response = tokio::time::timeout(std::time::Duration::from_secs(6), app.oneshot(request))
        .await
        .expect("attacker's failures delayed a correct login")
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

/// Failed logins under other names must not clear the delay a username owes,
/// even when the backoff table has no room left.
#[tokio::test]
async fn failed_logins_under_other_names_do_not_clear_a_victims_delay() {
    let tmp = tempfile::TempDir::new().unwrap();
    super::write_test_config(tmp.path(), false, None);
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
    state.api_token_hash = Some(crate::api::auth::hash_password("synthetic-api-token").unwrap());
    let backoff = std::sync::Arc::new(mamori::login_backoff::LoginBackoff::new(
        std::time::Duration::from_secs(60),
        std::time::Duration::from_secs(1800),
        2,
    ));
    state.login_backoff = backoff.clone();
    let app = crate::api::local_router(std::sync::Arc::new(state));

    backoff.record_failure("victim");
    backoff.record_failure("victim");
    let owed = backoff.delay_for("victim");
    assert!(!owed.is_zero());

    for name in ["spray-one", "spray-two"] {
        let request = Request::builder()
            .method("POST")
            .uri("/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({"username": name, "password": "wrong-password"}).to_string(),
            ))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert!(
        backoff.delay_for("victim") >= owed,
        "the victim now owes {:?}",
        backoff.delay_for("victim")
    );
}

/// Login backoff max delay must be >= 300s to limit brute-force velocity.
#[test]
fn security_backoff_max_delay_is_sufficient() {
    let backoff = mamori::login_backoff::LoginBackoff::new(
        std::time::Duration::from_secs(crate::serve::BACKOFF_MAX_DELAY_SECS),
        std::time::Duration::from_secs(1800),
        1,
    );
    for _ in 0..20 {
        backoff.record_failure("repeated-failure");
    }
    assert!(
        backoff.delay_for("repeated-failure") >= std::time::Duration::from_secs(300),
        "backoff max delay must be at least 300s"
    );
}
