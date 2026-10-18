//! Exercise logout when session deletion fails in the real database.

use super::*;

#[tokio::test]
async fn logout_does_not_claim_success_when_session_deletion_fails() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let uid = sakka_db::users::create(&pool, "logout-owner", "unused", sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::sessions::create(&pool, "still-valid", uid, 3600)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);
    let token_hash = sha256_hex("still-valid");
    state
        .session_cache
        .insert(
            token_hash.clone(),
            AuthUser {
                id: uid,
                username: "logout-owner".into(),
                role: "user".into(),
            },
        )
        .await;
    sakka_db::test_support::reject_write(&pool, "sessions", "DELETE").await;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        HeaderValue::from_static("sakka_session=still-valid"),
    );
    let response = logout(State(state.clone()), headers).await.into_response();
    assert!(
        sakka_db::sessions::find_for_user(&pool, "still-valid")
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        response.status(),
        StatusCode::INTERNAL_SERVER_ERROR,
        "logout returned success while its database session remains valid"
    );
    assert!(
        !response.headers().contains_key(header::SET_COOKIE),
        "a failed logout must retain the browser token for retry"
    );
    assert!(state.session_cache.get(&token_hash).await.is_none());
    let audit = sakka_db::audit::list(&pool, 100, 0).await.unwrap();
    assert!(
        !audit
            .iter()
            .any(|row| row.action == sakka_db::audit::actions::USER_LOGOUT)
    );
}
