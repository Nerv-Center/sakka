//! Held passkey login requests across policy and credential revocation.

use super::*;

async fn fixture(username: &str) -> (TempDir, Arc<AppState>, sakka_db::users::UserRow, i64) {
    let temporary = TempDir::new().unwrap();
    let state = make_state(temporary.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        username,
        "synthetic-passkey-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let user = sakka_db::users::find_by_id(&state.pool, user_id)
        .await
        .unwrap()
        .unwrap();
    let row_id =
        sakka_db::passkeys::insert(&state.pool, user_id, "{}", "Synthetic key", "aabbccdd")
            .await
            .unwrap();
    (temporary, state, user, row_id)
}

async fn session_count(state: &AppState, user_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn held_verified_passkey_cannot_issue_session_after_wan_deny() {
    let (_tmp, state, user, _key) = fixture("held-passkey-deny").await;
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("passkey-session", &user.username);
    let held_state = state.clone();
    let held_user = user.clone();
    let request = tokio::spawn(async move {
        finish_verified_passkey_login(
            &held_state,
            &held_user,
            "aabbccdd",
            crate::api::origin_from("203.0.113.71").0,
            0,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    assert!(matches!(
        request.await.unwrap(),
        Err(ApiError(StatusCode::FORBIDDEN, _))
    ));
    assert_eq!(session_count(&state, user.id).await, 0);
}

#[tokio::test]
async fn held_verified_passkey_cannot_issue_session_after_key_deletion() {
    let (_tmp, state, user, key_id) = fixture("held-passkey-delete").await;
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("passkey-session", &user.username);
    let held_state = state.clone();
    let held_user = user.clone();
    let request = tokio::spawn(async move {
        finish_verified_passkey_login(
            &held_state,
            &held_user,
            "aabbccdd",
            crate::api::origin_from("127.0.0.1").0,
            0,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    assert!(
        sakka_db::passkeys::delete(&state.pool, key_id, user.id)
            .await
            .unwrap()
    );
    resume.send(()).unwrap();
    assert!(matches!(
        request.await.unwrap(),
        Err(ApiError(StatusCode::UNAUTHORIZED, _))
    ));
    assert_eq!(session_count(&state, user.id).await, 0);
}
