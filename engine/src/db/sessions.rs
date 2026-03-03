// Session API not yet wired to auth; reserved for Phase 8 multi-user.
#![allow(dead_code)]

use anyhow::Result;
use sqlx::SqlitePool;

pub async fn create(pool: &SqlitePool, token: &str, ttl_secs: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + ttl_secs;

    sqlx::query(
        "INSERT INTO sessions (token, created_at, expires_at) VALUES (?, ?, ?)",
    )
    .bind(token)
    .bind(now)
    .bind(expires_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn find(pool: &SqlitePool, token: &str) -> Result<bool> {
    let now = chrono::Utc::now().timestamp();

    let row: Option<(String,)> = sqlx::query_as(
        "SELECT token FROM sessions WHERE token = ? AND expires_at > ?",
    )
    .bind(token)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row.is_some())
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

    #[tokio::test]
    async fn test_create_and_find() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "tok-abc", 3600).await.unwrap();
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
        create(&pool, "old-token", -1).await.unwrap();
        assert!(
            !find(&pool, "old-token").await.unwrap(),
            "expired token must not be accepted"
        );
    }

    /// delete_expired must remove only expired sessions, leaving valid ones intact.
    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "valid-tok", 3600).await.unwrap();
        create(&pool, "expired-tok", -1).await.unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(find(&pool, "valid-tok").await.unwrap(), "valid session must survive cleanup");
        assert!(!find(&pool, "expired-tok").await.unwrap(), "expired session must be removed");
    }

    /// Multiple sessions must be independent — one does not leak into another.
    #[tokio::test]
    async fn test_multiple_sessions_are_independent() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "alice", 3600).await.unwrap();
        create(&pool, "bob", 3600).await.unwrap();

        assert!(find(&pool, "alice").await.unwrap());
        assert!(find(&pool, "bob").await.unwrap());
        assert!(!find(&pool, "charlie").await.unwrap());
    }

    /// SQL metacharacters in the token value must be stored and matched exactly.
    /// Verifies parameterized queries prevent injection through token input.
    #[tokio::test]
    async fn test_sql_injection_in_token() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE sessions; --";

        create(&pool, injection, 3600).await.unwrap();

        // Table must still exist and the injected token must be a valid session.
        assert!(
            find(&pool, injection).await.unwrap(),
            "table must survive injection attempt"
        );
        // A legitimately different token must not match.
        assert!(!find(&pool, "legit-token").await.unwrap());
    }

    /// Unicode in token values must round-trip correctly.
    #[tokio::test]
    async fn test_unicode_token() {
        let pool = init_in_memory().await.unwrap();
        let token = "tok-🦀-日本語-العربية";
        create(&pool, token, 3600).await.unwrap();
        assert!(find(&pool, token).await.unwrap());
        assert!(!find(&pool, "tok-🦀").await.unwrap(), "partial match must not succeed");
    }
}
