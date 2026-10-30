//! baitai's OWN API-key store, decoupled from Sakka's user-scoped `api_tokens`.
//! A key authenticates a CLIENT of baitai by ROLE, not by Sakka user:
//! `submit` (may POST jobs + read status) or `worker` (may claim + report).
//! When baitai extracts into its own service this table moves with it.

use anyhow::Result;

use super::Pool;

/// Result of locking a submit key for job acceptance.
pub enum BeginSubmitWrite {
    Granted(SubmitWrite),
    Revoked,
}

/// Submit-key authority held through local insertion or remote acceptance.
pub struct SubmitWrite {
    tx: crate::WriteTransaction,
}

/// Recheck the exact key under a write transaction. A concurrent revocation
/// either commits first and denies this writer, or waits for its commit.
pub async fn begin_submit_write(
    pool: &Pool,
    key_id: i64,
    key_hash: &str,
) -> Result<BeginSubmitWrite> {
    let mut tx = crate::begin_write(pool).await?;
    let current: Option<i64> = sqlx::query_scalar(crate::sq(
        "UPDATE baitai_api_keys SET id=id \
         WHERE id=$1 AND key_hash=$2 AND role='submit' AND revoked=FALSE \
         RETURNING id",
    ))
    .bind(key_id)
    .bind(key_hash)
    .fetch_optional(&mut **tx)
    .await?;
    if current.is_none() {
        return Ok(BeginSubmitWrite::Revoked);
    }
    Ok(BeginSubmitWrite::Granted(SubmitWrite { tx }))
}

impl SubmitWrite {
    /// Insert a job in the same transaction that holds the key's row lock.
    #[allow(clippy::too_many_arguments)]
    pub async fn enqueue_job(
        &mut self,
        media_filename: &str,
        space: Option<&str>,
        backend: &str,
        kind: &str,
        quality: i64,
        params_json: Option<&str>,
        created_by: Option<i64>,
        created_by_key: Option<i64>,
        download_url: Option<&str>,
        outputs_json: Option<&str>,
    ) -> Result<i64> {
        crate::baitai_jobs::enqueue_with_refs_in(
            &mut self.tx,
            media_filename,
            space,
            backend,
            kind,
            quality,
            params_json,
            created_by,
            created_by_key,
            download_url,
            outputs_json,
        )
        .await
    }

    /// Publish the accepted job and release the key row lock.
    pub async fn commit(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }
}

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
    sqlx::query(crate::sq(
        "UPDATE baitai_api_keys SET last_used_at = $1 WHERE id = $2",
    ))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    #[tokio::test]
    async fn create_find_round_trip_and_role_preserved() {
        let pool = test_database().await;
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
        let pool = test_database().await;
        create(&pool, "live", "worker", "w1").await.unwrap();
        assert!(find_by_hash(&pool, "live").await.unwrap().is_some());
        assert!(find_by_hash(&pool, "ghost").await.unwrap().is_none());
        // Revoke and confirm it disappears from lookups.
        sqlx::query(crate::sq(
            "UPDATE baitai_api_keys SET revoked = $1 WHERE key_hash = $2",
        ))
        .bind(true)
        .bind("live")
        .execute(&pool)
        .await
        .unwrap();
        assert!(find_by_hash(&pool, "live").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn touch_sets_last_used() {
        let pool = test_database().await;
        let id = create(&pool, "th", "worker", "w").await.unwrap();
        let before = chrono::Utc::now().timestamp();
        touch_last_used(&pool, id).await.unwrap();
        let k = find_by_hash(&pool, "th").await.unwrap().unwrap();
        assert!(k.last_used_at.unwrap() >= before);
    }

    #[tokio::test]
    async fn submit_writer_requires_the_current_submit_key() {
        let pool = test_database().await;
        let submit_id = create(&pool, "submit-hash", "submit", "submitter")
            .await
            .unwrap();
        let worker_id = create(&pool, "worker-hash", "worker", "worker")
            .await
            .unwrap();
        assert!(matches!(
            begin_submit_write(&pool, submit_id, "wrong-hash")
                .await
                .unwrap(),
            BeginSubmitWrite::Revoked
        ));
        assert!(matches!(
            begin_submit_write(&pool, worker_id, "worker-hash")
                .await
                .unwrap(),
            BeginSubmitWrite::Revoked
        ));

        let BeginSubmitWrite::Granted(mut writer) =
            begin_submit_write(&pool, submit_id, "submit-hash")
                .await
                .unwrap()
        else {
            panic!("current submit key was rejected");
        };
        let job_id = writer
            .enqueue_job(
                "synthetic.png",
                None,
                "local",
                "avif",
                80,
                None,
                None,
                Some(submit_id),
                None,
                None,
            )
            .await
            .unwrap();
        writer.commit().await.unwrap();
        assert!(
            crate::baitai_jobs::get(&pool, job_id)
                .await
                .unwrap()
                .is_some()
        );

        sqlx::query(crate::sq(
            "UPDATE baitai_api_keys SET revoked=TRUE WHERE id=$1",
        ))
        .bind(submit_id)
        .execute(&pool)
        .await
        .unwrap();
        assert!(matches!(
            begin_submit_write(&pool, submit_id, "submit-hash")
                .await
                .unwrap(),
            BeginSubmitWrite::Revoked
        ));
    }
}
