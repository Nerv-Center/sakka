//! Check database session expiration independently of the cache's freshness TTL.

use super::*;

#[tokio::test]
async fn cached_session_cannot_outlive_its_database_expiration() {
    let pool = sakka_db::test_support::pool().await;
    let uid = sakka_db::users::create(&pool, "expiry-user", "unused", sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::sessions::create(&pool, "near-expiry", uid, 60)
        .await
        .unwrap();
    let session = sakka_db::admission::current(
        &pool,
        sakka_db::admission::Presented::Session("near-expiry"),
    )
    .await
    .unwrap()
    .unwrap();
    let expires_at = session.expires_at.unwrap();
    let cache = SessionCache::new();
    let (_, generation) = cache.get_with_generation("near-expiry").await;
    assert!(
        cache
            .insert_session_if_current(
                "near-expiry".into(),
                crate::api::auth::AuthUser {
                    id: uid,
                    username: "expiry-user".into(),
                    role: "user".into(),
                },
                generation,
                expires_at
            )
            .await
    );
    assert!(
        cache
            .get_with_generation_at("near-expiry", expires_at - 1)
            .await
            .0
            .is_some()
    );
    assert!(
        cache
            .get_with_generation_at("near-expiry", expires_at)
            .await
            .0
            .is_none(),
        "cache freshness TTL extended the database session lifetime"
    );
}

#[tokio::test]
async fn session_expired_during_identity_lookup_is_not_inserted() {
    let cache = SessionCache::new();
    let (_, generation) = cache.get_with_generation("expired-before-insert").await;
    assert!(
        !cache
            .insert_session_if_current(
                "expired-before-insert".into(),
                crate::api::auth::AuthUser {
                    id: 1,
                    username: "expired".into(),
                    role: "admin".into(),
                },
                generation,
                sakka_content::dates::now_seconds() - 1,
            )
            .await
    );
    assert!(cache.get("expired-before-insert").await.is_none());
}
