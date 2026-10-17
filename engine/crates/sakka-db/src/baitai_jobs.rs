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
    pub created_at: i64,
    pub completed_at: Option<i64>,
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
    .fetch_one(pool)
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

/// Count a submit KEY's not-yet-finished jobs (pending or processing). Basis for
/// the per-submit-key control-plane ceiling that bounds queue/disk growth from a
/// single (possibly leaked) key. `key_id` is a `baitai_api_keys` id — a separate
/// id space from `created_by` (a Sakka user id), so this never cross-counts with
/// [`count_pending_for_user`]. Backed by the `(created_by_key, status)` index.
pub async fn count_pending_for_creator_key(pool: &Pool, key_id: i64) -> Result<i64> {
    let n = sqlx::query_scalar::<_, i64>(crate::sq(
        "SELECT COUNT(*) FROM baitai_jobs \
         WHERE created_by_key = $1 AND status IN ('pending', 'processing')",
    ))
    .bind(key_id)
    .fetch_one(pool)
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

    // Build an optional `AND kind IN ($4, $5, …)` clause when kinds is non-empty.
    // Placeholders continue from $4 so the three fixed binds ($1/$2/$3) are
    // unaffected regardless of how many kinds are supplied.
    let kind_clause = if kinds.is_empty() {
        String::new()
    } else {
        let ph: Vec<String> = (0..kinds.len()).map(|i| format!("${}", i + 4)).collect();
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
            SET status='processing', claimed_by=$1, claimed_at=$2
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE (status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $3)){}
               ORDER BY created_at, id
               LIMIT 1)
          RETURNING *",
        kind_clause,
    );
    #[cfg(feature = "postgres")]
    let sql = format!(
        "UPDATE baitai_jobs
            SET status='processing', claimed_by=$1, claimed_at=$2
          WHERE id = (
              SELECT id FROM baitai_jobs
               WHERE (status='pending'
                  OR (status='processing' AND claimed_at IS NOT NULL AND claimed_at < $3)){}
               ORDER BY created_at, id
               FOR UPDATE SKIP LOCKED
               LIMIT 1)
          RETURNING *",
        kind_clause,
    );

    let mut query = sqlx::query_as::<_, JobRow>(sqlx::AssertSqlSafe(sql))
        .bind(token_id)
        .bind(now)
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

/// Mark a job done.
pub async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status='done', progress=100, completed_at=$1
          WHERE id=$2 AND status='processing'",
    ))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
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
    // 1. Load the job; no-op unless it is currently 'processing' (mirrors mark_failed's guard).
    let Some(row) = get(pool, id).await? else {
        return Ok(());
    };
    if row.status != "processing" {
        return Ok(());
    }
    let attempt = row.attempts + 1;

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
        stage: stage.to_string(),
        exit_code,
        summary: summary.to_string(),
        log,
    });

    if entries.len() > ERROR_LOG_MAX_ENTRIES {
        entries.drain(0..entries.len() - ERROR_LOG_MAX_ENTRIES);
    }

    let error_log_json = serde_json::to_string(&entries)?;

    // 3. Same transition as mark_failed, plus error_log; guarded on processing.
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs
            SET attempts = attempts + 1,
                last_error = $1,
                error_log = $2,
                status = CASE WHEN attempts + 1 >= $3 THEN 'failed' ELSE 'pending' END,
                claimed_by = NULL,
                claimed_at = NULL
          WHERE id = $4 AND status='processing'",
    ))
    .bind(summary)
    .bind(&error_log_json)
    .bind(max_attempts)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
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
    let res = sqlx::query(crate::sq(
        "UPDATE baitai_jobs
            SET status='canceled', claimed_by=NULL, claimed_at=NULL
          WHERE id=$1 AND status IN ('pending','processing')",
    ))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Reset a terminally-`failed` job back to `pending` so the worker re-processes
/// it (clears the claim, error, progress, attempt count, and error log). Returns
/// Cap refs are cleared so the next claim mints fresh URLs from the unchanged
/// snapshot. Returns `true` only if a failed job was reset; never resurrects a `pending`/`processing`/`done` job. Used by the admin retry action.
pub async fn retry(pool: &Pool, id: i64) -> Result<bool> {
    let res = sqlx::query(crate::sq(
        "UPDATE baitai_jobs
            SET status='pending', attempts=0, progress=0,
                claimed_by=NULL, claimed_at=NULL, last_error=NULL, error_log=NULL,
                download_url=NULL, outputs_json=NULL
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
    use crate::test_support::pool as test_database;

    const LEASE: i64 = 600;
    const MAX_ATTEMPTS: i64 = 3;

    /// Drive a job through the real lifecycle to `done`: enqueue → claim → done.
    /// `mark_done` only transitions a `processing` job, so the claim is required.
    async fn enqueue_done(
        pool: &Pool,
        token: i64,
        filename: &str,
        kind: &str,
        params: Option<&str>,
    ) {
        let id = enqueue(pool, filename, None, "local", kind, 0, params)
            .await
            .unwrap();
        let claimed = claim_next(pool, token, LEASE, &[kind.to_string()])
            .await
            .unwrap();
        assert_eq!(
            claimed.as_ref().map(|j| j.id),
            Some(id),
            "claim should grab the new {kind} job"
        );
        mark_done(pool, id).await.unwrap();
    }

    #[tokio::test]
    async fn video_variant_manifest_reflects_done_video_jobs() {
        let pool = test_database().await;
        let token = make_token(&pool, "vvm").await;
        enqueue_done(
            &pool,
            token,
            "a.mp4",
            "video",
            Some(r#"{"av1":true,"crf":23}"#),
        )
        .await;
        enqueue_done(&pool, token, "b.mp4", "video", Some(r#"{"av1":false}"#)).await;
        enqueue_done(&pool, token, "d.png", "avif", None).await;
        // c.mp4 stays pending (never claimed) → must be excluded.
        enqueue(
            &pool,
            "c.mp4",
            None,
            "local",
            "video",
            0,
            Some(r#"{"av1":true}"#),
        )
        .await
        .unwrap();

        let m = video_variant_manifest(&pool).await.unwrap();
        assert_eq!(m.get("a.mp4"), Some(&true), "av1 video → true: {m:?}");
        assert_eq!(m.get("b.mp4"), Some(&false), "non-av1 video → false: {m:?}");
        assert!(!m.contains_key("c.mp4"), "pending video excluded: {m:?}");
        assert!(!m.contains_key("d.png"), "non-video excluded: {m:?}");
        assert_eq!(m.len(), 2);
    }

    #[tokio::test]
    async fn manual_encodes_do_not_replace_automatic_video_publication() {
        let pool = test_database().await;
        let token = make_token(&pool, "manual-manifest").await;
        enqueue_done(&pool, token, "a.mp4", "video", Some(r#"{"av1":false}"#)).await;
        enqueue_done(
            &pool,
            token,
            "a.mp4",
            "video",
            Some(r#"{"av1":true,"_encoding":{"version":1}}"#),
        )
        .await;
        enqueue_done(
            &pool,
            token,
            "b.mp4",
            "video",
            Some(r#"{"av1":true,"_encoding":{"version":1}}"#),
        )
        .await;
        let manifest = video_variant_manifest(&pool).await.unwrap();
        assert_eq!(manifest.get("a.mp4"), Some(&false));
        assert!(!manifest.contains_key("b.mp4"));
    }

    #[tokio::test]
    async fn video_variant_manifest_latest_job_wins() {
        let pool = test_database().await;
        let token = make_token(&pool, "vvm2").await;
        // Re-encoded: first av1=true, then av1=false. The later job (higher id)
        // wins, reflecting the current encode settings.
        enqueue_done(&pool, token, "a.mp4", "video", Some(r#"{"av1":true}"#)).await;
        enqueue_done(&pool, token, "a.mp4", "video", Some(r#"{"av1":false}"#)).await;
        let m = video_variant_manifest(&pool).await.unwrap();
        assert_eq!(m.get("a.mp4"), Some(&false), "latest job wins: {m:?}");
    }

    #[tokio::test]
    async fn encoding_retry_refreshes_capabilities_without_changing_the_snapshot() {
        let pool = test_database().await;
        let token = make_token(&pool, "retry-caps").await;
        let params = r#"{"crf":23,"_encoding":{"variant_id":"stable"}}"#;
        let id = enqueue_with_refs(
            &pool,
            "a.mp4",
            None,
            "local",
            "video",
            80,
            Some(params),
            None,
            None,
            Some("expired-source-cap"),
            Some("expired-output-caps"),
        )
        .await
        .unwrap();
        claim_next(&pool, token, LEASE, &[]).await.unwrap().unwrap();
        mark_failed(&pool, id, "expired capability", 0)
            .await
            .unwrap();
        assert!(retry(&pool, id).await.unwrap());
        let row = get(&pool, id).await.unwrap().unwrap();
        assert!(
            row.download_url.is_none(),
            "claim must mint fresh source capability"
        );
        assert!(
            row.outputs_json.is_none(),
            "claim must mint fresh output capabilities"
        );
        assert_eq!(row.params_json.as_deref(), Some(params));
    }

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
        enqueue(
            pool,
            "blog/photo.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn enqueue_then_claim_transitions_to_processing() {
        let pool = test_database().await;
        let tid = make_token(&pool, "a").await;
        let id = enqueue_one(&pool).await;

        let claimed = claim_next(&pool, tid, LEASE, &[])
            .await
            .unwrap()
            .expect("a job");
        assert_eq!(claimed.id, id);
        assert_eq!(claimed.status, "processing");
        assert_eq!(claimed.claimed_by, Some(tid));
        assert_eq!(claimed.media_filename, "blog/photo.png");
        assert_eq!(claimed.backend, "local");
        assert_eq!(claimed.kind, "avif");
    }

    #[tokio::test]
    async fn claim_returns_none_when_empty() {
        let pool = test_database().await;
        let tid = make_token(&pool, "b").await;
        assert!(claim_next(&pool, tid, LEASE, &[]).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn count_pending_for_user_counts_only_unfinished_attributed_jobs() {
        // Backs the per-user enqueue quota: the count must include a user's
        // pending AND processing (in-flight) jobs, exclude finished ones, and
        // never leak across users or count unattributed/system jobs.
        let pool = test_database().await;
        let token = make_token(&pool, "cpfu").await;

        // created_by has no FK, so arbitrary user ids are fine here.
        const ALICE: i64 = 100;
        const BOB: i64 = 200;

        // Alice: two jobs; Bob: one; plus one unattributed (system) job.
        enqueue_attributed(
            &pool,
            "a1.png",
            None,
            "local",
            "avif",
            80,
            None,
            Some(ALICE),
        )
        .await
        .unwrap();
        enqueue_attributed(
            &pool,
            "a2.png",
            None,
            "local",
            "avif",
            80,
            None,
            Some(ALICE),
        )
        .await
        .unwrap();
        enqueue_attributed(&pool, "b1.png", None, "local", "avif", 80, None, Some(BOB))
            .await
            .unwrap();
        enqueue(&pool, "sys.png", None, "local", "avif", 80, None)
            .await
            .unwrap();

        // Pending jobs count; the unattributed job counts for nobody.
        assert_eq!(count_pending_for_user(&pool, ALICE).await.unwrap(), 2);
        assert_eq!(count_pending_for_user(&pool, BOB).await.unwrap(), 1);
        assert_eq!(count_pending_for_user(&pool, 999).await.unwrap(), 0);

        // Claim the oldest job (Alice's a1) → it becomes 'processing'. An
        // in-flight job still counts: it's tying up a worker.
        let claimed = claim_next(&pool, token, LEASE, &[])
            .await
            .unwrap()
            .expect("a claimable job");
        assert_eq!(
            claimed.media_filename, "a1.png",
            "oldest job (Alice's a1) is claimed first"
        );
        assert_eq!(
            count_pending_for_user(&pool, ALICE).await.unwrap(),
            2,
            "processing (in-flight) still counts toward the quota"
        );

        // Finishing the claimed job drops it from the count.
        mark_done(&pool, claimed.id).await.unwrap();
        assert_eq!(
            count_pending_for_user(&pool, ALICE).await.unwrap(),
            1,
            "done jobs no longer count"
        );
        assert_eq!(
            count_pending_for_user(&pool, BOB).await.unwrap(),
            1,
            "Bob unaffected"
        );
    }

    #[tokio::test]
    async fn count_pending_for_creator_key_counts_in_flight_and_never_cross_counts_users() {
        // Backs the per-submit-key control-plane ceiling. The count must include a
        // key's in-flight (pending + processing) jobs, exclude finished ones, and
        // — crucially — never cross-count with the per-user `created_by` column,
        // since submit-key ids and user ids live in separate id spaces.
        let pool = test_database().await;
        let token = make_token(&pool, "cpfck").await;

        const KEY: i64 = 7;
        const USER_SAME_NUMERIC_ID: i64 = 7; // same number, different id space

        // Two jobs attributed to submit KEY 7 (created_by_key), and one to USER 7
        // (created_by) — the user job must be invisible to the per-key count.
        enqueue_with_refs(
            &pool,
            "k1.png",
            None,
            "local",
            "avif",
            80,
            None,
            None,
            Some(KEY),
            None,
            None,
        )
        .await
        .unwrap();
        enqueue_with_refs(
            &pool,
            "k2.png",
            None,
            "local",
            "avif",
            80,
            None,
            None,
            Some(KEY),
            None,
            None,
        )
        .await
        .unwrap();
        enqueue_attributed(
            &pool,
            "u1.png",
            None,
            "local",
            "avif",
            80,
            None,
            Some(USER_SAME_NUMERIC_ID),
        )
        .await
        .unwrap();

        // Key 7 sees only its own two jobs; the user-7 job is invisible to it, and
        // the per-user count sees only the user job, not the key jobs.
        assert_eq!(count_pending_for_creator_key(&pool, KEY).await.unwrap(), 2);
        assert_eq!(
            count_pending_for_user(&pool, USER_SAME_NUMERIC_ID)
                .await
                .unwrap(),
            1
        );

        // Claim the oldest key job → processing still counts (it ties up a worker).
        let claimed = claim_next(&pool, token, LEASE, &[])
            .await
            .unwrap()
            .expect("a job");
        assert_eq!(claimed.media_filename, "k1.png");
        assert_eq!(
            count_pending_for_creator_key(&pool, KEY).await.unwrap(),
            2,
            "processing (in-flight) still counts toward the ceiling"
        );

        // Finishing it drops it from the count.
        mark_done(&pool, claimed.id).await.unwrap();
        assert_eq!(
            count_pending_for_creator_key(&pool, KEY).await.unwrap(),
            1,
            "done jobs no longer count"
        );
    }

    #[tokio::test]
    async fn enqueue_with_refs_persists_and_legacy_is_null() {
        let pool = test_database().await;
        let id = enqueue_with_refs(
            &pool,
            "blog/cat.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
            Some(7),
            None,
            Some("/media-cap/readcap"),
            Some(r#"[{"format":"avif","url":"/media-cap/writecap"}]"#),
        )
        .await
        .unwrap();
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.download_url.as_deref(), Some("/media-cap/readcap"));
        assert_eq!(
            row.outputs_json.as_deref(),
            Some(r#"[{"format":"avif","url":"/media-cap/writecap"}]"#)
        );

        // The legacy enqueue path leaves the refs NULL (claim-time minting).
        let id2 = enqueue(&pool, "b.png", None, "local", "avif", 80, None)
            .await
            .unwrap();
        let row2 = get(&pool, id2).await.unwrap().unwrap();
        assert!(row2.download_url.is_none());
        assert!(row2.outputs_json.is_none());
    }

    #[tokio::test]
    async fn a_claimed_job_is_not_reclaimed_while_lease_is_fresh() {
        let pool = test_database().await;
        let tid1 = make_token(&pool, "c1").await;
        let tid2 = make_token(&pool, "c2").await;
        enqueue_one(&pool).await;
        let first = claim_next(&pool, tid1, LEASE, &[]).await.unwrap();
        assert!(first.is_some());
        // Second claim finds nothing — the only job is processing with a fresh lease.
        let second = claim_next(&pool, tid2, LEASE, &[]).await.unwrap();
        assert!(
            second.is_none(),
            "fresh-lease processing job must not be reclaimed"
        );
    }

    #[tokio::test]
    async fn a_stale_processing_job_is_reclaimed() {
        let pool = test_database().await;
        let tid1 = make_token(&pool, "d1").await;
        let tid2 = make_token(&pool, "d2").await;
        let id = enqueue_one(&pool).await;
        let _ = claim_next(&pool, tid1, LEASE, &[]).await.unwrap().unwrap();

        // Backdate claimed_at well past the lease window to simulate a dead worker.
        let stale = chrono::Utc::now().timestamp() - LEASE - 100;
        sqlx::query(crate::sq(
            "UPDATE baitai_jobs SET claimed_at=$1 WHERE id=$2",
        ))
        .bind(stale)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();

        let reclaimed = claim_next(&pool, tid2, LEASE, &[])
            .await
            .unwrap()
            .expect("reclaim");
        assert_eq!(reclaimed.id, id);
        assert_eq!(reclaimed.claimed_by, Some(tid2));
    }

    #[tokio::test]
    async fn mark_failed_requeues_until_max_then_fails_terminally() {
        let pool = test_database().await;
        let tid = make_token(&pool, "e").await;
        let id = enqueue_one(&pool).await;

        // Attempt 1 → back to pending.
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "pending");
        assert_eq!(j.attempts, 1);
        assert_eq!(j.last_error.as_deref(), Some("boom"));
        assert!(j.claimed_by.is_none());

        // Attempt 2 → pending. Attempt 3 → terminal failed.
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "failed");
        assert_eq!(j.attempts, 3);
    }

    #[tokio::test]
    async fn mark_done_sets_done_and_progress() {
        let pool = test_database().await;
        let tid = make_token(&pool, "f").await;
        let id = enqueue_one(&pool).await;
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_done(&pool, id).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "done");
        assert_eq!(j.progress, 100);
        assert!(j.completed_at.is_some());
    }

    #[tokio::test]
    async fn set_progress_only_affects_processing_jobs() {
        let pool = test_database().await;
        let tid = make_token(&pool, "g").await;
        let id = enqueue_one(&pool).await;
        // Pending job: set_progress is a no-op.
        set_progress(&pool, id, 50).await.unwrap();
        assert_eq!(get(&pool, id).await.unwrap().unwrap().progress, 0);
        // Processing job: progress sticks.
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        set_progress(&pool, id, 50).await.unwrap();
        assert_eq!(get(&pool, id).await.unwrap().unwrap().progress, 50);
    }

    #[tokio::test]
    async fn enqueue_persists_params_json() {
        let pool = test_database().await;
        let id = enqueue(
            &pool,
            "clip.mp4",
            Some("blog"),
            "local",
            "video",
            0,
            Some("{\"crf\":23}"),
        )
        .await
        .unwrap();
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.params_json.as_deref(), Some("{\"crf\":23}"));
        assert_eq!(row.kind, "video");
    }

    #[tokio::test]
    async fn retry_resets_failed_job_to_pending() {
        let pool = test_database().await;
        let tid = make_token(&pool, "r1").await;
        let id = enqueue_one(&pool).await;

        // Drive to terminal failed (max_attempts=1 means one strike and it's done).
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed(&pool, id, "boom", 1).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(
            j.status, "failed",
            "precondition: job must be terminal failed"
        );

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
        let pool = test_database().await;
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
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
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
        let pool = test_database().await;
        let result = retry(&pool, 9999).await.unwrap();
        assert!(!result, "retry on a missing id must return false");
    }

    // --- Cancel tests ---

    #[tokio::test]
    async fn cancel_pending_job_returns_true_and_marks_canceled() {
        let pool = test_database().await;
        let id = enqueue_one(&pool).await;

        let result = cancel(&pool, id).await.unwrap();
        assert!(result, "cancel on a pending job must return true");

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "canceled");
        assert!(j.claimed_by.is_none(), "claimed_by must be cleared");
        assert!(j.claimed_at.is_none(), "claimed_at must be cleared");
    }

    #[tokio::test]
    async fn cancel_processing_job_returns_true_then_mark_done_is_noop() {
        let pool = test_database().await;
        let tid = make_token(&pool, "cp1").await;
        let id = enqueue_one(&pool).await;

        // Claim it — now processing.
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "processing", "precondition: must be processing");

        // Cancel it.
        let result = cancel(&pool, id).await.unwrap();
        assert!(result, "cancel on a processing job must return true");

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "canceled", "status must be canceled after cancel");
        assert!(j.claimed_by.is_none(), "claimed_by must be cleared");

        // Now mark_done — guarded WHERE status='processing', so it's a no-op.
        mark_done(&pool, id).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(
            j.status, "canceled",
            "mark_done must not override canceled status — guard verified"
        );
    }

    #[tokio::test]
    async fn cancel_done_job_returns_false() {
        let pool = test_database().await;
        let tid = make_token(&pool, "cd1").await;
        let id = enqueue_one(&pool).await;

        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_done(&pool, id).await.unwrap();
        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "done", "precondition: job must be done");

        let result = cancel(&pool, id).await.unwrap();
        assert!(!result, "cancel on a done job must return false");
        assert_eq!(
            get(&pool, id).await.unwrap().unwrap().status,
            "done",
            "done job must remain done"
        );
    }

    #[tokio::test]
    async fn cancel_missing_id_returns_false() {
        let pool = test_database().await;
        let result = cancel(&pool, 9999).await.unwrap();
        assert!(!result, "cancel on a missing id must return false");
    }

    // --- New tests for mark_failed_detailed and error_log ---

    #[tokio::test]
    async fn mark_failed_detailed_appends_ordered_attempts() {
        let pool = test_database().await;
        let tid = make_token(&pool, "mfd1").await;
        let id = enqueue_one(&pool).await;

        // Attempt 1
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed_detailed(&pool, id, "boom 1", "transcode", Some(1), "log one", 5)
            .await
            .unwrap();

        // Attempt 2
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed_detailed(&pool, id, "boom 2", "transcode", Some(2), "log two", 5)
            .await
            .unwrap();

        // Attempt 3
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed_detailed(&pool, id, "boom 3", "transcode", Some(3), "log three", 5)
            .await
            .unwrap();

        let j = get(&pool, id).await.unwrap().unwrap();
        let entries: Vec<AttemptFailure> =
            serde_json::from_str(j.error_log.as_deref().unwrap()).unwrap();

        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].attempt, 1);
        assert_eq!(entries[1].attempt, 2);
        assert_eq!(entries[2].attempt, 3);
        assert_eq!(entries[0].stage, "transcode");
        assert_eq!(entries[0].summary, "boom 1");
        assert_eq!(entries[0].exit_code, Some(1));
        assert_eq!(entries[1].summary, "boom 2");
        assert_eq!(entries[1].exit_code, Some(2));
        assert_eq!(entries[2].summary, "boom 3");
        assert_eq!(entries[2].exit_code, Some(3));
        assert!(entries[0].at > 0);
        assert!(entries[1].at > 0);
        assert!(entries[2].at > 0);
    }

    #[tokio::test]
    async fn mark_failed_detailed_caps_entries_and_log() {
        let pool = test_database().await;
        let tid = make_token(&pool, "mfd2").await;
        let id = enqueue_one(&pool).await;

        // Use max_attempts=10 so the job stays requeueable for all 6 attempts.
        let big_log = "x".repeat(ERROR_LOG_MAX_LOG_BYTES + 1000);
        for i in 1u64..=6 {
            claim_next(&pool, tid, LEASE, &[]).await.unwrap();
            mark_failed_detailed(&pool, id, &format!("err {i}"), "encode", None, &big_log, 10)
                .await
                .unwrap();
        }

        let j = get(&pool, id).await.unwrap().unwrap();
        let entries: Vec<AttemptFailure> =
            serde_json::from_str(j.error_log.as_deref().unwrap()).unwrap();

        // Should have kept only the last 5 (attempts 2–6).
        assert_eq!(entries.len(), ERROR_LOG_MAX_ENTRIES);
        assert_eq!(
            entries[0].attempt, 2,
            "oldest retained entry should be attempt 2"
        );
        assert_eq!(
            entries[ERROR_LOG_MAX_ENTRIES - 1].attempt,
            6,
            "newest entry should be attempt 6"
        );

        // Each stored log must be at most ERROR_LOG_MAX_LOG_BYTES bytes.
        for entry in &entries {
            assert!(
                entry.log.len() <= ERROR_LOG_MAX_LOG_BYTES,
                "log exceeds cap: {} bytes",
                entry.log.len()
            );
            // The tail was kept — last char of big_log is 'x'.
            assert!(entry.log.ends_with('x'), "tail should be preserved");
        }
    }

    #[tokio::test]
    async fn mark_failed_still_terminal_after_max() {
        // Mirrors the existing terminal test but via mark_failed_detailed,
        // and additionally checks that error_log has entries.
        let pool = test_database().await;
        let tid = make_token(&pool, "mfd3").await;
        let id = enqueue_one(&pool).await;

        // Drive to terminal (MAX_ATTEMPTS = 3).
        for _ in 0..MAX_ATTEMPTS {
            claim_next(&pool, tid, LEASE, &[]).await.unwrap();
            mark_failed_detailed(
                &pool,
                id,
                "crash",
                "probe",
                Some(127),
                "stderr",
                MAX_ATTEMPTS,
            )
            .await
            .unwrap();
        }

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "failed");
        assert_eq!(j.attempts, MAX_ATTEMPTS);
        assert!(j.error_log.is_some(), "error_log should be populated");

        let entries: Vec<AttemptFailure> =
            serde_json::from_str(j.error_log.as_deref().unwrap()).unwrap();
        assert_eq!(entries.len(), MAX_ATTEMPTS as usize);
    }

    #[tokio::test]
    async fn retry_clears_error_log() {
        let pool = test_database().await;
        let tid = make_token(&pool, "rcl").await;
        let id = enqueue_one(&pool).await;

        // Drive to terminal failed with error_log populated.
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed_detailed(&pool, id, "oops", "upload", None, "log text", 1)
            .await
            .unwrap();

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "failed");
        assert!(
            j.error_log.is_some(),
            "error_log should be Some before retry"
        );

        // retry clears the log.
        let reset = retry(&pool, id).await.unwrap();
        assert!(reset);

        let j = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(j.status, "pending");
        assert!(
            j.error_log.is_none(),
            "error_log should be None after retry"
        );
    }

    // --- Kind-filter tests ---

    #[tokio::test]
    async fn claim_filters_by_kind() {
        let pool = test_database().await;
        let tid = make_token(&pool, "kf").await;
        let _vid = enqueue(&pool, "a.mp4", None, "local", "video", 0, None)
            .await
            .unwrap();
        let bid = enqueue(&pool, "b.blend", None, "local", "blender", 0, None)
            .await
            .unwrap();
        // a blender-only worker skips the (older) video job and claims the blender one
        let j = claim_next(&pool, tid, LEASE, &["blender".to_string()])
            .await
            .unwrap()
            .expect("a job");
        assert_eq!(j.id, bid);
        assert_eq!(j.kind, "blender");
    }

    #[tokio::test]
    async fn claim_video_only_worker_skips_blender() {
        let pool = test_database().await;
        let tid = make_token(&pool, "vo").await;
        enqueue(&pool, "b.blend", None, "local", "blender", 0, None)
            .await
            .unwrap();
        // only a blender job exists; a video-only worker claims nothing
        assert!(
            claim_next(&pool, tid, LEASE, &["video".to_string()])
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn claim_empty_kinds_claims_anything() {
        let pool = test_database().await;
        let tid = make_token(&pool, "any").await;
        let id = enqueue(&pool, "b.blend", None, "local", "blender", 0, None)
            .await
            .unwrap();
        assert_eq!(
            claim_next(&pool, tid, LEASE, &[])
                .await
                .unwrap()
                .unwrap()
                .id,
            id
        );
    }
}
