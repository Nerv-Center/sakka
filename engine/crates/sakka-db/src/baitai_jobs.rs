//! Heavy media-encoding job queue. The main process enqueues; the
//! standalone `baitai` worker claims and processes. Claiming is atomic
//! (no double-claim) and lease-based (a worker that dies mid-job lets the job
//! be reclaimed after `lease_secs`). `set_progress` renews the lease so a slow
//! job isn't stolen while genuinely in flight.

use anyhow::Result;

use super::Pool;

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
    /// User that queued this job, if it came from an interactive request.
    pub created_by: Option<i64>,
    /// Submit key that owns this job, if it came through the control plane.
    pub created_by_key: Option<i64>,
    /// Submit-time source read-cap URL; `None` for legacy rows minted at claim.
    pub download_url: Option<String>,
    /// Submit-time outputs as a JSON array of `{format,url}` write caps; `None`
    /// for legacy rows minted at claim.
    pub outputs_json: Option<String>,
}

/// One per-attempt failure record stored in `error_log` as a JSON array.
/// Defined in `baitai_types` (the shared admin-wire-contract crate) and
/// re-exported here so this storage code and `BaitaiJobView.error_log` share
/// one definition instead of two structs kept in sync by hand.
pub use baitai_types::AttemptFailure;

const ERROR_LOG_MAX_ENTRIES: usize = 5;
const ERROR_LOG_MAX_LOG_BYTES: usize = 8 * 1024;
const MAX_FAILURE_STAGE_CHARS: usize = 64;
const MAX_FAILURE_SUMMARY_CHARS: usize = 2000;
const MAX_TERMINAL_JOBS_PER_CREATOR: i64 = 1000;

/// Retain bounded diagnostics for each creator cohort; active jobs are never deleted.
async fn prune_terminal_for_creator(
    pool: &Pool,
    created_by: Option<i64>,
    created_by_key: Option<i64>,
) -> Result<()> {
    if let Some(key) = created_by_key {
        sqlx::query(crate::sq(
            "DELETE FROM baitai_jobs
             WHERE created_by_key=$1 AND status IN ('done', 'failed', 'canceled')
               AND id NOT IN (
                 SELECT id FROM baitai_jobs
                  WHERE created_by_key=$2 AND status IN ('done', 'failed', 'canceled')
                  ORDER BY id DESC LIMIT $3)",
        ))
        .bind(key)
        .bind(key)
        .bind(MAX_TERMINAL_JOBS_PER_CREATOR)
        .execute(pool)
        .await?;
    }
    if let Some(user) = created_by {
        sqlx::query(crate::sq(
            "DELETE FROM baitai_jobs
             WHERE created_by=$1 AND status IN ('done', 'failed', 'canceled')
               AND id NOT IN (
                 SELECT id FROM baitai_jobs
                  WHERE created_by=$2 AND status IN ('done', 'failed', 'canceled')
                  ORDER BY id DESC LIMIT $3)",
        ))
        .bind(user)
        .bind(user)
        .bind(MAX_TERMINAL_JOBS_PER_CREATOR)
        .execute(pool)
        .await?;
    }
    if created_by.is_none() && created_by_key.is_none() {
        sqlx::query(crate::sq(
            "DELETE FROM baitai_jobs
             WHERE created_by IS NULL AND created_by_key IS NULL
               AND status IN ('done', 'failed', 'canceled')
               AND id NOT IN (
                 SELECT id FROM baitai_jobs
                  WHERE created_by IS NULL AND created_by_key IS NULL
                    AND status IN ('done', 'failed', 'canceled')
                  ORDER BY id DESC LIMIT $1)",
        ))
        .bind(MAX_TERMINAL_JOBS_PER_CREATOR)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// For each video that has a completed encode job, whether an AV1 variant exists
/// (the value); a normalized H.264 MP4 always exists for any returned key, since
/// a `done` video job guarantees every listed variant was produced and uploaded.
/// The site builder uses this to emit AV1/MP4 `<source>` elements preferring the
/// better-compressed variant. The latest job per filename wins, so it reflects
/// the current encode settings.
pub async fn video_variant_manifest(
    pool: &Pool,
) -> Result<std::collections::HashMap<String, bool>> {
    let rows = sqlx::query_as::<_, (String, Option<String>)>(crate::sq(
        "SELECT media_filename, params_json FROM baitai_jobs \
         WHERE kind = 'video' AND status = 'done' ORDER BY created_at, id",
    ))
    .fetch_all(pool)
    .await?;

    let mut map = std::collections::HashMap::new();
    for (filename, params_json) in rows {
        let params = params_json
            .as_deref()
            .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok());
        // One-off encodes have distinct output identities and are never an
        // implicit change to the public site's automatic variant selection.
        if params.as_ref().is_some_and(|p| {
            p.get(baitai_types::encoding::ENCODING_METADATA_KEY)
                .is_some()
        }) {
            continue;
        }
        let av1 = params
            .as_ref()
            .and_then(|v| v.get("av1").and_then(|b| b.as_bool()))
            .unwrap_or(false);
        map.insert(filename, av1); // newer rows overwrite older
    }
    Ok(map)
}

/// Enqueue a pending job with no user attribution. Returns the new job id.
pub async fn enqueue(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
) -> Result<i64> {
    enqueue_attributed(
        pool,
        media_filename,
        space,
        backend,
        kind,
        quality,
        params_json,
        None,
    )
    .await
}

/// Enqueue a pending job attributed to `created_by` (the requesting user), so
/// per-user quotas can bound queue/worker flooding. Returns the new job id.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_attributed(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
) -> Result<i64> {
    enqueue_with_refs(
        pool,
        media_filename,
        space,
        backend,
        kind,
        quality,
        params_json,
        created_by,
        None,
        None,
        None,
    )
    .await
}

/// Enqueue a job carrying pre-minted capability refs (submit-time minting):
/// `download_url` is the source read-cap URL and `outputs_json` is a JSON array
/// of `{format,url}` write caps. `next_job` relays these instead of minting at
/// claim. Both `None` reproduces the legacy claim-time path.
///
/// `created_by` is a Sakka USER id (basis for the per-user upload quota);
/// `created_by_key` is a baitai SUBMIT-KEY id (basis for the per-key control-plane
/// ceiling). They index separate id spaces and must not be conflated.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_with_refs(
    pool: &Pool,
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
    let mut tx = crate::begin_write(pool).await?;
    let id = enqueue_with_refs_in(
        &mut tx,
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
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Insert a job under a caller-held write transaction.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn enqueue_with_refs_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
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
    let now = chrono::Utc::now().timestamp();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_jobs
            (media_filename, space, backend, kind, quality, params_json, status, progress, attempts, created_at, created_by, created_by_key, download_url, outputs_json)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending', 0, 0, $7, $8, $9, $10, $11)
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
    .bind(created_by_key)
    .bind(download_url)
    .bind(outputs_json)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

/// Count a user's not-yet-finished jobs (pending or processing). Basis for the
/// per-user enqueue quota that bounds queue/worker flooding.
pub async fn count_pending_for_user(pool: &Pool, user_id: i64) -> Result<i64> {
    let n = sqlx::query_scalar::<_, i64>(crate::sq(
        "SELECT COUNT(*) FROM baitai_jobs \
         WHERE created_by = $1 AND status IN ('pending', 'processing')",
    ))
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

const COUNT_PENDING_FOR_CREATOR_KEY: &str = "SELECT COUNT(*) FROM baitai_jobs WHERE created_by_key = $1 AND status IN ('pending', 'processing')";

/// Count a submit KEY's not-yet-finished jobs (pending or processing). Basis for
/// the per-submit-key control-plane ceiling that bounds queue/disk growth from a
/// single (possibly leaked) key. `key_id` is a `baitai_api_keys` id — a separate
/// id space from `created_by` (a Sakka user id), so this never cross-counts with
/// [`count_pending_for_user`]. Backed by the `(created_by_key, status)` index.
pub async fn count_pending_for_creator_key(pool: &Pool, key_id: i64) -> Result<i64> {
    let n = sqlx::query_scalar::<_, i64>(crate::sq(COUNT_PENDING_FOR_CREATOR_KEY))
        .bind(key_id)
        .fetch_one(pool)
        .await?;
    Ok(n)
}

/// Count a key's pending jobs under the key-locked acceptance transaction.
pub(crate) async fn count_pending_for_creator_key_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    key_id: i64,
) -> Result<i64> {
    let n = sqlx::query_scalar::<_, i64>(crate::sq(COUNT_PENDING_FOR_CREATOR_KEY))
        .bind(key_id)
        .fetch_one(&mut **tx)
        .await?;
    Ok(n)
}

/// Atomically claim the oldest claimable job for `token_id`. A job is
/// claimable if it is `pending`, or `processing` but its lease expired
/// (`claimed_at < now - lease_secs`). Returns `None` if nothing is claimable.
///
/// `kinds` filters to only jobs whose `kind` column is in the given list.
/// An empty `kinds` slice claims any kind (back-compat).
pub async fn claim_next(
    pool: &Pool,
    token_id: i64,
    lease_secs: i64,
    kinds: &[String],
) -> Result<Option<JobRow>> {
    let now = chrono::Utc::now().timestamp();
    let cutoff = now - lease_secs;

    // Build an optional `AND kind IN ($5, $6, …)` clause when kinds is non-empty.
    // Placeholders continue from $5 so the four fixed binds are
    // unaffected regardless of how many kinds are supplied.
    let kind_clause = if kinds.is_empty() {
        String::new()
    } else {
        let ph: Vec<String> = (0..kinds.len()).map(|i| format!("${}", i + 5)).collect();
        format!(" AND kind IN ({})", ph.join(", "))
    };

    // Atomicity is reasoning-backed (single UPDATE...RETURNING; SQLite serializes
    // writers, Postgres uses FOR UPDATE SKIP LOCKED), not covered by a concurrency
    // test — the test pools are single-connection by convention.
    // SQLite serializes writers (WAL + busy_timeout), so the subquery-claim is
    // race-free. Postgres needs FOR UPDATE SKIP LOCKED so two workers polling
    // concurrently never select the same row.
    #[cfg(feature = "sqlite")]
    let sql = format!(
        "UPDATE baitai_jobs
            SET status='processing', claimed_by=$1, claimed_at=$2, claim_token=$3
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE (status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $4)){}
               ORDER BY created_at, id
               LIMIT 1)
          RETURNING *",
        kind_clause,
    );
    #[cfg(feature = "postgres")]
    let sql = format!(
        "UPDATE baitai_jobs
            SET status='processing', claimed_by=$1, claimed_at=$2, claim_token=$3
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE (status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $4)){}
               ORDER BY created_at, id
               FOR UPDATE SKIP LOCKED
               LIMIT 1)
          RETURNING *",
        kind_clause,
    );

    use rand::RngExt;
    let token: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    let mut query = sqlx::query_as::<_, JobRow>(sqlx::AssertSqlSafe(sql))
        .bind(token_id)
        .bind(now)
        .bind(token)
        .bind(cutoff);
    for k in kinds {
        query = query.bind(k);
    }
    let row = query.fetch_optional(pool).await?;
    Ok(row)
}

/// Update progress and renew the lease (so a slow but live job isn't reclaimed).
/// No-op if the job is not currently `processing`.
pub async fn set_progress(pool: &Pool, id: i64, percent: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq(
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

/// Renew only the current lease held by an active admin-owned baitai token.
pub async fn set_progress_claimed(
    pool: &Pool,
    id: i64,
    worker: i64,
    claim_token: &str,
    percent: i64,
) -> Result<bool> {
    let now = chrono::Utc::now().timestamp();
    let result = sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET progress=$1, claimed_at=$2
          WHERE id=$3 AND status='processing' AND claimed_by=$4 AND claim_token=$5
            AND EXISTS (SELECT 1 FROM api_tokens t JOIN users u ON u.id=t.user_id
                         WHERE t.id=$6 AND t.scope='baitai' AND u.role='admin'
                           AND (t.expires_at IS NULL OR t.expires_at > $7))",
    ))
    .bind(percent)
    .bind(now)
    .bind(id)
    .bind(worker)
    .bind(claim_token)
    .bind(worker)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Mark a job done.
pub async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let creator = sqlx::query_as::<_, (Option<i64>, Option<i64>)>(crate::sq(
        "UPDATE baitai_jobs SET status='done', progress=100, completed_at=$1
          WHERE id=$2 AND status='processing' RETURNING created_by, created_by_key",
    ))
    .bind(now)
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if let Some((user, key)) = creator {
        prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(())
}

/// Complete only the current claim held by an active worker token.
pub async fn mark_done_claimed(
    pool: &Pool,
    id: i64,
    worker: i64,
    claim_token: &str,
) -> Result<bool> {
    let now = chrono::Utc::now().timestamp();
    let creator = sqlx::query_as::<_, (Option<i64>, Option<i64>)>(crate::sq(
        "UPDATE baitai_jobs SET status='done', progress=100, completed_at=$1
          WHERE id=$2 AND status='processing' AND claimed_by=$3 AND claim_token=$4
            AND EXISTS (SELECT 1 FROM api_tokens t JOIN users u ON u.id=t.user_id
                         WHERE t.id=$5 AND t.scope='baitai' AND u.role='admin'
                           AND (t.expires_at IS NULL OR t.expires_at > $6))
          RETURNING created_by, created_by_key",
    ))
    .bind(now)
    .bind(id)
    .bind(worker)
    .bind(claim_token)
    .bind(worker)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    if let Some((user, key)) = creator {
        prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(creator.is_some())
}

/// Record a failure with full diagnostics. Increments `attempts`; requeues to
/// `pending` (clearing the claim) until `max_attempts` is reached, after which
/// the job is terminal `failed`. Also appends one `AttemptFailure` to the job's
/// `error_log` JSON array (kept to the last `ERROR_LOG_MAX_ENTRIES`; each `log`
/// capped to `ERROR_LOG_MAX_LOG_BYTES` bytes, keeping the tail). No-op if the
/// job is not `processing`.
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

/// Record failure only for the current claim held by an active worker token.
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
    // 1. Load the job; no-op unless it is currently 'processing' (mirrors mark_failed's guard).
    let Some(row) = get(pool, id).await? else {
        return Ok(false);
    };
    if row.status != "processing"
        || claimant.is_some_and(|(worker, token)| {
            row.claimed_by != Some(worker) || row.claim_token.as_deref() != Some(token)
        })
    {
        return Ok(false);
    }
    let attempt = row.attempts + 1;
    let summary: String = summary.chars().take(MAX_FAILURE_SUMMARY_CHARS).collect();

    // 2. Append to the existing array (parse or start empty), cap log + entries.
    let mut entries: Vec<AttemptFailure> = row
        .error_log
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();

    let mut log = log_tail.to_string();
    if log.len() > ERROR_LOG_MAX_LOG_BYTES {
        // Keep the TAIL (the error is usually at the end), on a char boundary.
        let start = log.len() - ERROR_LOG_MAX_LOG_BYTES;
        let start = (start..log.len())
            .find(|i| log.is_char_boundary(*i))
            .unwrap_or(log.len());
        log = log[start..].to_string();
    }

    entries.push(AttemptFailure {
        attempt,
        at: chrono::Utc::now().timestamp(),
        stage: stage.chars().take(MAX_FAILURE_STAGE_CHARS).collect(),
        exit_code,
        summary: summary.clone(),
        log,
    });

    if entries.len() > ERROR_LOG_MAX_ENTRIES {
        entries.drain(0..entries.len() - ERROR_LOG_MAX_ENTRIES);
    }

    let error_log_json = serde_json::to_string(&entries)?;

    // 3. Same transition as mark_failed, plus error_log; guarded on processing.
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
            AND EXISTS (SELECT 1 FROM api_tokens t JOIN users u ON u.id=t.user_id
                         WHERE t.id=$7 AND t.scope='baitai' AND u.role='admin'
                           AND (t.expires_at IS NULL OR t.expires_at > $8))"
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
    let mut query = sqlx::query(crate::sq(sql))
        .bind(&summary)
        .bind(&error_log_json)
        .bind(max_attempts)
        .bind(id);
    if let Some((worker, token)) = claimant {
        query = query
            .bind(worker)
            .bind(token)
            .bind(worker)
            .bind(chrono::Utc::now().timestamp());
    }
    let changed = query.execute(pool).await?.rows_affected() == 1;
    if changed && attempt >= max_attempts {
        prune_terminal_for_creator(pool, row.created_by, row.created_by_key).await?;
    }
    Ok(changed)
}

/// Record a failure. Increments `attempts`; requeues to `pending` (clearing the
/// claim) until `max_attempts` is reached, after which the job is terminal
/// `failed`. Delegates to `mark_failed_detailed` with stage="encode".
pub async fn mark_failed(pool: &Pool, id: i64, error: &str, max_attempts: i64) -> Result<()> {
    mark_failed_detailed(pool, id, error, "encode", None, "", max_attempts).await
}

/// Fetch one job by id.
pub async fn get(pool: &Pool, id: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(crate::sq("SELECT * FROM baitai_jobs WHERE id=$1"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

/// Return only a job owned by this submit key. Jobs without an owning submit
/// key remain visible to the admin and worker APIs, not the submit API.
pub async fn get_for_creator_key(pool: &Pool, id: i64, key_id: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(crate::sq(
        "SELECT * FROM baitai_jobs WHERE id=$1 AND created_by_key=$2",
    ))
    .bind(id)
    .bind(key_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Most recent jobs first (for the admin queue page in a later increment).
pub async fn list_recent(pool: &Pool, limit: i64) -> Result<Vec<JobRow>> {
    let rows = sqlx::query_as::<_, JobRow>(crate::sq(
        "SELECT * FROM baitai_jobs ORDER BY created_at DESC, id DESC LIMIT $1",
    ))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Soft-cancel a pending or processing job (clears the claim; the worker's
/// later writes no-op via the status guards). Returns `true` if a job moved to
/// `canceled` (false for done/failed/canceled/missing). Used by the admin cancel action.
///
/// A *processing* job has no inbound cancellation channel — the worker keeps
/// encoding. Its subsequent `mark_done`/`mark_failed` calls are guarded
/// `WHERE status='processing'`, so they become no-ops and the DB stays
/// `canceled`. Net: the result is discarded and the status is authoritative
/// immediately.
pub async fn cancel(pool: &Pool, id: i64) -> Result<bool> {
    let creator = sqlx::query_as::<_, (Option<i64>, Option<i64>)>(crate::sq(
        "UPDATE baitai_jobs
            SET status='canceled', claimed_by=NULL, claimed_at=NULL, claim_token=NULL
          WHERE id=$1 AND status IN ('pending','processing') RETURNING created_by, created_by_key",
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if let Some((user, key)) = creator {
        prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(creator.is_some())
}

/// Reset a terminally-`failed` job back to `pending` so the worker re-processes
/// it, clearing claim, errors and capability refs. Dispatch requires fresh
/// source-bound refs; use `retry_with_refs` to make that transition atomic.
pub async fn retry(pool: &Pool, id: i64) -> Result<bool> {
    let res = sqlx::query(crate::sq(
        "UPDATE baitai_jobs
            SET status='pending', attempts=0, progress=0,
                claimed_by=NULL, claimed_at=NULL, claim_token=NULL, last_error=NULL, error_log=NULL,
                download_url=NULL, outputs_json=NULL
          WHERE id=$1 AND status='failed'",
    ))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Requeue a failed job with refreshed capability refs in the same write.
/// The caller validates and binds the current source before minting these refs.
pub async fn retry_with_refs(
    pool: &Pool,
    id: i64,
    download_url: &str,
    outputs_json: &str,
) -> Result<bool> {
    retry_with_refs_in(pool, id, download_url, outputs_json).await
}

/// Retry a failed job within the caller's current-authority transaction.
pub async fn retry_with_refs_in<'e, E>(
    executor: E,
    id: i64,
    download_url: &str,
    outputs_json: &str,
) -> Result<bool>
where
    E: sqlx::Executor<'e, Database = crate::Db>,
{
    let result = sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status='pending', attempts=0, progress=0,
         claimed_by=NULL, claimed_at=NULL, claim_token=NULL, last_error=NULL, error_log=NULL,
         download_url=$1, outputs_json=$2 WHERE id=$3 AND status='failed'",
    ))
    .bind(download_url)
    .bind(outputs_json)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

#[cfg(test)]
mod tests;
