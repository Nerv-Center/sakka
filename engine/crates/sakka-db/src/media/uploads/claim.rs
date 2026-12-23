//! The claim on one or more filenames held by a storage operation, and how it
//! ends. A claim dropped before it ended records its outcome as unknown unless
//! the operation confirmed that no storage request is open.

use crate::{Db, Pool, WriteTransaction};
use anyhow::{Context, Result, ensure};
use sqlx::Transaction;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

pub(super) fn active_tokens() -> &'static Mutex<HashSet<String>> {
    static ACTIVE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(super) fn locally_active(token: &str) -> bool {
    active_tokens()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .contains(token)
}

/// Storage operation holding one or more canonical filename claims.
pub struct Claim {
    pub(super) pool: Pool,
    pub(super) token: String,
    pub(super) names: Vec<String>,
    /// The claimed names that had a version, each with the one the claim ended.
    pub(super) ended_versions: Vec<(String, String)>,
    /// The claimed names with an earlier claim on record.
    pub(super) retained: Vec<String>,
    /// The claimed names that no earlier claim had left blocked.
    pub(super) open_before: Vec<String>,
    /// Whether a copy of the files may be left that is not on record yet.
    pub(super) replica_on_drop: bool,
    pub(super) armed: bool,
    pub(super) unknown_on_drop: bool,
}

impl Claim {
    /// A storage request may commit remotely even if its future disappears.
    pub fn storage_started(&mut self) {
        self.unknown_on_drop = true;
    }

    /// No storage request remains in flight or has an ambiguous outcome. A
    /// claim dropped from here on leaves its names as they were before it,
    /// except that finished encodes are not kept.
    pub fn storage_confirmed(&mut self) {
        self.unknown_on_drop = false;
    }

    /// Whether this operation inherited an uncertain filename authority.
    pub fn retained(&self) -> bool {
        !self.retained.is_empty()
    }

    /// Whether files from an earlier use of `name`, one of the claimed names,
    /// may still be stored or arrive under it.
    pub fn name_retained(&self, name: &str) -> bool {
        self.retained.iter().any(|retained| retained == name)
    }

    /// Lock and verify every claim before changing application metadata.
    /// Waits in the write queue with other claim operations; see `begin_write`.
    pub async fn transaction(&self) -> Result<WriteTransaction> {
        let mut tx = crate::begin_write(&self.pool).await?;
        self.verify(&mut tx).await?;
        Ok(tx)
    }

    /// Like [`Self::transaction`], for metadata changes that write an audit
    /// row naming `actor`. Returns the id the row names, `None` when that
    /// account was deleted after the claim was taken: the claim still
    /// finishes the work it authorized. See [`crate::audit::lock_actor`].
    pub async fn transaction_naming(
        &self,
        actor: Option<i64>,
    ) -> Result<(WriteTransaction, Option<i64>)> {
        let mut tx = crate::begin_write(&self.pool).await?;
        let actor = crate::audit::lock_actor(&mut tx, actor).await?;
        self.verify(&mut tx).await?;
        Ok((tx, actor))
    }

    /// Verify this claim in a caller's batch metadata transaction.
    pub async fn verify(&self, tx: &mut Transaction<'_, Db>) -> Result<()> {
        for name in &self.names {
            let result = sqlx::query(crate::sq(
                "UPDATE media_uploads SET token = token WHERE filename = $1 AND token = $2",
            ))
            .bind(name)
            .bind(&self.token)
            .execute(&mut **tx)
            .await
            .context("verifying media operation token")?;
            ensure!(
                result.rows_affected() == 1,
                "media operation was superseded"
            );
        }
        Ok(())
    }

    /// Preserve authority over a source replica left by a confirmed copy.
    /// The current verified row keeps its visibility; later name reuse does not.
    pub async fn retain_replica(&self, tx: &mut Transaction<'_, Db>) -> Result<()> {
        for name in &self.names {
            let result = sqlx::query(crate::sq(
                "UPDATE media_uploads SET retain_authority = TRUE WHERE filename = $1 AND token = $2",
            ))
            .bind(name)
            .bind(&self.token)
            .execute(&mut **tx)
            .await?;
            ensure!(
                result.rows_affected() == 1,
                "media operation was superseded"
            );
        }
        Ok(())
    }

    /// [`Self::retain_replica`] in a transaction of its own, for a copy found
    /// or left behind outside a metadata change. The file in use is not in
    /// doubt, so when this fails, dropping the claim records the copy and
    /// leaves the file readable.
    pub async fn record_replica(&mut self) -> Result<()> {
        self.replica_on_drop = true;
        self.storage_confirmed();
        let mut tx = self.transaction().await?;
        self.retain_replica(&mut tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Release confirmed work, preserving any previously uncertain authority.
    pub async fn release(&self, tx: &mut Transaction<'_, Db>, verified: bool) -> Result<()> {
        for name in &self.names {
            self.release_name(tx, name, verified).await?;
        }
        Ok(())
    }

    pub(super) async fn release_name(
        &self,
        tx: &mut Transaction<'_, Db>,
        name: &str,
        verified: bool,
    ) -> Result<()> {
        sqlx::query(crate::sq(
            "DELETE FROM media_uploads WHERE filename = $1 AND token = $2 AND retain_authority = FALSE",
        )).bind(name).bind(&self.token).execute(&mut **tx).await?;
        sqlx::query(crate::sq(
            "UPDATE media_uploads SET pending = FALSE, verified = verified OR $1,
             backend = CASE WHEN verified OR $1 THEN NULL ELSE backend END
             WHERE filename = $2 AND token = $3",
        ))
        .bind(verified)
        .bind(name)
        .bind(&self.token)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Mark a committed metadata transaction complete so Drop cannot undo it.
    pub fn committed(&mut self) {
        self.armed = false;
        active_tokens()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.token);
    }

    /// Complete a confirmed operation that needs no further metadata changes.
    pub async fn finish(mut self) -> Result<()> {
        let mut tx = self.transaction().await?;
        self.release(&mut tx, true).await?;
        tx.commit().await?;
        self.committed();
        Ok(())
    }

    /// Record an uncertain storage outcome before returning a retryable error.
    pub async fn uncertain(mut self) -> Result<()> {
        mark_uncertain(&self.pool, &self.token).await?;
        self.committed();
        Ok(())
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        active_tokens()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.token);
        if !self.armed {
            return;
        }
        // Cancellation may happen after a remote write committed. Never drop
        // its read/ownership authority just because the request disappeared.
        let pool = self.pool.clone();
        let token = self.token.clone();
        let unknown = self.unknown_on_drop;
        let open_before = std::mem::take(&mut self.open_before);
        let replica = self.replica_on_drop;
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if unknown {
                    let _ = mark_uncertain(&pool, &token).await;
                } else if let Err(error) = put_back(&pool, &token, &open_before, replica).await {
                    eprintln!("media claim cleanup failed: {error}");
                }
            });
        }
    }
}

/// Leave the names of a claim that changed nothing in storage as they were
/// before it: those in `open_before` readable, the others blocked. `replica`
/// records that a copy of the files may be left elsewhere.
async fn put_back(pool: &Pool, token: &str, open_before: &[String], replica: bool) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    for name in open_before {
        sqlx::query(crate::sq(
            "UPDATE media_uploads SET verified = TRUE, backend = NULL,
             retain_authority = retain_authority OR $1
             WHERE filename = $2 AND token = $3 AND pending = TRUE",
        ))
        .bind(replica)
        .bind(name)
        .bind(token)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(crate::sq(
        "DELETE FROM media_uploads WHERE token = $1 AND retain_authority = FALSE",
    ))
    .bind(token)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET pending = FALSE WHERE token = $1",
    ))
    .bind(token)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Keep read and ownership authority for an operation whose storage outcome
/// is unknown, over the names it has not released.
async fn mark_uncertain(pool: &Pool, token: &str) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET pending = FALSE, verified = FALSE,
         retain_authority = TRUE WHERE token = $1 AND pending = TRUE",
    ))
    .bind(token)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::media::uploads;
    use crate::test_support::HANG_LIMIT;

    /// The row of `name`: pending, verified, kept for later uses, storage.
    async fn state(pool: &crate::Pool, name: &str) -> Option<(bool, bool, bool, Option<String>)> {
        sqlx::query_as(crate::sq(
            "SELECT pending, verified, retain_authority, backend
             FROM media_uploads WHERE filename = $1",
        ))
        .bind(name)
        .fetch_optional(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn a_claim_dropped_without_a_storage_write_leaves_its_names_as_they_were() {
        let pool = crate::test_support::pool().await;
        for (name, verified, backend) in [
            ("closed.mov", false, Some("other")),
            ("used.mov", true, None),
        ] {
            sqlx::query(crate::sq(
                "INSERT INTO media_uploads
                 (filename, token, pending, verified, retain_authority, backend)
                 VALUES ($1, $1, FALSE, $2, TRUE, $3)",
            ))
            .bind(name)
            .bind(verified)
            .bind(backend)
            .execute(&pool)
            .await
            .unwrap();
        }
        let names = ["closed.mov", "used.mov", "new.mov"].map(str::to_owned);
        let mut claim = uploads::acquire(&pool, &names, None, true, true, false)
            .await
            .unwrap()
            .unwrap();
        claim.storage_confirmed();
        drop(claim);

        // The names are freed in a task of their own.
        tokio::time::timeout(HANG_LIMIT, async {
            while state(&pool, "used.mov").await.is_some_and(|row| row.0) {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the dropped claim frees its names");
        assert_eq!(
            state(&pool, "closed.mov").await,
            Some((false, false, true, Some("other".into())))
        );
        assert_eq!(
            state(&pool, "used.mov").await,
            Some((false, true, true, None))
        );
        assert_eq!(state(&pool, "new.mov").await, None);
    }
}
