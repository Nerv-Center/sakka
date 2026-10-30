//! Verified passkey enrollment held across presenting-session revocation.

use super::*;
use std::time::Duration;

async fn fixture(username: &str) -> (TempDir, Arc<AppState>, AuthUser, String) {
    let temporary = TempDir::new().unwrap();
    let state = make_state(temporary.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        username,
        "old-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let token = format!("synthetic-session-{username}");
    sakka_db::sessions::create(&state.pool, &token, user_id, 3600)
        .await
        .unwrap();
    let auth_user = AuthUser {
        id: user_id,
        username: username.into(),
        role: "user".into(),
    };
    (
        temporary,
        state,
        auth_user,
        crate::api::auth::sha256_hex(&token),
    )
}

#[tokio::test]
async fn held_verified_passkey_cannot_enroll_after_password_revokes_session() {
    let (_tmp, state, user, hash) = fixture("held-passkey-enrollment").await;
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("passkey-enrollment", &user.username);
    let held_state = state.clone();
    let held_user = user.clone();
    let enrollment = tokio::spawn(async move {
        insert_verified_passkey(
            &held_state,
            &held_user,
            &hash,
            "{}",
            "Synthetic key",
            "enroll01",
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(5), started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, user.id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert!(matches!(
        enrollment.await.unwrap(),
        Err(ApiError(StatusCode::UNAUTHORIZED, _))
    ));
    assert!(
        sakka_db::passkeys::list_for_user(&state.pool, user.id)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn current_presenting_session_can_enroll_verified_passkey() {
    let (_tmp, state, user, hash) = fixture("current-passkey-enrollment").await;
    let id = insert_verified_passkey(&state, &user, &hash, "{}", "Synthetic key", "enroll02")
        .await
        .unwrap();
    let rows = sakka_db::passkeys::list_for_user(&state.pool, user.id)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
}
