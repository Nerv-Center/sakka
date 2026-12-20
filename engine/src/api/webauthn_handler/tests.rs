//! Passkey endpoint and policy regressions.

use super::*;
use axum::body::Body;
use axum::http::Request;
use sakka_auth::mac::MfaRequirement;
use tempfile::TempDir;
use tower::ServiceExt;

mod delete_revocation;
mod enrollment_revocation;
mod session_admission;

const POLICY_CREDENTIAL_ID: &str = "aabbccdd";

async fn make_state(tmp: &std::path::Path) -> Arc<crate::serve::AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

fn make_auth_user(id: i64, username: &str) -> AuthUser {
    AuthUser {
        id,
        username: username.to_string(),
        role: "admin".to_string(),
    }
}

/// Minimal base64url-decodable dummy bytes. These satisfy the
/// `Base64UrlSafeData` deserializer without being a real credential.
fn dummy_register_cred() -> webauthn_rs::prelude::RegisterPublicKeyCredential {
    serde_json::from_str(
        r#"{
        "id": "AAAA",
        "rawId": "AAAA",
        "type": "public-key",
        "response": {
            "attestationObject": "AAAA",
            "clientDataJSON": "AAAA"
        }
    }"#,
    )
    .expect("dummy RegisterPublicKeyCredential should parse")
}

fn dummy_auth_cred() -> webauthn_rs::prelude::PublicKeyCredential {
    serde_json::from_str(
        r#"{
        "id": "AAAA",
        "rawId": "AAAA",
        "type": "public-key",
        "response": {
            "authenticatorData": "AAAA",
            "clientDataJSON": "AAAA",
            "signature": "AAAA"
        }
    }"#,
    )
    .expect("dummy PublicKeyCredential should parse")
}

// The credential has already been verified at this boundary. These tests
// exercise the real policy lookup and session issuance, not WebAuthn crypto.
async fn policy_user(state: &AppState, role: sakka_db::users::Role) -> sakka_db::users::UserRow {
    let id = sakka_db::users::create(&state.pool, "policy-user", "unused-test-hash", role)
        .await
        .unwrap();
    sakka_db::passkeys::insert(&state.pool, id, "{}", "Synthetic key", POLICY_CREDENTIAL_ID)
        .await
        .unwrap();
    sakka_db::users::find_by_id(&state.pool, id)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn passkey_admin_nonlocal_mfa_floor_blocks_unenrolled_accounts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let user = policy_user(&state, sakka_db::users::Role::Admin).await;
    for mfa in [MfaRequirement::Optional, MfaRequirement::Exempt] {
        let mut config = sakka_auth::mac::MacConfig::default();
        let mut zones = sakka_auth::mac::ZonePolicies::default();
        zones.lan.mfa = mfa;
        zones.wan.mfa = mfa;
        config.users.insert(user.id, zones);
        sakka_db::mac::save_config(&state.pool, &config)
            .await
            .unwrap();
        for ip in ["10.0.0.20", "203.0.113.20"] {
            let result = finish_verified_passkey_login(
                &state,
                &user,
                POLICY_CREDENTIAL_ID,
                crate::api::origin_from(ip).0,
                0,
            )
            .await;
            assert!(
                matches!(result, Err(ApiError(axum::http::StatusCode::FORBIDDEN, _))),
                "admin with {mfa:?} at {ip} must not receive a session without MFA enrollment"
            );
        }
    }
}

#[tokio::test]
async fn passkey_admin_nonlocal_mfa_floor_challenges_enrolled_accounts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let user = policy_user(&state, sakka_db::users::Role::Admin).await;
    sakka_db::totp::set_secret(&state.pool, user.id, "JBSWY3DPEHPK3PXP")
        .await
        .unwrap();
    let response = finish_verified_passkey_login(
        &state,
        &user,
        POLICY_CREDENTIAL_ID,
        crate::api::origin_from("203.0.113.20").0,
        0,
    )
    .await
    .unwrap();
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    let body = axum::body::to_bytes(response.into_body(), 8192)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["needs_totp"], true);
    assert!(payload["mfa_token"].as_str().is_some());
    assert_eq!(state.mfa_pending.lock().await.len(), 1);
}

#[tokio::test]
async fn passkey_local_admin_and_regular_user_keep_configured_access() {
    for (role, ip) in [
        (sakka_db::users::Role::Admin, "127.0.0.1"),
        (sakka_db::users::Role::User, "203.0.113.20"),
    ] {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let user = policy_user(&state, role).await;
        let response = finish_verified_passkey_login(
            &state,
            &user,
            POLICY_CREDENTIAL_ID,
            crate::api::origin_from(ip).0,
            0,
        )
        .await
        .unwrap();
        assert!(response.headers().get(header::SET_COOKIE).is_some());
    }
}

#[tokio::test]
async fn invalid_mac_policy_cannot_issue_a_passkey_session() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let user = policy_user(&state, sakka_db::users::Role::User).await;
    sakka_db::settings::set(&state.pool, sakka_db::settings::MAC_CONFIG, "{")
        .await
        .unwrap();
    let result = finish_verified_passkey_login(
        &state,
        &user,
        POLICY_CREDENTIAL_ID,
        crate::api::origin_from("203.0.113.20").0,
        0,
    )
    .await;
    assert!(matches!(
        result,
        Err(ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, _))
    ));
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = $1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn passkey_blocked_zone_still_denies_an_enrolled_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let user = policy_user(&state, sakka_db::users::Role::Admin).await;
    sakka_db::totp::set_secret(&state.pool, user.id, "JBSWY3DPEHPK3PXP")
        .await
        .unwrap();
    let mut config = sakka_auth::mac::MacConfig::default();
    let mut zones = sakka_auth::mac::ZonePolicies::default();
    zones.wan.allowed = false;
    config.users.insert(user.id, zones);
    sakka_db::mac::save_config(&state.pool, &config)
        .await
        .unwrap();
    let result = finish_verified_passkey_login(
        &state,
        &user,
        POLICY_CREDENTIAL_ID,
        crate::api::origin_from("203.0.113.20").0,
        0,
    )
    .await;
    assert!(matches!(
        result,
        Err(ApiError(axum::http::StatusCode::FORBIDDEN, _))
    ));
    assert!(state.mfa_pending.lock().await.is_empty());
}

// --- authenticate_start ---

#[tokio::test]
async fn distributed_passkey_starts_cannot_block_a_fresh_browser() {
    let temporary = TempDir::new().unwrap();
    let state = make_state(temporary.path()).await;
    let app = crate::api::router(state.clone());

    for source in 1..=25 {
        for _ in 0..4 {
            let source_app = app
                .clone()
                .layer(Extension(crate::api::ClientIp(Some(format!(
                    "203.0.113.{source}"
                )))));
            let request = Request::builder()
                .method("POST")
                .uri("/auth/passkey/authenticate/start")
                .body(Body::empty())
                .unwrap();
            let response = source_app.oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "source {source}");
        }
    }

    let fresh_app = app
        .clone()
        .layer(Extension(crate::api::ClientIp(Some("198.51.100.9".into()))));
    let request = Request::builder()
        .method("POST")
        .uri("/auth/passkey/authenticate/start")
        .body(Body::empty())
        .unwrap();
    let response = fresh_app.oneshot(request).await.unwrap();
    println!(
        "fresh passkey browser after 100 starts: {}",
        response.status()
    );
    assert_eq!(response.status(), StatusCode::OK);
    assert!(state.webauthn_auth_states.lock().await.len() <= 100);

    for _ in 0..10 {
        let source_app = app
            .clone()
            .layer(Extension(crate::api::ClientIp(Some("192.0.2.55".into()))));
        let request = Request::builder()
            .method("POST")
            .uri("/auth/passkey/authenticate/start")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            source_app.oneshot(request).await.unwrap().status(),
            StatusCode::OK
        );
    }
    let pending = state.webauthn_auth_states.lock().await;
    assert!(
        pending
            .values()
            .filter(|ceremony| ceremony.source_ip.as_deref() == Some("192.0.2.55"))
            .count()
            <= 8
    );
}

#[tokio::test]
async fn test_authenticate_start_returns_challenge() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let result = authenticate_start(State(state), Extension(crate::api::ClientIp(None))).await;
    assert!(result.is_ok());
    let json = result.unwrap().0;
    assert!(!json.state_id.is_empty());
}

#[tokio::test]
async fn test_authenticate_start_challenge_stored() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let result = authenticate_start(State(state.clone()), Extension(crate::api::ClientIp(None)))
        .await
        .unwrap();
    let state_id = result.0.state_id.clone();

    let map = state.webauthn_auth_states.lock().await;
    assert!(map.contains_key(&state_id));
}

// --- register_start ---

#[tokio::test]
async fn one_account_cannot_exhaust_passkey_registration_states() {
    let temporary = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut application = crate::serve::test_app_state(temporary.path(), pool.clone()).await;
    application.api_token_hash = Some(crate::api::auth::hash_password("synthetic-token").unwrap());
    let state = Arc::new(application);
    let app = crate::api::router(state.clone());

    let mut sessions = Vec::new();
    let mut users = Vec::new();
    for name in ["reg-flooder", "reg-victim"] {
        let id = sakka_db::users::create(
            &pool,
            name,
            "unused-password-hash",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&pool, &token, id, 3600)
            .await
            .unwrap();
        users.push(id);
        sessions.push(token);
    }

    for index in 0..100 {
        let request = Request::builder()
            .method("POST")
            .uri("/auth/passkey/register/start")
            .header("cookie", format!("sakka_session={}", sessions[0]))
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "attacker start {index}");
    }
    let request = Request::builder()
        .method("POST")
        .uri("/auth/passkey/register/start")
        .header("cookie", format!("sakka_session={}", sessions[1]))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    println!(
        "victim registration after 100 attacker starts: {}",
        response.status()
    );
    assert_eq!(response.status(), StatusCode::OK);
    let pending = state.webauthn_reg_states.lock().await;
    assert!(pending.len() <= 100);
    assert!(
        pending
            .values()
            .filter(|ceremony| ceremony.user_id == users[0])
            .count()
            <= 8
    );
    assert_eq!(
        pending
            .values()
            .filter(|ceremony| ceremony.user_id == users[1])
            .count(),
        1
    );
}

#[tokio::test]
async fn test_register_start_returns_challenge() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let result = register_start(State(state), Extension(make_auth_user(1, "alice"))).await;
    assert!(result.is_ok());
    assert!(!result.unwrap().0.state_id.is_empty());
}

#[tokio::test]
async fn test_register_start_challenge_stored() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let result = register_start(State(state.clone()), Extension(make_auth_user(1, "alice")))
        .await
        .unwrap();
    let state_id = result.0.state_id.clone();

    let map = state.webauthn_reg_states.lock().await;
    assert!(map.contains_key(&state_id));
}

// --- register_finish validation (fires before credential is touched) ---

#[tokio::test]
async fn test_register_finish_empty_name() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = register_finish(
        State(state),
        Extension(make_auth_user(1, "alice")),
        HeaderMap::new(),
        Json(RegisterFinishPayload {
            state_id: "irrelevant".to_string(),
            name: "   ".to_string(),
            credential: dummy_register_cred(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_register_finish_name_too_long() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = register_finish(
        State(state),
        Extension(make_auth_user(1, "alice")),
        HeaderMap::new(),
        Json(RegisterFinishPayload {
            state_id: "irrelevant".to_string(),
            name: "x".repeat(65),
            credential: dummy_register_cred(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_register_finish_invalid_state_id() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = register_finish(
        State(state),
        Extension(make_auth_user(1, "alice")),
        HeaderMap::new(),
        Json(RegisterFinishPayload {
            state_id: "no-such-state".to_string(),
            name: "My Key".to_string(),
            credential: dummy_register_cred(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

// --- authenticate_finish validation ---

#[tokio::test]
async fn test_authenticate_finish_invalid_state_id() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = authenticate_finish(
        State(state),
        crate::api::origin_unknown(),
        Json(AuthenticateFinishPayload {
            state_id: "no-such-state".to_string(),
            credential: dummy_auth_cred(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

// --- list_passkeys ---

#[tokio::test]
async fn test_list_passkeys_empty_for_new_user() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let result = list_passkeys(State(state), Extension(make_auth_user(99, "bob"))).await;
    assert!(result.is_ok());
    assert!(result.unwrap().0.is_empty());
}

// --- delete_passkey ---

#[tokio::test]
async fn test_delete_nonexistent_passkey() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "alice",
        "test-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = "synthetic-nonexistent-passkey-session";
    sakka_db::sessions::create(&state.pool, session, user_id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );

    let err = delete_passkey(
        State(state),
        Extension(make_auth_user(user_id, "alice")),
        Path(999_i64),
        headers,
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}
