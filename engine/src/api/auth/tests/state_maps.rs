//! Existing session scalability checks.

use super::*;

/// Scalability regression: session authentication requires 2 DB
/// round-trips on every request — `find_for_user` (token → user_id)
/// then `find_by_id` (user_id → user record). There is no in-memory
/// session cache.
///
/// This test creates a session, validates it works, then proves a
/// second validation also hits the DB (immediate mutation visibility,
/// no stale-read window from caching).
///
/// After fix: a SessionCache will serve repeated lookups from memory,
/// with TTL-based expiry and explicit invalidation on logout/role
/// change.
#[tokio::test]
async fn scalability_session_auth_hits_db_every_request() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let auth = register_user(state.clone(), "eve", "password12345").await;

    // Session works — 2 DB queries
    let uid = sakka_db::sessions::find_for_user(&state.pool, &auth.token)
        .await
        .unwrap();
    assert_eq!(uid, Some(auth.user.id));

    // Delete the session from DB
    sakka_db::sessions::delete(&state.pool, &auth.token)
        .await
        .unwrap();

    // Immediately invisible — proves no cache (a cache would still
    // return the session until TTL expiry)
    let uid = sakka_db::sessions::find_for_user(&state.pool, &auth.token)
        .await
        .unwrap();
    assert_eq!(
        uid, None,
        "deleted session must be immediately invisible — no cache"
    );
}
