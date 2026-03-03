use anyhow::Result;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

/// Compute hex-encoded SHA-256 of the raw token.
/// The DB never stores raw tokens — only their hashes.
fn sha256_hex(input: &str) -> String {
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Create a session for `user_id` that expires in `ttl_secs` seconds.
/// Only the sha256 hash of `token` is stored — never the raw token.
pub async fn create(
    pool:     &SqlitePool,
    token:    &str,
    user_id:  i64,
    ttl_secs: i64,
) -> Result<()> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + ttl_secs;

    sqlx::query(
        "INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES (?, ?, ?, ?)",
    )
    .bind(&hash)
    .bind(now)
    .bind(expires_at)
    .bind(user_id)
    .execute(pool)
    .await?;

    Ok(())
}

/// Return true if the session is valid (not expired), regardless of user.
/// Used for backwards-compat checks; prefer `find_for_user` for auth flows.
pub async fn find(pool: &SqlitePool, token: &str) -> Result<bool> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();

    let row: Option<(String,)> = sqlx::query_as(
        "SELECT token FROM sessions WHERE token = ? AND expires_at > ?",
    )
    .bind(&hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row.is_some())
}

/// Return the user_id for a valid, non-expired, user-bound session.
/// Returns None if the token is invalid, expired, or not tied to a user.
pub async fn find_for_user(pool: &SqlitePool, token: &str) -> Result<Option<i64>> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();

    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT user_id FROM sessions
         WHERE token = ? AND expires_at > ? AND user_id IS NOT NULL",
    )
    .bind(&hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(uid,)| uid))
}

/// Delete a specific session by raw token (for logout).
pub async fn delete(pool: &SqlitePool, token: &str) -> Result<()> {
    let hash = sha256_hex(token);
    sqlx::query("DELETE FROM sessions WHERE token = ?")
        .bind(&hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_expired(pool: &SqlitePool) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_in_memory;

    async fn make_user(pool: &SqlitePool) -> i64 {
        crate::db::users::create(pool, "testuser", "$2b$hash", crate::db::users::Role::Author)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "tok-abc", uid, 3600).await.unwrap();
        assert!(find(&pool, "tok-abc").await.unwrap());
    }

    #[tokio::test]
    async fn test_find_nonexistent() {
        let pool = init_in_memory().await.unwrap();
        assert!(!find(&pool, "ghost-token").await.unwrap());
    }

    /// A session with a TTL of -1 second was expired at creation time.
    #[tokio::test]
    async fn test_expired_session_not_found() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "old-token", uid, -1).await.unwrap();
        assert!(
            !find(&pool, "old-token").await.unwrap(),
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

        assert!(find(&pool, "valid-tok").await.unwrap(), "valid session must survive cleanup");
        assert!(!find(&pool, "expired-tok").await.unwrap(), "expired session must be removed");
    }

    /// Multiple sessions must be independent — one does not leak into another.
    #[tokio::test]
    async fn test_multiple_sessions_are_independent() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "alice", uid, 3600).await.unwrap();
        create(&pool, "bob", uid, 3600).await.unwrap();

        assert!(find(&pool, "alice").await.unwrap());
        assert!(find(&pool, "bob").await.unwrap());
        assert!(!find(&pool, "charlie").await.unwrap());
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
            find(&pool, injection).await.unwrap(),
            "table must survive injection attempt"
        );
        // A legitimately different token must not match.
        assert!(!find(&pool, "legit-token").await.unwrap());
    }

    /// Unicode in token values must round-trip correctly through sha256.
    #[tokio::test]
    async fn test_unicode_token() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        let token = "tok-🦀-日本語-العربية";
        create(&pool, token, uid, 3600).await.unwrap();
        assert!(find(&pool, token).await.unwrap());
        assert!(!find(&pool, "tok-🦀").await.unwrap(), "partial match must not succeed");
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

    /// delete removes the session; subsequent find returns false.
    #[tokio::test]
    async fn test_delete_removes_session() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "del-token", uid, 3600).await.unwrap();
        assert!(find(&pool, "del-token").await.unwrap());

        delete(&pool, "del-token").await.unwrap();
        assert!(!find(&pool, "del-token").await.unwrap());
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

        assert!(find(&pool, "token-A").await.unwrap());
        assert!(find(&pool, "token-B").await.unwrap());
        // Neither "token-" nor "token" should match
        assert!(!find(&pool, "token-").await.unwrap());
        assert!(!find(&pool, "token").await.unwrap());
    }
}
