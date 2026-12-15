//! Revocation must finish even after its HTTP request is cancelled.

use super::*;
use crate::api::{auth::AuthUser, users_handler};
use axum::{
    Extension,
    extract::{Path, State},
    http::{HeaderMap, header},
};

#[tokio::test]
async fn cancelled_user_deletion_still_revokes_cached_sessions() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(test_app_state(tmp.path(), pool.clone()).await);
    let operator = sakka_db::users::create(&pool, "operator", "test", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let target = sakka_db::users::create(&pool, "target", "test", sakka_db::users::Role::User)
        .await
        .unwrap();
    let operator_session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &operator_session, operator, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("sakka_session={operator_session}").parse().unwrap(),
    );
    state
        .session_cache
        .insert(
            "target-token".into(),
            AuthUser {
                id: target,
                username: "target".into(),
                role: "user".into(),
            },
        )
        .await;

    // Make the cache update wait after the real SQL deletion has committed.
    let cache_reader = state.session_cache.hold_for_test().await;
    let deleting_state = state.clone();
    let deletion = tokio::spawn(async move {
        users_handler::delete(
            State(deleting_state),
            Extension(AuthUser {
                id: operator,
                username: "operator".into(),
                role: "admin".into(),
            }),
            Path(target),
            headers,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while sakka_db::users::find_by_id(&pool, target)
            .await
            .unwrap()
            .is_some()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    deletion.abort();
    let _ = deletion.await;
    drop(cache_reader);

    let revoked = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while state.session_cache.get("target-token").await.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(
        revoked.is_ok(),
        "request cancellation must not leave a deleted account cached"
    );
}
