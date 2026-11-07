//! The hub's API-key store. A key authenticates a client by ROLE:
//! `submit` (post jobs + read status), `worker` (claim + report), `admin`
//! (queue management). key_hash = hex(sha256(raw)); raw keys are shown once.

use anyhow::Result;

use super::Pool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ApiKey {
    pub id: i64,
    pub key_hash: String,
    pub role: String,
    pub label: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked: bool,
}

/// Insert a key. `key_hash` must be `hex(sha256(raw))`. Returns the new id.
pub async fn create(pool: &Pool, key_hash: &str, role: &str, label: &str) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(super::sq(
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
pub async fn find_by_hash(pool: &Pool, key_hash: &str) -> Result<Option<ApiKey>> {
    let row = sqlx::query_as::<_, ApiKey>(super::sq(
        "SELECT * FROM baitai_api_keys WHERE key_hash = $1 AND revoked = $2",
    ))
    .bind(key_hash)
    .bind(false)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Check current key authority after a request has finished reading its body.
pub async fn is_active(pool: &Pool, id: i64, role: &str) -> Result<bool> {
    let active = sqlx::query_scalar::<_, bool>(super::sq(
        "SELECT EXISTS(SELECT 1 FROM baitai_api_keys \
         WHERE id = $1 AND role = $2 AND revoked = 0)",
    ))
    .bind(id)
    .bind(role)
    .fetch_one(pool)
    .await?;
    Ok(active)
}

/// Bump `last_used_at` to now (called on each authenticated request).
pub async fn touch_last_used(pool: &Pool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(super::sq(
        "UPDATE baitai_api_keys SET last_used_at = $1 WHERE id = $2",
    ))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// The most-recent `last_used_at` across all non-revoked `worker`-role keys, or
/// `None` if no worker key has ever polled. A worker touches its key on every
/// claim/progress/complete, so a recent value means an encoder is connected —
/// the hub's "is a worker online?" signal, which the admin plane surfaces.
pub async fn latest_worker_used_at(pool: &Pool) -> Result<Option<i64>> {
    let ts = sqlx::query_scalar::<_, Option<i64>>(super::sq(
        "SELECT MAX(last_used_at) FROM baitai_api_keys WHERE role = $1 AND revoked = $2",
    ))
    .bind("worker")
    .bind(false)
    .fetch_one(pool)
    .await?;
    Ok(ts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_in_memory;

    #[tokio::test]
    async fn create_find_round_trip_and_revoke() {
        let pool = init_in_memory().await.unwrap();
        let id = create(&pool, "h-sub", "submit", "sakka").await.unwrap();
        assert!(id > 0);
        let k = find_by_hash(&pool, "h-sub").await.unwrap().expect("key");
        assert_eq!(k.role, "submit");
        assert!(!k.revoked);
        assert!(find_by_hash(&pool, "ghost").await.unwrap().is_none());

        sqlx::query(crate::db::sq(
            "UPDATE baitai_api_keys SET revoked = $1 WHERE id = $2",
        ))
        .bind(true)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            find_by_hash(&pool, "h-sub").await.unwrap().is_none(),
            "revoked keys are excluded"
        );
    }

    #[tokio::test]
    async fn touch_sets_last_used() {
        let pool = init_in_memory().await.unwrap();
        let id = create(&pool, "h-w", "worker", "w1").await.unwrap();
        let before = chrono::Utc::now().timestamp();
        touch_last_used(&pool, id).await.unwrap();
        let k = find_by_hash(&pool, "h-w").await.unwrap().unwrap();
        assert!(k.last_used_at.unwrap() >= before);
    }

    #[tokio::test]
    async fn latest_worker_used_at_tracks_worker_keys_only() {
        let pool = init_in_memory().await.unwrap();
        // No worker has polled yet → None.
        assert!(latest_worker_used_at(&pool).await.unwrap().is_none());

        // An admin key touching its key must NOT register as an encoder.
        let admin = create(&pool, "h-a", "admin", "a1").await.unwrap();
        touch_last_used(&pool, admin).await.unwrap();
        assert!(
            latest_worker_used_at(&pool).await.unwrap().is_none(),
            "only worker-role keys count toward encoder-online"
        );

        // A worker poll registers.
        let worker = create(&pool, "h-w", "worker", "w1").await.unwrap();
        let before = chrono::Utc::now().timestamp();
        touch_last_used(&pool, worker).await.unwrap();
        assert!(latest_worker_used_at(&pool).await.unwrap().unwrap() >= before);
    }
}
