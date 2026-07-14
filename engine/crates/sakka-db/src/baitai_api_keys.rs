//! baitai's OWN API-key store, decoupled from Sakka's user-scoped `api_tokens`.
//! A key authenticates a CLIENT of baitai by ROLE, not by Sakka user:
//! `submit` (may POST jobs + read status) or `worker` (may claim + report).
//! When baitai extracts into its own service this table moves with it.

use anyhow::Result;

use super::Pool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BaitaiApiKey {
    pub id: i64,
    pub key_hash: String,
    pub role: String, // "submit" | "worker"
    pub label: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked: bool,
}

/// Insert a key. `key_hash` must be `hex(sha256(raw))` — never store raw keys.
/// Returns the new id.
pub async fn create(pool: &Pool, key_hash: &str, role: &str, label: &str) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_api_keys (key_hash, role, label, created_at) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    ))
    .bind(key_hash)
    .bind(role)
    .bind(label)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Find a non-revoked key by its hash.
pub async fn find_by_hash(pool: &Pool, key_hash: &str) -> Result<Option<BaitaiApiKey>> {
    let row = sqlx::query_as::<_, BaitaiApiKey>(crate::sq(
        "SELECT * FROM baitai_api_keys WHERE key_hash = $1 AND revoked = $2",
    ))
    .bind(key_hash)
    .bind(false)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Bump `last_used_at` to now (called on each authenticated request).
pub async fn touch_last_used(pool: &Pool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq("UPDATE baitai_api_keys SET last_used_at = $1 WHERE id = $2"))
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    #[tokio::test]
    async fn create_find_round_trip_and_role_preserved() {
        let pool = init_in_memory().await.unwrap();
        let id = create(&pool, "hash-abc", "submit", "sakka").await.unwrap();
        assert!(id > 0);
        let k = find_by_hash(&pool, "hash-abc").await.unwrap().expect("key");
        assert_eq!(k.role, "submit");
        assert_eq!(k.label, "sakka");
        assert!(!k.revoked);
        assert!(k.last_used_at.is_none());
    }

    #[tokio::test]
    async fn find_excludes_revoked_and_unknown() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "live", "worker", "w1").await.unwrap();
        assert!(find_by_hash(&pool, "live").await.unwrap().is_some());
        assert!(find_by_hash(&pool, "ghost").await.unwrap().is_none());
        // Revoke and confirm it disappears from lookups.
        sqlx::query(crate::sq("UPDATE baitai_api_keys SET revoked = $1 WHERE key_hash = $2"))
            .bind(true)
            .bind("live")
            .execute(&pool)
            .await
            .unwrap();
        assert!(find_by_hash(&pool, "live").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn touch_sets_last_used() {
        let pool = init_in_memory().await.unwrap();
        let id = create(&pool, "th", "worker", "w").await.unwrap();
        let before = chrono::Utc::now().timestamp();
        touch_last_used(&pool, id).await.unwrap();
        let k = find_by_hash(&pool, "th").await.unwrap().unwrap();
        assert!(k.last_used_at.unwrap() >= before);
    }
}
