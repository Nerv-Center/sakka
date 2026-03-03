// API token CRUD not yet wired to auth middleware; reserved for Phase 8 multi-user.
#![allow(dead_code)]

use anyhow::Result;
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ApiTokenRow {
    pub id:           i64,
    pub user_id:      i64,
    pub name:         String,
    pub token_hash:   String,
    pub created_at:   i64,
    pub last_used_at: Option<i64>,
    pub expires_at:   Option<i64>,
}

/// Insert a new API token. Returns the auto-assigned id.
/// `token_hash` must be hex(sha256(raw_token)) — never store raw tokens.
pub async fn create(
    pool:       &SqlitePool,
    user_id:    i64,
    name:       &str,
    token_hash: &str,
    expires_at: Option<i64>,
) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();

    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO api_tokens (user_id, name, token_hash, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .bind(token_hash)
    .bind(now)
    .bind(expires_at)
    .fetch_one(pool)
    .await?;

    Ok(id)
}

/// Find a valid (non-expired) token by its hash.
pub async fn find_by_hash(
    pool:       &SqlitePool,
    token_hash: &str,
) -> Result<Option<ApiTokenRow>> {
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query_as::<_, ApiTokenRow>(
        "SELECT * FROM api_tokens
         WHERE token_hash = ?
           AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

pub async fn list_for_user(pool: &SqlitePool, user_id: i64) -> Result<Vec<ApiTokenRow>> {
    let rows = sqlx::query_as::<_, ApiTokenRow>(
        "SELECT * FROM api_tokens WHERE user_id = ? ORDER BY created_at ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Update last_used_at to now. Called on each successful authenticated request.
pub async fn touch_last_used(pool: &SqlitePool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("UPDATE api_tokens SET last_used_at = ? WHERE id = ?")
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM api_tokens WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_expired(pool: &SqlitePool) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("DELETE FROM api_tokens WHERE expires_at IS NOT NULL AND expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_in_memory;

    async fn make_user(pool: &SqlitePool, username: &str) -> i64 {
        crate::db::users::create(pool, username, "$2b$hash", crate::db::users::Role::Author)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find_by_hash() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "alice").await;
        let id = create(&pool, uid, "CI token", "deadbeef", None).await.unwrap();
        assert!(id > 0);

        let tok = find_by_hash(&pool, "deadbeef").await.unwrap().expect("must find token");
        assert_eq!(tok.user_id, uid);
        assert_eq!(tok.name, "CI token");
        assert!(tok.last_used_at.is_none());
        assert!(tok.expires_at.is_none());
    }

    #[tokio::test]
    async fn test_expired_token_not_found() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "bob").await;
        let past = chrono::Utc::now().timestamp() - 1;
        create(&pool, uid, "old", "expiredhash", Some(past)).await.unwrap();
        assert!(find_by_hash(&pool, "expiredhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_non_expiring_token_always_valid() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "carol").await;
        create(&pool, uid, "forever", "foreverhash", None).await.unwrap();
        assert!(find_by_hash(&pool, "foreverhash").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_find_nonexistent_returns_none() {
        let pool = init_in_memory().await.unwrap();
        assert!(find_by_hash(&pool, "ghost").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_list_for_user_isolates_by_user() {
        let pool = init_in_memory().await.unwrap();
        let u1 = make_user(&pool, "u1").await;
        let u2 = make_user(&pool, "u2").await;
        create(&pool, u1, "tok1", "hash1", None).await.unwrap();
        create(&pool, u1, "tok2", "hash2", None).await.unwrap();
        create(&pool, u2, "tok3", "hash3", None).await.unwrap();

        let u1_tokens = list_for_user(&pool, u1).await.unwrap();
        assert_eq!(u1_tokens.len(), 2);
        assert!(u1_tokens.iter().all(|t| t.user_id == u1));

        let u2_tokens = list_for_user(&pool, u2).await.unwrap();
        assert_eq!(u2_tokens.len(), 1);
    }

    #[tokio::test]
    async fn test_touch_last_used() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "dave").await;
        let id = create(&pool, uid, "tok", "touchhash", None).await.unwrap();

        let before = chrono::Utc::now().timestamp();
        touch_last_used(&pool, id).await.unwrap();
        let after = chrono::Utc::now().timestamp();

        let tok = find_by_hash(&pool, "touchhash").await.unwrap().unwrap();
        let lu = tok.last_used_at.expect("last_used_at must be set");
        assert!(lu >= before && lu <= after);
    }

    #[tokio::test]
    async fn test_delete_removes_token() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "eve").await;
        let id = create(&pool, uid, "tok", "delhash", None).await.unwrap();
        delete(&pool, id).await.unwrap();
        assert!(find_by_hash(&pool, "delhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = init_in_memory().await.unwrap();
        delete(&pool, 999).await.unwrap();
    }

    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "frank").await;
        let past = chrono::Utc::now().timestamp() - 1;
        let future = chrono::Utc::now().timestamp() + 9999;
        create(&pool, uid, "expired", "exphash", Some(past)).await.unwrap();
        create(&pool, uid, "valid", "validhash", Some(future)).await.unwrap();
        create(&pool, uid, "forever", "forhash", None).await.unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(find_by_hash(&pool, "exphash").await.unwrap().is_none());
        assert!(find_by_hash(&pool, "validhash").await.unwrap().is_some());
        assert!(find_by_hash(&pool, "forhash").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_sql_injection_in_token_hash() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "grace").await;
        let injection = "'; DROP TABLE api_tokens; --";
        let id = create(&pool, uid, "tok", injection, None).await.unwrap();
        let tok = find_by_hash(&pool, injection).await.unwrap().expect("must survive injection");
        assert_eq!(tok.id, id);
        assert!(find_by_hash(&pool, "legit").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_unicode_in_name() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool, "heidi").await;
        let name = "CI 🦀 日本語";
        let id = create(&pool, uid, name, "unihash", None).await.unwrap();
        let toks = list_for_user(&pool, uid).await.unwrap();
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0].id, id);
        assert_eq!(toks[0].name, name);
    }
}
