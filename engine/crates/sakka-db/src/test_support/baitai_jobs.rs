//! Job rows for engine tests that need a queue state without the admission,
//! claim and report paths they are not testing. Production code queues only
//! through `baitai_jobs::admit` and acts only through a `LiveClaim`.

use anyhow::Result;

use crate::Pool;

/// Insert a pending `system` job without admission.
pub async fn enqueue(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
) -> Result<i64> {
    crate::baitai_jobs::enqueue(
        pool,
        media_filename,
        space,
        backend,
        kind,
        quality,
        params_json,
    )
    .await
}

/// Insert a pending job owned by submit key `key_id` without admission.
pub async fn enqueue_for_key(pool: &Pool, media_filename: &str, key_id: i64) -> Result<i64> {
    crate::baitai_jobs::enqueue_with_refs(
        pool,
        media_filename,
        None,
        "local",
        "avif",
        80,
        None,
        None,
        Some(key_id),
        None,
        None,
    )
    .await
}

/// Move a pending job to `processing` as if a worker had claimed it.
pub async fn start(pool: &Pool, id: i64) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status = 'processing', claimed_at = $1
          WHERE id = $2 AND status = 'pending'",
    ))
    .bind(sakka_content::dates::now_seconds())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Mark a processing job done without a claim.
pub async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    crate::baitai_jobs::mark_done(pool, id).await
}

/// Give the stored video `filename` a finished automatic encode with AV1.
pub async fn finish_video(pool: &Pool, filename: &str, backend: &str) -> Result<()> {
    crate::media::versions::ensure(pool, filename).await?;
    let params = Some(r#"{"av1":true}"#);
    let id = enqueue(pool, filename, None, backend, "video", 80, params).await?;
    start(pool, id).await?;
    mark_done(pool, id).await
}

/// Record a failure of a processing job without a claim.
pub async fn mark_failed(pool: &Pool, id: i64, error: &str, max_attempts: i64) -> Result<()> {
    crate::baitai_jobs::mark_failed(pool, id, error, max_attempts).await
}

/// Record a failure with diagnostics for a processing job without a claim.
pub async fn mark_failed_detailed(
    pool: &Pool,
    id: i64,
    summary: &str,
    stage: &str,
    exit_code: Option<i64>,
    log_tail: &str,
    max_attempts: i64,
) -> Result<()> {
    crate::baitai_jobs::mark_failed_detailed(
        pool,
        id,
        summary,
        stage,
        exit_code,
        log_tail,
        max_attempts,
    )
    .await
}
