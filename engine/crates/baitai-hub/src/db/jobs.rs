//! The hub's job queue. Adapted from the in-tree `sakka_db::baitai_jobs`,
//! sqlite-only and tailored to the hub: jobs always carry the submit-time
//! capability refs (`download_url` + `outputs_json`) the client minted; the hub
//! relays them, it never mints. Claiming is atomic and lease-based.

use anyhow::Result;

use super::{Pool, q};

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
    pub error_log: Option<String>,
    pub claimed_by: Option<i64>,
    pub claimed_at: Option<i64>,
    pub claim_token: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    /// Submit key that created this job; used for status authority and retention.
    pub created_by: Option<i64>,
    /// Submit-time source read-cap URL (the client minted it).
    pub download_url: Option<String>,
    /// Submit-time outputs as a JSON array of `{format,url}` write caps.
    pub outputs_json: Option<String>,
}

/// One per-attempt failure record, stored in `error_log` as a JSON array.
/// Defined in `baitai_types` (the shared admin-wire-contract crate) and
/// re-exported here so this storage code and `BaitaiJobView.error_log`
/// (deserialized from this same JSON on the Sakka-side proxy path) can never
/// drift apart into two structs kept in sync by hand.
pub use baitai_types::AttemptFailure;

const ERROR_LOG_MAX_ENTRIES: usize = 5;
const ERROR_LOG_MAX_LOG_BYTES: usize = 8 * 1024;
const MAX_FAILURE_SUMMARY_CHARS: usize = 2000;
const MAX_FAILURE_STAGE_CHARS: usize = 64;
const MAX_TERMINAL_JOBS_PER_KEY: i64 = 1000;

/// Keep recent terminal diagnostics for each submit key without allowing an
/// indefinitely active key to grow the database forever. Live jobs are never
/// selected for deletion.
async fn prune_terminal_for_creator(pool: &Pool, creator: i64) -> Result<()> {
    sqlx::query(
        "DELETE FROM baitai_jobs \
         WHERE created_by = ? AND status IN ('done', 'failed', 'canceled') \
           AND id NOT IN ( \
             SELECT id FROM baitai_jobs \
              WHERE created_by = ? AND status IN ('done', 'failed', 'canceled') \
              ORDER BY id DESC LIMIT ?)",
    )
    .bind(creator)
    .bind(creator)
    .bind(MAX_TERMINAL_JOBS_PER_KEY)
    .execute(pool)
    .await?;
    Ok(())
}

/// Enqueue a job carrying its submit-time capability refs. `created_by` is the
/// submitting key's id (per-key accounting). Returns the new job id.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
    download_url: Option<&str>,
    outputs_json: Option<&str>,
) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(super::sq(
        "INSERT INTO baitai_jobs
            (media_filename, space, backend, kind, quality, params_json, status, progress, attempts, created_at, created_by, download_url, outputs_json)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending', 0, 0, $7, $8, $9, $10)
         RETURNING id",
    ))
    .bind(media_filename)
    .bind(space)
    .bind(backend)
    .bind(kind)
    .bind(quality)
    .bind(params_json)
    .bind(now)
    .bind(created_by)
    .bind(download_url)
    .bind(outputs_json)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Admit one submit-key job in a single SQLite write statement. The key and
/// pending count are checked by the same statement that inserts, so concurrent
/// requests cannot both take the last available queue slot.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_authorized(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
    creator: i64,
    download_url: &str,
    outputs_json: &str,
    max_pending: i64,
) -> Result<Option<i64>> {
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO baitai_jobs \
           (media_filename, space, backend, kind, quality, params_json, \
            status, progress, attempts, created_at, created_by, download_url, outputs_json) \
         SELECT ?, ?, ?, ?, ?, ?, 'pending', 0, 0, ?, ?, ?, ? \
          WHERE EXISTS (SELECT 1 FROM baitai_api_keys \
                         WHERE id = ? AND role = 'submit' AND revoked = 0) \
            AND (SELECT COUNT(*) FROM baitai_jobs \
                  WHERE created_by = ? AND status IN ('pending','processing')) < ? \
         RETURNING id",
    )
    .bind(media_filename)
    .bind(space)
    .bind(backend)
    .bind(kind)
    .bind(quality)
    .bind(params_json)
    .bind(now)
    .bind(creator)
    .bind(download_url)
    .bind(outputs_json)
    .bind(creator)
    .bind(creator)
    .bind(max_pending)
    .fetch_optional(pool)
    .await?;
    Ok(id)
}

/// Count a key's in-flight (`pending` + `processing`) jobs — the basis for the
/// per-submit-key queue quota. `created_by` is the submitting key's id. Backed
/// by the `(created_by, status)` index.
pub async fn count_pending_for_creator(pool: &Pool, created_by: i64) -> Result<i64> {
    let n = sqlx::query_scalar::<_, i64>(super::sq(
        "SELECT COUNT(*) FROM baitai_jobs WHERE created_by = $1 AND status IN ('pending', 'processing')",
    ))
    .bind(created_by)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

/// Atomically claim the oldest claimable job for `key_id` (a worker key). A job
/// is claimable if `pending`, or `processing` with an expired lease
/// (`claimed_at < now - lease_secs`). `kinds` filters by kind (empty = any).
pub async fn claim_next(
    pool: &Pool,
    key_id: i64,
    lease_secs: i64,
    kinds: &[String],
) -> Result<Option<JobRow>> {
    let now = chrono::Utc::now().timestamp();
    let cutoff = now - lease_secs;

    // Optional `AND kind IN ($5, $6, …)`; placeholders continue from $5.
    let kind_clause = if kinds.is_empty() {
        String::new()
    } else {
        let ph: Vec<String> = (0..kinds.len()).map(|i| format!("${}", i + 5)).collect();
        format!(" AND kind IN ({})", ph.join(", "))
    };

    // The outer UPDATE re-asserts the claimable predicate (not just the
    // subquery), so the claim is self-guarding: if two concurrent statements
    // pick the same id, the second's UPDATE matches zero rows and returns no
    // job. This makes claim_next idempotent under ANY isolation level rather than
    // relying on a specific engine's locking — no double-dispatch. The outer
    // cutoff gets its own placeholder (after the kind filters) and is bound
    // again; that is correct under both the sqlite `q()` $N→? rewrite (positional)
    // and Postgres (by-number) binding.
    let outer_cutoff = kinds.len() + 5;
    let sql = format!(
        "UPDATE baitai_jobs
            SET status='processing', claimed_by=$1, claimed_at=$2, claim_token=$3
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE (status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $4)){}
               ORDER BY created_at, id
               LIMIT 1)
            AND (status='pending'
              OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < ${}))
          RETURNING *",
        kind_clause, outer_cutoff,
    );
    let sql = q(&sql); // rewrite $N → ? (bound to a variable so the &str outlives the query)

    // Dynamically composed above (kind_clause/outer_cutoff are trusted, not user
    // data — every value is bound below), so assert it SQL-safe for sqlx 0.9.
    use rand::RngExt;
    let token: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    let mut query = sqlx::query_as::<_, JobRow>(sqlx::AssertSqlSafe(sql))
        .bind(key_id)
        .bind(now)
        .bind(token)
        .bind(cutoff);
    for k in kinds {
        query = query.bind(k);
    }
    query = query.bind(cutoff); // outer-WHERE re-assertion of the claimable predicate
    let row = query.fetch_optional(pool).await?;
    Ok(row)
}

/// Update progress and renew the lease. No-op unless the job is `processing`.
pub async fn set_progress(pool: &Pool, id: i64, percent: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(super::sq(
        "UPDATE baitai_jobs SET progress=$1, claimed_at=$2 WHERE id=$3 AND status='processing'",
    ))
    .bind(percent)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Renew a lease only for its current, still-authorized worker key.
pub async fn set_progress_claimed(
    pool: &Pool,
    id: i64,
    worker: i64,
    claim_token: &str,
    percent: i64,
) -> Result<bool> {
    let now = chrono::Utc::now().timestamp();
    let result = sqlx::query(
        "UPDATE baitai_jobs SET progress = ?, claimed_at = ? \
          WHERE id = ? AND status = 'processing' AND claimed_by = ? AND claim_token = ? \
            AND EXISTS (SELECT 1 FROM baitai_api_keys \
                         WHERE id = ? AND role = 'worker' AND revoked = 0)",
    )
    .bind(percent)
    .bind(now)
    .bind(id)
    .bind(worker)
    .bind(claim_token)
    .bind(worker)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Mark a job done. No-op unless it is `processing`.
pub async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let creator = sqlx::query_scalar::<_, Option<i64>>(super::sq(
        "UPDATE baitai_jobs SET status='done', progress=100, completed_at=$1 \
         WHERE id=$2 AND status='processing' RETURNING created_by",
    ))
    .bind(now)
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if let Some(Some(creator)) = creator {
        prune_terminal_for_creator(pool, creator).await?;
    }
    Ok(())
}

/// Complete only the worker's current claim. A stale request must not finish
/// work after another key has reclaimed the lease or the key was revoked.
pub async fn mark_done_claimed(
    pool: &Pool,
    id: i64,
    worker: i64,
    claim_token: &str,
) -> Result<bool> {
    let now = chrono::Utc::now().timestamp();
    let creator = sqlx::query_scalar::<_, Option<i64>>(
        "UPDATE baitai_jobs SET status = 'done', progress = 100, completed_at = ? \
          WHERE id = ? AND status = 'processing' AND claimed_by = ? AND claim_token = ? \
            AND EXISTS (SELECT 1 FROM baitai_api_keys \
                         WHERE id = ? AND role = 'worker' AND revoked = 0) \
          RETURNING created_by",
    )
    .bind(now)
    .bind(id)
    .bind(worker)
    .bind(claim_token)
    .bind(worker)
    .fetch_optional(pool)
    .await?;
    if let Some(Some(creator)) = creator {
        prune_terminal_for_creator(pool, creator).await?;
    }
    Ok(creator.is_some())
}

/// Record a failure with diagnostics. Increments `attempts`; requeues to
/// `pending` (clearing the claim) until `max_attempts`, then terminal `failed`.
/// Appends one `AttemptFailure` to `error_log` (last `ERROR_LOG_MAX_ENTRIES`;
/// each `log` capped to `ERROR_LOG_MAX_LOG_BYTES`, tail kept). No-op unless
/// `processing`.
pub async fn mark_failed_detailed(
    pool: &Pool,
    id: i64,
    summary: &str,
    stage: &str,
    exit_code: Option<i64>,
    log_tail: &str,
    max_attempts: i64,
) -> Result<()> {
    mark_failed_detailed_inner(
        pool,
        id,
        summary,
        stage,
        exit_code,
        log_tail,
        max_attempts,
        None,
    )
    .await?;
    Ok(())
}

/// Record failure only for the worker that still owns the job and its key.
#[allow(clippy::too_many_arguments)]
pub async fn mark_failed_detailed_claimed(
    pool: &Pool,
    id: i64,
    worker: i64,
    claim_token: &str,
    summary: &str,
    stage: &str,
    exit_code: Option<i64>,
    log_tail: &str,
    max_attempts: i64,
) -> Result<bool> {
    mark_failed_detailed_inner(
        pool,
        id,
        summary,
        stage,
        exit_code,
        log_tail,
        max_attempts,
        Some((worker, claim_token)),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn mark_failed_detailed_inner(
    pool: &Pool,
    id: i64,
    summary: &str,
    stage: &str,
    exit_code: Option<i64>,
    log_tail: &str,
    max_attempts: i64,
    claimant: Option<(i64, &str)>,
) -> Result<bool> {
    let Some(row) = get(pool, id).await? else {
        return Ok(false);
    };
    if row.status != "processing"
        || claimant.is_some_and(|(key, token)| {
            row.claimed_by != Some(key) || row.claim_token.as_deref() != Some(token)
        })
    {
        return Ok(false);
    }
    let attempt = row.attempts + 1;
    let summary: String = summary.chars().take(MAX_FAILURE_SUMMARY_CHARS).collect();
    let stage: String = stage.chars().take(MAX_FAILURE_STAGE_CHARS).collect();

    let mut entries: Vec<AttemptFailure> = row
        .error_log
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();

    let mut log = log_tail.to_string();
    if log.len() > ERROR_LOG_MAX_LOG_BYTES {
        let start = log.len() - ERROR_LOG_MAX_LOG_BYTES;
        let start = (start..log.len())
            .find(|i| log.is_char_boundary(*i))
            .unwrap_or(log.len());
        log = log[start..].to_string();
    }

    entries.push(AttemptFailure {
        attempt,
        at: chrono::Utc::now().timestamp(),
        stage,
        exit_code,
        summary: summary.clone(),
        log,
    });
    if entries.len() > ERROR_LOG_MAX_ENTRIES {
        entries.drain(0..entries.len() - ERROR_LOG_MAX_ENTRIES);
    }
    let error_log_json = serde_json::to_string(&entries)?;

    let sql = if claimant.is_some() {
        "UPDATE baitai_jobs
            SET attempts = attempts + 1,
                last_error = $1,
                error_log = $2,
                status = CASE WHEN attempts + 1 >= $3 THEN 'failed' ELSE 'pending' END,
                claimed_by = NULL,
                claimed_at = NULL,
                claim_token = NULL
          WHERE id = $4 AND status='processing' AND claimed_by=$5 AND claim_token=$6
            AND EXISTS (SELECT 1 FROM baitai_api_keys
                         WHERE id=$7 AND role='worker' AND revoked=0)"
    } else {
        "UPDATE baitai_jobs
            SET attempts = attempts + 1,
                last_error = $1,
                error_log = $2,
                status = CASE WHEN attempts + 1 >= $3 THEN 'failed' ELSE 'pending' END,
                claimed_by = NULL,
                claimed_at = NULL,
                claim_token = NULL
          WHERE id = $4 AND status='processing'"
    };
    let mut query = sqlx::query(super::sq(sql))
        .bind(&summary)
        .bind(&error_log_json)
        .bind(max_attempts)
        .bind(id);
    if let Some((worker, token)) = claimant {
        query = query.bind(worker).bind(token).bind(worker);
    }
    let changed = query.execute(pool).await?.rows_affected() == 1;
    if changed
        && attempt >= max_attempts
        && let Some(creator) = row.created_by
    {
        prune_terminal_for_creator(pool, creator).await?;
    }
    Ok(changed)
}

/// Record a failure (stage "encode", no diagnostics). See `mark_failed_detailed`.
pub async fn mark_failed(pool: &Pool, id: i64, error: &str, max_attempts: i64) -> Result<()> {
    mark_failed_detailed(pool, id, error, "encode", None, "", max_attempts).await
}

/// Fetch one job by id.
pub async fn get(pool: &Pool, id: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(super::sq("SELECT * FROM baitai_jobs WHERE id=$1"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

/// Return a job only to the active submit key that created it.
pub async fn get_for_creator(pool: &Pool, id: i64, creator: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(
        "SELECT * FROM baitai_jobs WHERE id = ? AND created_by = ? \
         AND EXISTS (SELECT 1 FROM baitai_api_keys \
                      WHERE id = ? AND role = 'submit' AND revoked = 0)",
    )
    .bind(id)
    .bind(creator)
    .bind(creator)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Most recent jobs first (admin queue).
pub async fn list_recent(pool: &Pool, limit: i64) -> Result<Vec<JobRow>> {
    let rows = sqlx::query_as::<_, JobRow>(super::sq(
        "SELECT * FROM baitai_jobs ORDER BY created_at DESC, id DESC LIMIT $1",
    ))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Soft-cancel a pending/processing job. Returns `true` if one moved to
/// `canceled`. A processing job's later `mark_done`/`mark_failed` no-op via the
/// status guards.
pub async fn cancel(pool: &Pool, id: i64) -> Result<bool> {
    let creator = sqlx::query_scalar::<_, Option<i64>>(super::sq(
        "UPDATE baitai_jobs SET status='canceled', claimed_by=NULL, claimed_at=NULL, claim_token=NULL
          WHERE id=$1 AND status IN ('pending','processing') RETURNING created_by",
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if let Some(Some(creator)) = creator {
        prune_terminal_for_creator(pool, creator).await?;
    }
    Ok(creator.is_some())
}

/// Reset a terminally-`failed` job to `pending`. Returns `true` only if a failed
/// job was reset (never resurrects pending/processing/done).
pub async fn retry(pool: &Pool, id: i64) -> Result<bool> {
    let res = sqlx::query(super::sq(
        "UPDATE baitai_jobs
            SET status='pending', attempts=0, progress=0,
                claimed_by=NULL, claimed_at=NULL, claim_token=NULL, last_error=NULL, error_log=NULL
          WHERE id=$1 AND status='failed'",
    ))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Reset a terminally failed job while atomically replacing its expired
/// capability refs. The immutable job specification remains unchanged.
pub async fn retry_with_refs(
    pool: &Pool,
    id: i64,
    download_url: &str,
    outputs_json: &str,
) -> Result<bool> {
    let res = sqlx::query(super::sq(
        "UPDATE baitai_jobs
            SET status='pending', attempts=0, progress=0,
                claimed_by=NULL, claimed_at=NULL, claim_token=NULL, last_error=NULL, error_log=NULL,
                download_url=$1, outputs_json=$2
          WHERE id=$3 AND status='failed'",
    ))
    .bind(download_url)
    .bind(outputs_json)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{init_in_memory, keys};

    const LEASE: i64 = 600;
    const MAX_ATTEMPTS: i64 = 3;

    /// A worker key id for `claimed_by` (FK → baitai_api_keys).
    async fn make_key(pool: &Pool, label: &str) -> i64 {
        keys::create(pool, &format!("hash-{label}"), "worker", label)
            .await
            .unwrap()
    }

    async fn enqueue_simple(pool: &Pool) -> i64 {
        enqueue(
            pool,
            "blog/photo.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
            Some(1),
            Some("/media-cap/r"),
            Some(r#"[{"format":"avif","url":"/media-cap/w"}]"#),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn enqueue_then_get_round_trips_with_refs() {
        let pool = init_in_memory().await.unwrap();
        let id = enqueue_simple(&pool).await;
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.media_filename, "blog/photo.png");
        assert_eq!(row.kind, "avif");
        assert_eq!(row.status, "pending");
        assert_eq!(row.download_url.as_deref(), Some("/media-cap/r"));
        assert!(row.outputs_json.as_deref().unwrap().contains("avif"));
    }

    #[tokio::test]
    async fn count_pending_for_creator_counts_in_flight_only() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "c").await;
        for _ in 0..2 {
            enqueue(
                &pool,
                "blog/p.png",
                Some("blog"),
                "local",
                "avif",
                80,
                None,
                Some(kid),
                Some("/media-cap/r"),
                Some(r#"[{"format":"avif","url":"/media-cap/w"}]"#),
            )
            .await
            .unwrap();
        }
        assert_eq!(count_pending_for_creator(&pool, kid).await.unwrap(), 2);

        // Another key's job must not count toward this key's quota.
        let other = make_key(&pool, "other").await;
        enqueue(
            &pool,
            "x.png",
            None,
            "local",
            "avif",
            80,
            None,
            Some(other),
            Some("/r"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            count_pending_for_creator(&pool, kid).await.unwrap(),
            2,
            "another key's job must not count"
        );

        // A claimed job stays in-flight (processing); a done job leaves the count.
        let claimed = claim_next(&pool, kid, LEASE, &[]).await.unwrap().unwrap();
        assert_eq!(
            count_pending_for_creator(&pool, kid).await.unwrap(),
            2,
            "processing still counts as in-flight"
        );
        mark_done(&pool, claimed.id).await.unwrap();
        assert_eq!(
            count_pending_for_creator(&pool, kid).await.unwrap(),
            1,
            "a done job leaves the in-flight count"
        );
    }

    #[tokio::test]
    async fn claim_transitions_to_processing_and_empty_returns_none() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "a").await;
        let id = enqueue_simple(&pool).await;
        let claimed = claim_next(&pool, kid, LEASE, &[])
            .await
            .unwrap()
            .expect("a job");
        assert_eq!(claimed.id, id);
        assert_eq!(claimed.status, "processing");
        assert_eq!(claimed.claimed_by, Some(kid));
        // Nothing left to claim.
        assert!(claim_next(&pool, kid, LEASE, &[]).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn claim_filters_by_kind() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "k").await;
        enqueue_simple(&pool).await; // avif
        // A blender-only worker must not claim the avif job.
        assert!(
            claim_next(&pool, kid, LEASE, &["blender".into()])
                .await
                .unwrap()
                .is_none()
        );
        // An avif-capable worker claims it.
        assert!(
            claim_next(&pool, kid, LEASE, &["avif".into()])
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn stale_processing_job_is_reclaimed() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "s").await;
        let id = enqueue_simple(&pool).await;
        // Claim, then force the lease stale.
        claim_next(&pool, kid, LEASE, &[]).await.unwrap().unwrap();
        sqlx::query(crate::db::sq(
            "UPDATE baitai_jobs SET claimed_at = 1 WHERE id = $1",
        ))
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
        // A fresh claim reclaims it (lease expired).
        let reclaimed = claim_next(&pool, kid, LEASE, &[])
            .await
            .unwrap()
            .expect("reclaim");
        assert_eq!(reclaimed.id, id);
    }

    #[tokio::test]
    async fn mark_done_only_from_processing() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "d").await;
        let id = enqueue_simple(&pool).await;
        // Not processing yet → no-op.
        mark_done(&pool, id).await.unwrap();
        assert_eq!(get(&pool, id).await.unwrap().unwrap().status, "pending");
        claim_next(&pool, kid, LEASE, &[]).await.unwrap().unwrap();
        mark_done(&pool, id).await.unwrap();
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "done");
        assert_eq!(row.progress, 100);
    }

    #[tokio::test]
    async fn mark_failed_requeues_until_max_then_terminal() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "f").await;
        let id = enqueue_simple(&pool).await;
        for _ in 0..MAX_ATTEMPTS {
            claim_next(&pool, kid, LEASE, &[])
                .await
                .unwrap()
                .expect("claimable");
            mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
        }
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "failed", "terminal after max attempts");
        assert_eq!(row.attempts, MAX_ATTEMPTS);
        // error_log captured the attempts (capped).
        let entries: Vec<AttemptFailure> =
            serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
        assert!(!entries.is_empty());
    }

    #[tokio::test]
    async fn cancel_and_retry() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "c").await;
        let id = enqueue_simple(&pool).await;
        assert!(cancel(&pool, id).await.unwrap(), "pending → canceled");
        assert!(
            !cancel(&pool, id).await.unwrap(),
            "already canceled → false"
        );

        // Drive a job to failed, then retry.
        let id2 = enqueue_simple(&pool).await;
        claim_next(&pool, kid, LEASE, &[]).await.unwrap().unwrap();
        mark_failed(&pool, id2, "x", 1).await.unwrap(); // max=1 → terminal immediately
        assert_eq!(get(&pool, id2).await.unwrap().unwrap().status, "failed");
        assert!(retry(&pool, id2).await.unwrap(), "failed → pending");
        assert_eq!(get(&pool, id2).await.unwrap().unwrap().status, "pending");
        assert!(!retry(&pool, id2).await.unwrap(), "pending → false");
    }

    #[tokio::test]
    async fn retry_with_refs_refreshes_caps_and_preserves_job_snapshot() {
        let pool = init_in_memory().await.unwrap();
        let kid = make_key(&pool, "refresh").await;
        let params = r#"{"crf":23,"_encoding":{"version":1,"variant_id":"0123456789abcdef0123456789abcdef"}}"#;
        let id = enqueue(
            &pool,
            "video/clip.mp4",
            Some("video"),
            "archive",
            "video",
            80,
            Some(params),
            Some(kid),
            Some("https://old.example/source"),
            Some(r#"[{"format":"mp4","url":"https://old.example/output"}]"#),
        )
        .await
        .unwrap();
        claim_next(&pool, kid, LEASE, &[]).await.unwrap().unwrap();
        mark_failed(&pool, id, "expired capability", 1)
            .await
            .unwrap();

        let fresh_outputs = r#"[{"format":"mp4","url":"https://fresh.example/output"}]"#;
        let retried = retry_with_refs(&pool, id, "https://fresh.example/source", fresh_outputs)
            .await
            .unwrap();
        assert!(retried);

        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "pending");
        assert_eq!(row.attempts, 0);
        assert_eq!(row.progress, 0);
        assert!(row.claimed_by.is_none());
        assert!(row.claimed_at.is_none());
        assert!(row.last_error.is_none());
        assert!(row.error_log.is_none());
        assert_eq!(
            row.download_url.as_deref(),
            Some("https://fresh.example/source")
        );
        assert_eq!(row.outputs_json.as_deref(), Some(fresh_outputs));
        assert_eq!(row.media_filename, "video/clip.mp4");
        assert_eq!(row.backend, "archive");
        assert_eq!(row.kind, "video");
        assert_eq!(row.quality, 80);
        assert_eq!(row.params_json.as_deref(), Some(params));
    }

    #[tokio::test]
    async fn retry_with_refs_leaves_nonfailed_and_missing_jobs_unchanged() {
        let pool = init_in_memory().await.unwrap();
        let id = enqueue_simple(&pool).await;

        let retried = retry_with_refs(
            &pool,
            id,
            "/fresh-source",
            r#"[{"format":"avif","url":"/fresh-output"}]"#,
        )
        .await
        .unwrap();
        assert!(!retried);
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "pending");
        assert_eq!(row.download_url.as_deref(), Some("/media-cap/r"));
        assert_eq!(
            row.outputs_json.as_deref(),
            Some(r#"[{"format":"avif","url":"/media-cap/w"}]"#)
        );

        let retried = retry_with_refs(
            &pool,
            404,
            "/fresh-source",
            r#"[{"format":"avif","url":"/fresh-output"}]"#,
        )
        .await
        .unwrap();
        assert!(!retried);
    }
}
