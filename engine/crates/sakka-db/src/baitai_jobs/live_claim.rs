//! [`LiveClaim`]: proof, made inside sakka-db, that a worker's claim on a job
//! was live when it was checked. Every worker-plane act takes one, and the
//! acts that write (`renew`, `complete`, `fail`) run `LIVE` again inside
//! their own statement, so a proof that went stale refuses there too.
//!
//! Only this crate can make one: by claiming ([`super::claim_next`]) or by
//! proving what a request presented ([`LiveClaim::prove`]).
//!
//! ```compile_fail
//! # fn make(job: sakka_db::baitai_jobs::JobRow, pool: sakka_db::Pool) {
//! let _ = sakka_db::baitai_jobs::LiveClaim { pool, job, token: 1, claim: String::new() };
//! # }
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::LiveClaim::claimed;
//! ```

use anyhow::Result;
use sha2::{Digest, Sha256};

use super::{JobRow, fence};
use crate::Pool;

/// What a request presented to act on a job.
pub enum Presented<'a> {
    /// A worker route: the authenticated `baitai` token and the claim token
    /// the request carried.
    Worker {
        job: i64,
        token: i64,
        claim: &'a str,
    },
    /// A signed capability URL: the SHA-256 of the claim token it was minted
    /// for. The claiming token is the job's current claimant.
    Capability { job: i64, claim_digest: [u8; 32] },
}

/// A worker's failure report.
pub struct Failure<'a> {
    pub summary: &'a str,
    pub stage: &'a str,
    pub exit_code: Option<i64>,
    pub log: &'a str,
    /// Attempts after which the job is terminally failed.
    pub max_attempts: i64,
}

/// A claim that was live when it was proven. See the module docs.
pub struct LiveClaim {
    pool: Pool,
    job: JobRow,
    token: i64,
    claim: String,
}

/// SHA-256 of a claim token, as capability URLs carry it.
pub fn claim_digest(claim: &str) -> [u8; 32] {
    Sha256::digest(claim.as_bytes()).into()
}

fn same_digest(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0_u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

impl LiveClaim {
    pub(super) fn claimed(pool: &Pool, job: JobRow, token: i64, claim: String) -> Self {
        Self {
            pool: pool.clone(),
            job,
            token,
            claim,
        }
    }

    /// Check `LIVE` for what a request presented. `None` refuses.
    pub async fn prove(pool: &Pool, presented: Presented<'_>) -> Result<Option<Self>> {
        let mut tx = pool.begin().await?;
        let (job, token, claim) = match presented {
            Presented::Worker { job, token, claim } => (job, token, claim.to_string()),
            Presented::Capability { job, claim_digest } => {
                let current: Option<(Option<i64>, Option<String>)> = sqlx::query_as(crate::sq(
                    "SELECT claimed_by, claim_token FROM baitai_jobs WHERE id = $1",
                ))
                .bind(job)
                .fetch_optional(&mut *tx)
                .await?;
                let Some((Some(token), Some(claim))) = current else {
                    return Ok(None);
                };
                if !same_digest(&self::claim_digest(&claim), &claim_digest) {
                    return Ok(None);
                }
                (job, token, claim)
            }
        };
        fence::hold_worker(&mut tx, token).await?;
        let now = sakka_content::dates::now_seconds();
        let row = sqlx::query_as::<_, JobRow>(crate::sq(&format!(
            "SELECT j.* FROM baitai_jobs j WHERE j.id = $1 AND {}",
            fence::live("$2", "$3", "$4")
        )))
        .bind(job)
        .bind(token)
        .bind(&claim)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(|job| Self::claimed(pool, job, token, claim)))
    }

    /// The job as it was when this claim was proven.
    pub fn job(&self) -> &JobRow {
        &self.job
    }

    /// Whether the claim is still live now.
    pub async fn recheck(&self) -> Result<bool> {
        let presented = Presented::Worker {
            job: self.job.id,
            token: self.token,
            claim: &self.claim,
        };
        Ok(Self::prove(&self.pool, presented).await?.is_some())
    }

    /// Record progress and renew the lease, while the claim is live.
    pub async fn renew(self, percent: i64) -> Result<bool> {
        super::renew(
            &self.pool,
            self.job.id,
            percent,
            Some((self.token, &self.claim)),
        )
        .await
    }

    /// Mark the job done, while the claim is live.
    pub async fn complete(self) -> Result<bool> {
        super::finish(&self.pool, self.job.id, Some((self.token, &self.claim))).await
    }

    /// Record a failure, while the claim is live.
    pub async fn fail(self, failure: Failure<'_>) -> Result<bool> {
        super::record_failure(
            &self.pool,
            self.job.id,
            &failure,
            Some((self.token, &self.claim)),
        )
        .await
    }
}

impl std::ops::Deref for LiveClaim {
    type Target = JobRow;

    fn deref(&self) -> &JobRow {
        &self.job
    }
}
