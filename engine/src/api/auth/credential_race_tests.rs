//! Deterministic credential-revocation races against the real HTTP handlers.
//! Independent test runtimes cannot consume each other's request barriers.

use super::*;
use crate::api::password_handler::{ChangePasswordRequest, change_password_handler};
use axum::extract::Path;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};
use tokio::sync::oneshot;

struct Gate {
    started: oneshot::Sender<()>,
    resume: oneshot::Receiver<()>,
}

type GateKey = (tokio::runtime::Id, &'static str, String);
static GATES: OnceLock<Mutex<HashMap<GateKey, Gate>>> = OnceLock::new();

pub(crate) fn install(
    flow: &'static str,
    username: &str,
) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
    let (started_tx, started_rx) = oneshot::channel();
    let (resume_tx, resume_rx) = oneshot::channel();
    let mut gates = GATES.get_or_init(Mutex::default).lock().unwrap();
    gates.retain(|_, gate| !gate.started.is_closed());
    gates.insert(
        (
            tokio::runtime::Handle::current().id(),
            flow,
            username.into(),
        ),
        Gate {
            started: started_tx,
            resume: resume_rx,
        },
    );
    (started_rx, resume_tx)
}

pub(crate) async fn pause(flow: &'static str, username: &str) {
    let gate = GATES.get_or_init(Mutex::default).lock().unwrap().remove(&(
        tokio::runtime::Handle::current().id(),
        flow,
        username.into(),
    ));
    if let Some(gate) = gate {
        let _ = gate.started.send(());
        let _ = gate.resume.await;
    }
}

#[test]
fn synchronization_hooks_do_not_cross_runtime_boundaries() {
    let first = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let second = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let (started, resume) = {
        let _entered = first.enter();
        install("runtime-isolation", "same-user")
    };
    second.block_on(async {
        assert!(
            tokio::time::timeout(
                sakka_db::test_support::HANG_LIMIT,
                pause("runtime-isolation", "same-user")
            )
            .await
            .is_ok(),
            "another test runtime consumed this runtime's request barrier"
        );
    });
    first.block_on(async {
        let paused = tokio::spawn(pause("runtime-isolation", "same-user"));
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
            .await
            .unwrap()
            .unwrap();
        resume.send(()).unwrap();
        paused.await.unwrap();
    });
}

async fn fixture(username: &str) -> (tempfile::TempDir, Arc<AppState>, i64) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let hash = tokio::task::spawn_blocking(|| hash_password("old-credential123"))
        .await
        .unwrap()
        .unwrap();
    let id = sakka_db::users::create(&pool, username, &hash, sakka_db::users::Role::User)
        .await
        .unwrap();
    (tmp, state, id)
}

// Model local operator recovery while an in-flight request still holds old credentials.
async fn reset(state: Arc<AppState>, id: i64) {
    let hash = tokio::task::spawn_blocking(|| hash_password("admin-reset123"))
        .await
        .unwrap()
        .unwrap();
    let pool = state.pool.clone();
    state
        .session_cache
        .revoke_user_after(id, async move {
            sakka_db::users::update_password_by_id(&pool, id, &hash).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn credential_race_registration_cannot_mint_a_session_after_reset() {
    let (_tmp, state, _) = fixture("registration-operator").await;
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let (started, resume) = install("register", "raced-registration");
    let registering_state = state.clone();
    let registration = tokio::spawn(async move {
        register(
            State(registering_state),
            crate::api::origin_from("127.0.0.1"),
            axum::http::HeaderMap::new(),
            Json(RegisterRequest {
                username: "raced-registration".into(),
                password: "old-credential123".into(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let user = sakka_db::users::find_by_username(&state.pool, "raced-registration")
        .await
        .unwrap()
        .unwrap();
    reset(state, user.id).await;
    resume.send(()).unwrap();
    assert!(
        matches!(
            registration.await.unwrap(),
            Err(ApiError(StatusCode::UNAUTHORIZED, _))
        ),
        "registration minted a session after the account credential was reset"
    );
}

#[tokio::test]
async fn credential_role_promotion_revokes_preexisting_login_session() {
    let (_tmp, state, id) = fixture("existing-promoted-login").await;
    let response = login(
        State(state.clone()),
        crate::api::origin_from("8.8.8.8"),
        Json(LoginRequest {
            username: "existing-promoted-login".into(),
            password: "old-credential123".into(),
        }),
    )
    .await
    .unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let auth: sakka_auth::AuthResponse = serde_json::from_slice(&bytes).unwrap();
    let _ = crate::api::users_handler::update_role(
        State(state.clone()),
        Extension(AuthUser {
            id: 0,
            username: "operator".into(),
            role: "admin".into(),
        }),
        Path(id),
        axum::http::HeaderMap::new(),
        Json(crate::api::users_handler::UpdateRole {
            role: "admin".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        sakka_db::sessions::find_for_user(&state.pool, &auth.token)
            .await
            .unwrap(),
        None,
        "a password-only session gained the promoted role without fresh authentication"
    );
}

#[tokio::test]
async fn credential_race_old_password_login_cannot_mint_a_session_after_reset() {
    let (_tmp, state, id) = fixture("raced-login").await;
    let (started, resume) = install("login", "raced-login");
    let login_state = state.clone();
    let logging_in = tokio::spawn(async move {
        login(
            State(login_state),
            crate::api::origin_from("127.0.0.1"),
            Json(LoginRequest {
                username: "raced-login".into(),
                password: "old-credential123".into(),
            }),
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    reset(state, id).await;
    resume.send(()).unwrap();
    let result = logging_in.await.unwrap();
    assert!(
        matches!(result, Err(ApiError(StatusCode::UNAUTHORIZED, _))),
        "a password verified before reset minted a fresh session after revocation"
    );
}

#[tokio::test]
async fn credential_race_self_change_cannot_overwrite_a_completed_local_reset() {
    let (_tmp, state, id) = fixture("raced-change").await;
    let (started, resume) = install("change", "raced-change");
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &session, id, 3600)
        .await
        .unwrap();
    let changing_state = state.clone();
    let changing = tokio::spawn(async move {
        change_password_handler(
            State(changing_state),
            crate::api::write_authority::WriteAuthority::for_test(
                AuthUser {
                    id,
                    username: "raced-change".into(),
                    role: "user".into(),
                },
                Some(sha256_hex(&session)),
                crate::api::policy::AuthLevel::Auth,
                None,
            ),
            Json(ChangePasswordRequest {
                current: "old-credential123".into(),
                new: "self-change123".into(),
            }),
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    reset(state.clone(), id).await;
    resume.send(()).unwrap();
    let result = changing.await.unwrap();
    let current = sakka_db::users::find_by_id(&state.pool, id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        verify_password("admin-reset123", &current.password_hash),
        "an in-flight self-change replaced the admin's newly reset credential"
    );
    assert!(matches!(
        result,
        Err(ApiError(StatusCode::UNAUTHORIZED | StatusCode::CONFLICT, _))
    ));
}

async fn pending_mfa(
    state: Arc<AppState>,
    id: i64,
    username: &str,
    secret_byte: u8,
) -> crate::api::totp_handler::VerifyRequest {
    let secret = totp_rs::Secret::Raw(vec![secret_byte; 20]);
    let totp_rs::Secret::Encoded(encoded) = secret.to_encoded() else {
        unreachable!()
    };
    sakka_db::totp::set_secret(&state.pool, id, &encoded)
        .await
        .unwrap();
    let response = login(
        State(state),
        crate::api::origin_from("8.8.8.8"),
        Json(LoginRequest {
            username: username.into(),
            password: "old-credential123".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let pending: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let totp = totp_rs::TOTP::new(
        totp_rs::Algorithm::SHA1,
        6,
        1,
        30,
        vec![secret_byte; 20],
        None,
        String::new(),
    )
    .unwrap();
    serde_json::from_value(serde_json::json!({
        "mfa_token": pending["mfa_token"], "code": totp.generate_current().unwrap(),
    }))
    .unwrap()
}

#[tokio::test]
async fn credential_race_pending_mfa_from_old_password_cannot_survive_reset() {
    let (_tmp, state, id) = fixture("raced-mfa").await;
    let proof = pending_mfa(state.clone(), id, "raced-mfa", 0x67).await;
    reset(state.clone(), id).await;
    let result = crate::api::totp_handler::verify(
        State(state),
        crate::api::origin_from("8.8.8.8"),
        Json(proof),
    )
    .await;
    assert!(
        matches!(result, Err(ApiError(StatusCode::UNAUTHORIZED, _))),
        "a first-factor proof issued before reset minted a fresh session afterwards"
    );
}

#[tokio::test]
async fn credential_race_redeemed_mfa_cannot_mint_a_session_after_reset() {
    let (_tmp, state, id) = fixture("raced-mfa-redemption").await;
    let proof = pending_mfa(state.clone(), id, "raced-mfa-redemption", 0x68).await;
    let (started, resume) = install("mfa", "raced-mfa-redemption");
    let verifying_state = state.clone();
    let verification = tokio::spawn(async move {
        crate::api::totp_handler::verify(
            State(verifying_state),
            crate::api::origin_from("8.8.8.8"),
            Json(proof),
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    reset(state, id).await;
    resume.send(()).unwrap();
    assert!(
        matches!(
            verification.await.unwrap(),
            Err(ApiError(StatusCode::UNAUTHORIZED, _))
        ),
        "a challenge removed before reset must not escape credential revocation"
    );
}

#[tokio::test]
async fn credential_race_control_unchanged_mfa_credentials_issue_a_session() {
    let (_tmp, state, id) = fixture("mfa-control").await;
    let proof = pending_mfa(state.clone(), id, "mfa-control", 0x69).await;
    let response = crate::api::totp_handler::verify(
        State(state.clone()),
        crate::api::origin_from("8.8.8.8"),
        Json(proof),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let auth: sakka_auth::AuthResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        sakka_db::sessions::find_for_user(&state.pool, &auth.token)
            .await
            .unwrap(),
        Some(id)
    );
}

#[tokio::test]
async fn credential_race_login_cannot_use_role_policy_from_before_promotion() {
    let (_tmp, state, id) = fixture("raced-role").await;
    let (started, resume) = install("login", "raced-role");
    let login_state = state.clone();
    let logging_in = tokio::spawn(async move {
        login(
            State(login_state),
            crate::api::origin_from("8.8.8.8"),
            Json(LoginRequest {
                username: "raced-role".into(),
                password: "old-credential123".into(),
            }),
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::users::update_role(&state.pool, id, sakka_db::users::Role::Admin)
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert!(
        matches!(
            logging_in.await.unwrap(),
            Err(ApiError(StatusCode::UNAUTHORIZED, _))
        ),
        "a user-policy login must not mint an admin session after a concurrent promotion"
    );
}
