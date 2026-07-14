use anyhow::Result;
use sakka_auth::sha256_hex;
use super::Pool;

/// Create a session for `user_id` that expires in `ttl_secs` seconds.
/// Only the sha256 hash of `token` is stored — never the raw token.
pub async fn create(
    pool:     &Pool,
    token:    &str,
    user_id:  i64,
    ttl_secs: i64,
) -> Result<()> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + ttl_secs;

    sqlx::query(
        crate::sq("INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES ($1, $2, $3, $4)"),
    )
    .bind(&hash)
    .bind(now)
    .bind(expires_at)
    .bind(user_id)
    .execute(pool)
    .await?;

    Ok(())
}

/// Return the user_id for a valid, non-expired, user-bound session.
/// Returns None if the token is invalid, expired, or not tied to a user.
pub async fn find_for_user(pool: &Pool, token: &str) -> Result<Option<i64>> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();

    let row: Option<(i64,)> = sqlx::query_as(
        crate::sq("SELECT user_id FROM sessions
         WHERE token = $1 AND expires_at > $2 AND user_id IS NOT NULL"),
    )
    .bind(&hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(uid,)| uid))
}

/// Delete a specific session by raw token (for logout).
pub async fn delete(pool: &Pool, token: &str) -> Result<()> {
    let hash = sha256_hex(token);
    sqlx::query(crate::sq("DELETE FROM sessions WHERE token = $1"))
        .bind(&hash)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete ALL sessions for a specific user (password change, account lockout).
pub async fn delete_for_user(pool: &Pool, user_id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq("DELETE FROM sessions WHERE expires_at <= $1"))
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "testuser", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "tok-abc", uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, "tok-abc").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_find_nonexistent() {
        let pool = init_in_memory().await.unwrap();
        assert!(find_for_user(&pool, "ghost-token").await.unwrap().is_none());
    }

    /// A session with a TTL of -1 second was expired at creation time.
    #[tokio::test]
    async fn test_expired_session_not_found() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "old-token", uid, -1).await.unwrap();
        assert!(
            find_for_user(&pool, "old-token").await.unwrap().is_none(),
            "expired token must not be accepted"
        );
    }

    /// delete_expired must remove only expired sessions, leaving valid ones intact.
    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "valid-tok", uid, 3600).await.unwrap();
        create(&pool, "expired-tok", uid, -1).await.unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(find_for_user(&pool, "valid-tok").await.unwrap().is_some(), "valid session must survive cleanup");
        assert!(find_for_user(&pool, "expired-tok").await.unwrap().is_none(), "expired session must be removed");
    }

    /// Multiple sessions must be independent — one does not leak into another.
    #[tokio::test]
    async fn test_multiple_sessions_are_independent() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "alice", uid, 3600).await.unwrap();
        create(&pool, "bob", uid, 3600).await.unwrap();

        assert!(find_for_user(&pool, "alice").await.unwrap().is_some());
        assert!(find_for_user(&pool, "bob").await.unwrap().is_some());
        assert!(find_for_user(&pool, "charlie").await.unwrap().is_none());
    }

    /// SQL metacharacters in the token value must be handled by sha256 hashing.
    #[tokio::test]
    async fn test_sql_injection_in_token() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        let injection = "'; DROP TABLE sessions; --";

        create(&pool, injection, uid, 3600).await.unwrap();

        // Table must still exist and the injected token must be a valid session.
        assert!(
            find_for_user(&pool, injection).await.unwrap().is_some(),
            "table must survive injection attempt"
        );
        // A legitimately different token must not match.
        assert!(find_for_user(&pool, "legit-token").await.unwrap().is_none());
    }

    /// Unicode in token values must round-trip correctly through sha256.
    #[tokio::test]
    async fn test_unicode_token() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        let token = "tok-🦀-日本語-العربية";
        create(&pool, token, uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, token).await.unwrap().is_some());
        assert!(find_for_user(&pool, "tok-🦀").await.unwrap().is_none(), "partial match must not succeed");
    }

    /// find_for_user returns the user_id for a valid session.
    #[tokio::test]
    async fn test_find_for_user_returns_user_id() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "user-token", uid, 3600).await.unwrap();

        let found = find_for_user(&pool, "user-token").await.unwrap();
        assert_eq!(found, Some(uid));
    }

    /// find_for_user returns None for an expired session.
    #[tokio::test]
    async fn test_find_for_user_expired() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "expired", uid, -1).await.unwrap();
        assert!(find_for_user(&pool, "expired").await.unwrap().is_none());
    }

    /// find_for_user returns None for a nonexistent token.
    #[tokio::test]
    async fn test_find_for_user_nonexistent() {
        let pool = init_in_memory().await.unwrap();
        assert!(find_for_user(&pool, "ghost").await.unwrap().is_none());
    }

    /// delete removes the session; subsequent find returns None.
    #[tokio::test]
    async fn test_delete_removes_session() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "del-token", uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, "del-token").await.unwrap().is_some());

        delete(&pool, "del-token").await.unwrap();
        assert!(find_for_user(&pool, "del-token").await.unwrap().is_none());
    }

    /// delete on a nonexistent token must not error.
    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = init_in_memory().await.unwrap();
        delete(&pool, "ghost").await.unwrap();
    }

    /// Two tokens that look similar must map to different hashes.
    #[tokio::test]
    async fn test_distinct_tokens_are_independent() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "token-A", uid, 3600).await.unwrap();
        create(&pool, "token-B", uid, 3600).await.unwrap();

        assert!(find_for_user(&pool, "token-A").await.unwrap().is_some());
        assert!(find_for_user(&pool, "token-B").await.unwrap().is_some());
        // Neither "token-" nor "token" should match
        assert!(find_for_user(&pool, "token-").await.unwrap().is_none());
        assert!(find_for_user(&pool, "token").await.unwrap().is_none());
    }

    /// delete_for_user removes ALL sessions for that user.
    #[tokio::test]
    async fn test_delete_for_user_removes_all_sessions() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "sess-1", uid, 3600).await.unwrap();
        create(&pool, "sess-2", uid, 3600).await.unwrap();
        create(&pool, "sess-3", uid, 3600).await.unwrap();

        delete_for_user(&pool, uid).await.unwrap();

        assert!(find_for_user(&pool, "sess-1").await.unwrap().is_none());
        assert!(find_for_user(&pool, "sess-2").await.unwrap().is_none());
        assert!(find_for_user(&pool, "sess-3").await.unwrap().is_none());
    }

    /// Deleting a user must cascade-delete their sessions (ON DELETE CASCADE).
    #[tokio::test]
    async fn test_cascade_delete_removes_sessions() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "cascade-tok", uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, "cascade-tok").await.unwrap().is_some());

        // Delete the user
        crate::users::delete(&pool, uid).await.unwrap();

        // Session must be gone due to ON DELETE CASCADE
        assert!(
            find_for_user(&pool, "cascade-tok").await.unwrap().is_none(),
            "session must be cascade-deleted when user is removed"
        );
    }

    /// PRAGMA foreign_keys must be ON — inserting a session with a
    /// nonexistent user_id must fail with an FK violation.
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_foreign_key_enforcement() {
        let pool = init_in_memory().await.unwrap();

        // Verify FK pragma is active
        let fk_on: (i64,) = sqlx::query_as("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(fk_on.0, 1, "PRAGMA foreign_keys must be ON");

        // Insert a session referencing a nonexistent user
        let result = create(&pool, "fk-test-token", 99999, 3600).await;
        assert!(result.is_err(), "FK violation must prevent inserting session for nonexistent user");
    }
}
