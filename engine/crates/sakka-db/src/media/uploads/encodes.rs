//! Keeps a video's finished encodes through an operation that leaves the
//! stored bytes as they are. Every claim gives its files a new version, which
//! ends the encodes made for the one before.

use super::Claim;
use crate::Db;
use anyhow::Result;
use sqlx::Transaction;

impl Claim {
    /// Keep the finished encodes of the claimed files, in the transaction that
    /// commits the operation. Only those of the version this claim ended are
    /// kept: older ones were made from other bytes.
    pub async fn keep_encodes(&self, tx: &mut Transaction<'_, Db>) -> Result<()> {
        for (filename, ended) in &self.ended_versions {
            crate::baitai_jobs::video_variants::carry_over_in(tx, filename, ended).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::baitai_jobs::video_variant;
    use crate::media::{MediaRow, uploads, versions};
    use crate::test_support::baitai_jobs::{enqueue, mark_done, mark_failed, start};

    async fn claim(pool: &crate::Pool, filename: &str) -> uploads::Claim {
        uploads::acquire(pool, &[filename.to_owned()], None, true, false, false)
            .await
            .unwrap()
            .unwrap()
    }

    async fn keep(pool: &crate::Pool, filename: &str) {
        let mut claim = claim(pool, filename).await;
        let mut tx = claim.transaction().await.unwrap();
        claim.keep_encodes(&mut tx).await.unwrap();
        claim.release(&mut tx, true).await.unwrap();
        tx.commit().await.unwrap();
        claim.committed();
    }

    async fn encode(pool: &crate::Pool, filename: &str) -> i64 {
        let params = Some(r#"{"av1":true}"#);
        let id = enqueue(pool, filename, None, "local", "video", 80, params)
            .await
            .unwrap();
        start(pool, id).await.unwrap();
        id
    }

    #[tokio::test]
    async fn only_finished_encodes_of_the_ended_version_are_kept() {
        let pool = crate::test_support::pool().await;
        for filename in ["done.mov", "older.mov", "running.mov", "failed.mov"] {
            let row = MediaRow {
                filename: filename.into(),
                content_type: "video/quicktime".into(),
                size: 1,
                sha256: format!("sha-{filename}"),
                uploaded_at: 1,
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            };
            crate::media::upsert(&pool, &row).await.unwrap();
            versions::ensure(&pool, filename).await.unwrap();
        }
        for filename in ["done.mov", "older.mov"] {
            let id = encode(&pool, filename).await;
            mark_done(&pool, id).await.unwrap();
            assert_eq!(video_variant(&pool, filename).await.unwrap(), Some(true));
        }
        let running = encode(&pool, "running.mov").await;
        let failed = encode(&pool, "failed.mov").await;
        mark_failed(&pool, failed, "encoder error", 1)
            .await
            .unwrap();

        // The encode was made for the version before the one the next claim
        // ends.
        claim(&pool, "older.mov").await.finish().await.unwrap();
        for filename in ["done.mov", "older.mov", "running.mov", "failed.mov"] {
            keep(&pool, filename).await;
        }
        // A job that was running reads the version it was queued for.
        let _ = mark_done(&pool, running).await;

        assert_eq!(video_variant(&pool, "done.mov").await.unwrap(), Some(true));
        for filename in ["older.mov", "running.mov", "failed.mov"] {
            assert_eq!(
                video_variant(&pool, filename).await.unwrap(),
                None,
                "{filename}"
            );
        }
        keep(&pool, "done.mov").await;
        assert_eq!(video_variant(&pool, "done.mov").await.unwrap(), Some(true));
    }
}
