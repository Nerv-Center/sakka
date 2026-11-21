//! Durable hashes of canceled encoding job capabilities.
//!
//! Only hashes reach storage; the bearer URL remains in the job queue. Expired
//! rows are removed on later revocations and cannot authorize an expired cap.

use anyhow::Result;

use crate::{Db, Pool};

pub async fn contains(pool: &Pool, token_hash: &str) -> Result<bool> {
    // EXISTS is Boolean on both databases. A bare `SELECT 1` is INT4 on
    // PostgreSQL, so decoding it as i64 failed for every revoked hash.
    Ok(sqlx::query_scalar(crate::sq(
        "SELECT EXISTS (SELECT 1 FROM media_cap_revocations WHERE token_hash=$1)",
    ))
    .bind(token_hash)
    .fetch_one(pool)
    .await?)
}

pub async fn insert_many(pool: &Pool, hashes: &[String], expires_at: i64) -> Result<()> {
    let mut tx = pool.begin().await?;
    insert_many_in(&mut tx, hashes, expires_at).await?;
    tx.commit().await?;
    Ok(())
}

/// Revoke job capabilities within the caller's authorization transaction.
pub async fn insert_many_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    hashes: &[String],
    expires_at: i64,
) -> Result<()> {
    sqlx::query(crate::sq(
        "DELETE FROM media_cap_revocations WHERE expires_at < $1",
    ))
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut **tx)
    .await?;
    for hash in hashes {
        sqlx::query(crate::sq(
            "INSERT INTO media_cap_revocations (token_hash, expires_at) VALUES ($1, $2) \
             ON CONFLICT (token_hash) DO UPDATE SET expires_at=excluded.expires_at",
        ))
        .bind(hash)
        .bind(expires_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn revoked_hashes_are_durable_and_idempotent() {
        let pool = crate::test_support::pool().await;
        let hash = "test-cap-hash".to_string();
        assert!(!super::contains(&pool, &hash).await.unwrap());
        super::insert_many(&pool, std::slice::from_ref(&hash), i64::MAX)
            .await
            .unwrap();
        super::insert_many(&pool, std::slice::from_ref(&hash), i64::MAX)
            .await
            .unwrap();
        assert!(super::contains(&pool, &hash).await.unwrap());
    }

    #[tokio::test]
    async fn transaction_rollback_does_not_revoke_capability() {
        let pool = crate::test_support::pool().await;
        let hash = "synthetic-rollback-capability".to_string();
        let mut tx = pool.begin().await.unwrap();
        super::insert_many_in(&mut tx, std::slice::from_ref(&hash), i64::MAX)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        assert!(!super::contains(&pool, &hash).await.unwrap());
    }
}
