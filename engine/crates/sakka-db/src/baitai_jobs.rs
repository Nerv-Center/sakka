//! Heavy media-encoding job queue. The main process enqueues; the
//! standalone `baitai` worker claims and processes. Claiming is atomic
//! (no double-claim) and lease-based (a worker that dies mid-job lets the job
//! be reclaimed after `lease_secs`). `set_progress` renews the lease so a slow
//! job isn't stolen while genuinely in flight.

use anyhow::Result;

use super::{q, Pool};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct JobRow {
    pub id: i64,
    pub media_filename: String,
    pub space: Option<String>,
    pub backend: String,
    pub kind: String,
    pub quality: i64,
    pub params_json: Option<String>,
    pub status: String,
    pub progress: i64,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub claimed_by: Option<i64>,
    pub claimed_at: Option<i64>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

/// Enqueue a pending job. Returns the new job id.
pub async fn enqueue(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(&q(
        "INSERT INTO baitai_jobs
            (media_filename, space, backend, kind, quality, params_json, status, progress, attempts, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending', 0, 0, $7)
         RETURNING id",
    ))
    .bind(media_filename)
    .bind(space)
    .bind(backend)
    .bind(kind)
    .bind(quality)
    .bind(params_json)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Atomically claim the oldest claimable job for `token_id`. A job is
/// claimable if it is `pending`, or `processing` but its lease expired
/// (`claimed_at < now - lease_secs`). Returns `None` if nothing is claimable.
pub async fn claim_next(pool: &Pool, token_id: i64, lease_secs: i64) -> Result<Option<JobRow>> {
    let now = chrono::Utc::now().timestamp();
    let cutoff = now - lease_secs;

    // Atomicity is reasoning-backed (single UPDATE...RETURNING; SQLite serializes
    // writers, Postgres uses FOR UPDATE SKIP LOCKED), not covered by a concurrency
    // test — the test pools are single-connection by convention.
    // SQLite serializes writers (WAL + busy_timeout), so the subquery-claim is
    // race-free. Postgres needs FOR UPDATE SKIP LOCKED so two workers polling
    // concurrently never select the same row.
    #[cfg(feature = "sqlite")]
    let sql = q(
        "UPDATE baitai_jobs
            SET status='processing', claimed_by=$1, claimed_at=$2
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $3)
               ORDER BY created_at, id
               LIMIT 1)
          RETURNING *",
    );
    #[cfg(feature = "postgres")]
    let sql = q(
        "UPDATE baitai_jobs
            SET status='processing', claimed_by=$1, claimed_at=$2
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $3)
               ORDER BY created_at, id
               FOR UPDATE SKIP LOCKED
               LIMIT 1)
          RETURNING *",
    );

    let row = sqlx::query_as::<_, JobRow>(&sql)
        .bind(token_id)
        .bind(now)
        .bind(cutoff)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

/// Update progress and renew the lease (so a slow but live job isn't reclaimed).
/// No-op if the job is not currently `processing`.
pub async fn set_progress(pool: &Pool, id: i64, percent: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(&q(
        "UPDATE baitai_jobs SET progress=$1, claimed_at=$2
          WHERE id=$3 AND status='processing'",
    ))
    .bind(percent)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Mark a job done.
pub async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(&q(
        "UPDATE baitai_jobs SET status='done', progress=100, completed_at=$1
          WHERE id=$2 AND status='processing'",
    ))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Record a failure. Increments `attempts`; requeues to `pending` (clearing the
/// claim) until `max_attempts` is reached, after which the job is terminal
/// `failed`.
pub async fn mark_failed(pool: &Pool, id: i64, error: &str, max_attempts: i64) -> Result<()> {
    sqlx::query(&q(
        "UPDATE baitai_jobs
            SET attempts = attempts + 1,
                last_error = $1,
                status = CASE WHEN attempts + 1 >= $2 THEN 'failed' ELSE 'pending' END,
                claimed_by = NULL,
                claimed_at = NULL
          WHERE id = $3 AND status='processing'",
    ))
    .bind(error)
    .bind(max_attempts)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Fetch one job by id.
pub async fn get(pool: &Pool, id: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(&q("SELECT * FROM baitai_jobs WHERE id=$1"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

/// Most recent jobs first (for the admin queue page in a later increment).
pub async fn list_recent(pool: &Pool, limit: i64) -> Result<Vec<JobRow>> {
    let rows = sqlx::query_as::<_, JobRow>(&q(
        "SELECT * FROM baitai_jobs ORDER BY created_at DESC, id DESC LIMIT $1",
    ))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Reset a terminally-`failed` job back to `pending` so the worker re-processes
/// it (clears the claim, error, progress, and attempt count). Returns `true`
/// only if a failed job with this id was reset — guarded so it never resurrects
/// a `pending`/`processing`/`done` job. Used by the admin retry action.
pub async fn retry(pool: &Pool, id: i64) -> Result<bool> {
    let res = sqlx::query(&q(
        "UPDATE baitai_jobs
            SET status='pending', attempts=0, progress=0,
                claimed_by=NULL, claimed_at=NULL, last_error=NULL
          WHERE id=$1 AND status='failed'",
    ))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    const LEASE: i64 = 600;
    const MAX_ATTEMPTS: i64 = 3;

    /// Create a real api_tokens row so claimed_by satisfies the FK constraint.
    /// The baitai_jobs.claimed_by column is REFERENCES api_tokens(id).
    async fn make_token(pool: &Pool, suffix: &str) -> i64 {
        // api_tokens requires a user; users requires a username.
        let uid = crate::users::create(
            pool,
            &format!("worker-{suffix}"),
            "$2b$hash",
            crate::users::Role::User,
        )
        .await
        .unwrap();
        crate::api_tokens::create(
            pool,
            uid,
            &format!("token-{suffix}"),
            &format!("hash-{suffix}"),
            "user",
            None,
        )
        .await
        .unwrap()
    }

    async fn enqueue_one(pool: &Pool) -> i64 {
        enqueue(pool, "blog/photo.png", Some("blog"), "local", "avif", 80, None)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn enqueue_then_claim_transitions_to_processing() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "a").await;
        let id = enqueue_one(&pool).await;

        let claimed = claim_next(&pool, tid, LEASE).await.unwrap().expect("a job");
        assert_eq!(claimed.id, id);
        assert_eq!(claimed.status, "processing");
        assert_eq!(claimed.claimed_by, Some(tid));
        assert_eq!(claimed.media_filename, "blog/photo.png");
        assert_eq!(claimed.backend, "local");
        assert_eq!(claimed.kind, "avif");
    }

    #[tokio::test]
    async fn claim_returns_none_when_empty() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "b").await;
        assert!(claim_next(&pool, tid, LEASE).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_claimed_job_is_not_reclaimed_while_lease_is_fresh() {
        let pool = init_in_memory().await.unwrap();
        let tid1 = make_token(&pool, "c1").await;
        let tid2 = make_token(&pool, "c2").await;
        enqueue_one(&pool).await;
        let first = claim_next(&pool, tid1, LEASE).await.unwrap();
        assert!(first.is_some());
        // Second claim finds nothing — the only job is processing with a fresh lease.
        let second = claim_next(&pool, tid2, LEASE).await.unwrap();
        assert!(second.is_none(), "fresh-lease processing job must not be reclaimed");
    }

    #[tokio::test]
    async fn a_stale_processing_job_is_reclaimed() {
        let pool = init_in_memory().await.unwrap();
        let tid1 = make_token(&pool, "d1").await;
        let tid2 = make_token(&pool, "d2").await;
        let id = enqueue_one(&pool).await;
        let _ = claim_next(&pool, tid1, LEASE).await.unwrap().unwrap();

        // Backdate claimed_at well past the lease window to simulate a dead worker.
        let stale = chrono::Utc::now().timestamp() - LEASE - 100;
        sqlx::query(&q("UPDATE baitai_jobs SET claimed_at=$1 WHERE id=$2"))
            .bind(stale)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();

        let reclaimed = claim_next(&pool, tid2, LEASE).await.unwrap().expect("reclaim");
        assert_eq!(reclaimed.id, id);
        assert_eq!(reclaimed.claimed_by, Some(tid2));
    }

    #[tokio::test]
    async fn mark_failed_requeues_until_max_then_fails_terminally() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "e").await;
        let id = enqueue_one(&pool).await;

        // Attempt 1 → back to pending.
        claim_next(&pool, tid, LEASE).await.unwrap();
        mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "pending");
        assert_eq!(j.attempts, 1);
        assert_eq!(j.last_error.as_deref(), Some("boom"));
        assert!(j.claimed_by.is_none());

        // Attempt 2 → pending. Attempt 3 → terminal failed.
        claim_next(&pool, tid, LEASE).await.unwrap();
        mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
        claim_next(&pool, tid, LEASE).await.unwrap();
        mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "failed");
        assert_eq!(j.attempts, 3);
    }

    #[tokio::test]
    async fn mark_done_sets_done_and_progress() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "f").await;
        let id = enqueue_one(&pool).await;
        claim_next(&pool, tid, LEASE).await.unwrap();
        mark_done(&pool, id).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "done");
        assert_eq!(j.progress, 100);
        assert!(j.completed_at.is_some());
    }

    #[tokio::test]
    async fn set_progress_only_affects_processing_jobs() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "g").await;
        let id = enqueue_one(&pool).await;
        // Pending job: set_progress is a no-op.
        set_progress(&pool, id, 50).await.unwrap();
        assert_eq!(get(&pool, id).await.unwrap().unwrap().progress, 0);
        // Processing job: progress sticks.
        claim_next(&pool, tid, LEASE).await.unwrap();
        set_progress(&pool, id, 50).await.unwrap();
        assert_eq!(get(&pool, id).await.unwrap().unwrap().progress, 50);
    }

    #[tokio::test]
    async fn enqueue_persists_params_json() {
        let pool = init_in_memory().await.unwrap();
        let id = enqueue(&pool, "clip.mp4", Some("blog"), "local", "video", 0, Some("{\"crf\":23}"))
            .await
            .unwrap();
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.params_json.as_deref(), Some("{\"crf\":23}"));
        assert_eq!(row.kind, "video");
    }

    #[tokio::test]
    async fn retry_resets_failed_job_to_pending() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "r1").await;
        let id = enqueue_one(&pool).await;

        // Drive to terminal failed (max_attempts=1 means one strike and it's done).
        claim_next(&pool, tid, LEASE).await.unwrap();
        mark_failed(&pool, id, "boom", 1).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "failed", "precondition: job must be terminal failed");

        // retry must return true and reset all fields.
        let reset = retry(&pool, id).await.unwrap();
        assert!(reset, "retry should return true for a failed job");

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "pending");
        assert_eq!(j.attempts, 0);
        assert_eq!(j.progress, 0);
        assert!(j.claimed_by.is_none());
        assert!(j.last_error.is_none());
    }

    #[tokio::test]
    async fn retry_is_noop_on_non_failed() {
        let pool = init_in_memory().await.unwrap();
        let tid = make_token(&pool, "r2").await;
        let id = enqueue_one(&pool).await;

        // Pending job: retry is a no-op.
        let result = retry(&pool, id).await.unwrap();
        assert!(!result, "retry on a pending job must return false");
        assert_eq!(
            get(&pool, id).await.unwrap().unwrap().status,
            "pending",
            "pending job must remain pending"
        );

        // Processing job: retry is also a no-op.
        claim_next(&pool, tid, LEASE).await.unwrap();
        let result = retry(&pool, id).await.unwrap();
        assert!(!result, "retry on a processing job must return false");
        assert_eq!(
            get(&pool, id).await.unwrap().unwrap().status,
            "processing",
            "processing job must remain processing"
        );
    }

    #[tokio::test]
    async fn retry_is_noop_on_missing_id() {
        let pool = init_in_memory().await.unwrap();
        let result = retry(&pool, 9999).await.unwrap();
        assert!(!result, "retry on a missing id must return false");
    }
}
