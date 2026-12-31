//! Heavy media-encoding job queue. The main process enqueues; the
//! standalone `baitai` worker claims and processes. Claiming is atomic
//! (no double-claim) and lease-based (a worker that dies mid-job lets the job
//! be reclaimed after `lease_secs`). Renewing progress keeps the lease so a
//! slow job isn't stolen while genuinely in flight.
//!
//! Jobs enter the queue only through [`admit`], and act only through a
//! [`LiveClaim`], both of which check the authority fence (`fence.rs`). The
//! unchecked queue writes are private to this crate:
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::enqueue;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::enqueue_attributed;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::enqueue_with_refs;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::enqueue_with_refs_in;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::set_progress;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::mark_done;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::mark_failed;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::baitai_jobs::mark_failed_detailed;
//! ```

use anyhow::Result;

use super::Pool;

mod admit;
mod fence;
mod hub;
mod live_claim;
pub(crate) mod video_variants;

pub use live_claim::{Failure, LiveClaim, Presented, claim_digest};

pub use admit::{
    Admission, Admit, JobRoute, Revocation, SUBMIT_KEY_IN_FLIGHT_LIMIT, UPLOADER_IN_FLIGHT_LIMIT,
    admit,
};
pub use hub::{HubEnd, end_hub_record, find_by_hub_job_id, prove_hub_record, set_hub_job_id};

/// The authority a job was queued under, read back from its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobAuthority {
    /// A site administrator's manual encode, render or retry, or the encode of
    /// a video they moved.
    Admin(i64),
    /// The follow-up encode of a user's upload.
    Uploader(i64),
    /// A control-plane submit key.
    SubmitKey(i64),
    /// Work with no requesting account, such as an upload through the global
    /// API token.
    System,
}

impl JobAuthority {
    /// `(created_by, created_by_key)` as stored.
    pub(crate) fn creator_columns(self) -> (Option<i64>, Option<i64>) {
        match self {
            Self::Admin(user) | Self::Uploader(user) => (Some(user), None),
            Self::SubmitKey(key) => (None, Some(key)),
            Self::System => (None, None),
        }
    }
}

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
    /// Source read-cap URL stored by earlier releases. Capabilities are now
    /// minted per claim and never stored; cancel still revokes these.
    pub download_url: Option<String>,
    /// Output write caps (a JSON array of `{format,url}`) stored by earlier
    /// releases; see `download_url`.
    pub outputs_json: Option<String>,
    /// Source revision the job was queued for; `None` for legacy rows.
    pub source_version: Option<String>,
    /// Stored authority kind: `admin`, `uploader`, `submit_key` or `system`.
    pub authority: String,
    /// Id of the remote hub job this row mirrors.
    pub hub_job_id: Option<String>,
    /// The job was admitted for a remote hub. Local workers never claim it.
    pub hub_routed: bool,
}

impl JobRow {
    /// The authority this job acts under. `None` for an unknown stored value
    /// or one that does not match the creator columns: such a job is refused,
    /// never given a default.
    pub fn authority(&self) -> Option<JobAuthority> {
        match (
            self.authority.as_str(),
            self.created_by,
            self.created_by_key,
        ) {
            ("admin", Some(user), None) => Some(JobAuthority::Admin(user)),
            ("uploader", Some(user), None) => Some(JobAuthority::Uploader(user)),
            ("submit_key", None, Some(key)) => Some(JobAuthority::SubmitKey(key)),
            ("system", None, None) => Some(JobAuthority::System),
            _ => None,
        }
    }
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
/// How many ended jobs are kept for each creator: the newest, by id.
pub const MAX_TERMINAL_JOBS_PER_CREATOR: i64 = 1000;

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
/// better-compressed variant. The latest successful job per filename wins.
/// Selection survives diagnostic pruning and requires the current source revision.
pub async fn video_variant_manifest(
    pool: &Pool,
) -> Result<std::collections::HashMap<String, bool>> {
    video_variants::manifest(pool).await
}

/// The entry of [`video_variant_manifest`] for the video `filename`.
pub async fn video_variant(pool: &Pool, filename: &str) -> Result<Option<bool>> {
    video_variants::of_video(pool, filename).await
}

/// Insert a pending job with no attribution, bypassing [`admit`]. Fixtures only.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn enqueue(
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

/// Insert a pending job attributed to `created_by`, bypassing [`admit`]. Fixtures only.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn enqueue_attributed(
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

/// Insert a pending job, optionally carrying capability refs as earlier
/// releases stored them (`download_url`, `outputs_json`), bypassing [`admit`].
///
/// `created_by` is a Sakka USER id (basis for the per-user upload quota);
/// `created_by_key` is a baitai SUBMIT-KEY id (basis for the per-key control-plane
/// ceiling). They index separate id spaces and must not be conflated.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn enqueue_with_refs(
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

/// Insert a job under a caller-held write transaction, bypassing [`admit`].
/// The authority is inferred from the creator columns. Fixtures only.
#[cfg(any(test, feature = "test-support"))]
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
    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_jobs
            (media_filename, space, backend, kind, quality, params_json, status, progress, attempts, created_at, created_by, created_by_key, download_url, outputs_json, source_version, authority)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending', 0, 0, $7, $8, $9, $10, $11, (SELECT version FROM media_versions WHERE filename=$1),
                 CASE WHEN $9 IS NOT NULL THEN 'submit_key' WHEN $8 IS NULL THEN 'system' ELSE 'uploader' END)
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

/// How many queued jobs whose creator lost its authority one claim fails.
const CREATOR_REVOKED_BATCH: i64 = 50;
/// The error a job gets when it fails at claim because its creator lost the
/// authority it was queued under.
pub const CREATOR_REVOKED: &str = "creator no longer authorized";

/// Atomically claim the oldest job `token_id` may work on. A job is claimable
/// if it is `pending`, or `processing` but its lease expired
/// (`claimed_at < now - lease_secs`), and it is not a hub mirror row. The
/// worker credential must be a current `baitai` token of a site admin who can
/// read the job's source, and the job's creator must still hold its authority.
///
/// In the same transaction, up to [`CREATOR_REVOKED_BATCH`] of the oldest
/// claimable jobs whose creator no longer holds its authority are marked
/// failed with [`CREATOR_REVOKED`], so they do not wait in the queue forever.
/// A job the worker's owner cannot read stays queued for another worker.
///
/// `kinds` filters to only jobs whose `kind` column is in the given list.
/// An empty `kinds` slice claims any kind (back-compat).
pub async fn claim_next(
    pool: &Pool,
    token_id: i64,
    lease_secs: i64,
    kinds: &[String],
) -> Result<Option<LiveClaim>> {
    let now = sakka_content::dates::now_seconds();
    let cutoff = now - lease_secs;
    let claimable = "(j.status = 'pending'
        OR (j.status = 'processing' AND j.claimed_at IS NOT NULL AND j.claimed_at < $1))
        AND j.hub_routed = FALSE";
    #[cfg(feature = "postgres")]
    let skip_locked = "FOR UPDATE SKIP LOCKED";
    #[cfg(feature = "sqlite")]
    let skip_locked = "";

    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(crate::sq(&format!(
        "UPDATE baitai_jobs
            SET status = 'failed', last_error = $2, completed_at = $4,
                claimed_by = NULL, claimed_at = NULL, claim_token = NULL
          WHERE id IN (
              SELECT j.id FROM baitai_jobs j
               WHERE {claimable} AND NOT {creator}
               ORDER BY j.created_at, j.id
               LIMIT $3 {skip_locked})",
        creator = fence::creator(),
    )))
    .bind(cutoff)
    .bind(CREATOR_REVOKED)
    .bind(CREATOR_REVOKED_BATCH)
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut **tx)
    .await?;

    // Placeholders for `kind IN (...)` continue after the five fixed binds.
    let kind_clause = if kinds.is_empty() {
        String::new()
    } else {
        let ph: Vec<String> = (0..kinds.len()).map(|i| format!("${}", i + 6)).collect();
        format!(" AND j.kind IN ({})", ph.join(", "))
    };
    // SQLite serializes writers, so the subquery claim is race-free. PostgreSQL
    // needs FOR UPDATE SKIP LOCKED so two polling workers never select one row.
    let sql = format!(
        "UPDATE baitai_jobs
            SET status = 'processing', progress = 0, claimed_by = $2, claimed_at = $3, claim_token = $4
          WHERE id = (
              SELECT j.id FROM baitai_jobs j
               WHERE {claimable}{kind_clause}
                 AND {worker} AND {creator}
               ORDER BY j.created_at, j.id
               LIMIT 1 {skip_locked})
          RETURNING *",
        worker = fence::worker("$2", "$5"),
        creator = fence::creator(),
    );
    use rand::RngExt;
    let claim: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    let mut query = sqlx::query_as::<_, JobRow>(crate::sq(&sql))
        .bind(cutoff)
        .bind(token_id)
        .bind(now)
        .bind(&claim)
        .bind(now);
    for k in kinds {
        query = query.bind(k);
    }
    let row = query.fetch_optional(&mut **tx).await?;
    tx.commit().await?;
    Ok(row.map(|job| LiveClaim::claimed(pool, job, token_id, claim)))
}

/// Update progress and renew the lease without a claim. Fixtures only.
#[cfg(test)]
pub(crate) async fn set_progress(pool: &Pool, id: i64, percent: i64) -> Result<()> {
    renew(pool, id, percent, None).await?;
    Ok(())
}

/// Update progress and renew the lease of a processing job. With a claimant,
/// only while the claim is live.
async fn renew(pool: &Pool, id: i64, percent: i64, claimant: Option<(i64, &str)>) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let guard = claimant
        .map(|_| format!(" AND {}", fence::live_row("$3", "$4", "$5", "$6")))
        .unwrap_or_default();
    let mut tx = crate::begin_write(pool).await?;
    if let Some((token, _)) = claimant {
        fence::hold_worker(&mut tx, token).await?;
    }
    let mut query = sqlx::query(crate::sq(&format!(
        "UPDATE baitai_jobs SET progress=$1, claimed_at=$2
          WHERE id=$6 AND status='processing'{guard}"
    )))
    .bind(percent)
    .bind(now);
    match claimant {
        Some((token, claim)) => query = query.bind(token).bind(claim).bind(now).bind(id),
        None => query = query.bind(0_i64).bind("").bind(now).bind(id),
    }
    let changed = query.execute(&mut **tx).await?.rows_affected() == 1;
    tx.commit().await?;
    Ok(changed)
}

/// Mark a processing job done without a claim. Fixtures only.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    finish(pool, id, None).await?;
    Ok(())
}

/// Move a processing job to `done`. With a claimant, only while the claim is
/// live.
async fn finish(pool: &Pool, id: i64, claimant: Option<(i64, &str)>) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let guard = claimant
        .map(|_| format!(" AND {}", fence::live_row("$3", "$4", "$1", "$2")))
        .unwrap_or_default();
    let mut tx = crate::begin_write(pool).await?;
    if let Some((token, _)) = claimant {
        fence::hold_worker(&mut tx, token).await?;
    }
    let (token, claim) = claimant.unwrap_or((0, ""));
    let creator = sqlx::query_as::<_, (Option<i64>, Option<i64>, String)>(crate::sq(&format!(
        "UPDATE baitai_jobs SET status='done', progress=100, completed_at=$1
          WHERE id=$2 AND status='processing'{guard}
          RETURNING created_by, created_by_key, kind"
    )))
    .bind(now)
    .bind(id)
    .bind(token)
    .bind(claim)
    .fetch_optional(&mut **tx)
    .await?;
    if creator.as_ref().is_some_and(|(_, _, kind)| kind == "video") {
        video_variants::record_completed_in(&mut tx, id).await?;
    }
    tx.commit().await?;
    if let Some((user, key, _)) = creator {
        prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(creator.is_some())
}

/// Record a failure without a claim. Fixtures only.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn mark_failed_detailed(
    pool: &Pool,
    id: i64,
    summary: &str,
    stage: &str,
    exit_code: Option<i64>,
    log_tail: &str,
    max_attempts: i64,
) -> Result<()> {
    let failure = Failure {
        summary,
        stage,
        exit_code,
        log: log_tail,
        max_attempts,
    };
    record_failure(pool, id, &failure, None).await?;
    Ok(())
}

/// Record a failure with full diagnostics. Increments `attempts`; requeues to
/// `pending` (clearing the claim) until `max_attempts` is reached, after which
/// the job is terminal `failed`. Also appends one `AttemptFailure` to the job's
/// `error_log` JSON array (kept to the last `ERROR_LOG_MAX_ENTRIES`; each `log`
/// capped to `ERROR_LOG_MAX_LOG_BYTES` bytes, keeping the tail). No-op unless
/// the job is `processing` and, with a claimant, its claim is live.
async fn record_failure(
    pool: &Pool,
    id: i64,
    failure: &Failure<'_>,
    claimant: Option<(i64, &str)>,
) -> Result<bool> {
    let mut tx = crate::begin_write(pool).await?;
    if let Some((token, _)) = claimant {
        fence::hold_worker(&mut tx, token).await?;
    }
    let row = sqlx::query_as::<_, JobRow>(crate::sq("SELECT * FROM baitai_jobs WHERE id=$1"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(row) = row.filter(|row| row.status == "processing") else {
        return Ok(false);
    };
    let attempt = row.attempts + 1;
    let summary: String = failure
        .summary
        .chars()
        .take(MAX_FAILURE_SUMMARY_CHARS)
        .collect();

    // Append to the existing array (parse or start empty), cap log + entries.
    let mut entries: Vec<AttemptFailure> = row
        .error_log
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let mut log = failure.log.to_string();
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
        at: sakka_content::dates::now_seconds(),
        stage: failure
            .stage
            .chars()
            .take(MAX_FAILURE_STAGE_CHARS)
            .collect(),
        exit_code: failure.exit_code,
        summary: summary.clone(),
        log,
    });
    if entries.len() > ERROR_LOG_MAX_ENTRIES {
        entries.drain(0..entries.len() - ERROR_LOG_MAX_ENTRIES);
    }
    let error_log_json = serde_json::to_string(&entries)?;

    let guard = claimant
        .map(|_| format!(" AND {}", fence::live_row("$6", "$7", "$5", "$4")))
        .unwrap_or_default();
    let update = sqlx::query(crate::sq(&format!(
        "UPDATE baitai_jobs
            SET attempts = attempts + 1,
                last_error = $1,
                error_log = $2,
                status = CASE WHEN attempts + 1 >= $3 THEN 'failed' ELSE 'pending' END,
                completed_at = CASE WHEN attempts + 1 >= $3 THEN $5 ELSE NULL END,
                claimed_by = NULL,
                claimed_at = NULL,
                claim_token = NULL
          WHERE id = $4 AND status='processing'{guard}"
    )))
    .bind(&summary)
    .bind(&error_log_json)
    .bind(failure.max_attempts)
    .bind(id)
    .bind(sakka_content::dates::now_seconds());
    let update = match claimant {
        Some((token, claim)) => update.bind(token).bind(claim),
        None => update,
    };
    let changed = update.execute(&mut **tx).await?.rows_affected() == 1;
    tx.commit().await?;
    if changed && attempt >= failure.max_attempts {
        prune_terminal_for_creator(pool, row.created_by, row.created_by_key).await?;
    }
    Ok(changed)
}

/// Record a failure without a claim. Fixtures only.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn mark_failed(
    pool: &Pool,
    id: i64,
    error: &str,
    max_attempts: i64,
) -> Result<()> {
    mark_failed_detailed(pool, id, error, "encode", None, "", max_attempts).await
}

/// Whether `user_id` can read `media_filename` under the fence's `REACH`, the
/// SQL copy of the media read rule. Exposed so the engine can test that it
/// agrees with that rule.
pub async fn reaches(pool: &Pool, user_id: i64, media_filename: &str) -> Result<bool> {
    let space = sakka_content::media_scope::scoped_prefix(media_filename);
    let reachable = sqlx::query_scalar::<_, bool>(crate::sq(&format!(
        "SELECT {} FROM (SELECT CAST($2 AS TEXT) AS media_filename, CAST($3 AS TEXT) AS space) j",
        fence::reach("$1")
    )))
    .bind(user_id)
    .bind(media_filename)
    .bind(space)
    .fetch_one(pool)
    .await?;
    Ok(reachable)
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
    let mut tx = crate::begin_write(pool).await?;
    let creator = sqlx::query_as::<_, (Option<i64>, Option<i64>)>(crate::sq(
        "UPDATE baitai_jobs
            SET status='canceled', completed_at=$2, claimed_by=NULL, claimed_at=NULL, claim_token=NULL
          WHERE id=$1 AND status IN ('pending','processing') RETURNING created_by, created_by_key",
    ))
    .bind(id)
    .bind(sakka_content::dates::now_seconds())
    .fetch_optional(&mut **tx)
    .await?;
    tx.commit().await?;
    if let Some((user, key)) = creator {
        prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(creator.is_some())
}

#[cfg(test)]
mod tests;
