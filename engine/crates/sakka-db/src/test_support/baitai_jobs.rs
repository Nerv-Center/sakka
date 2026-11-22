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

/// Mark a processing job done without a claim.
pub async fn mark_done(pool: &Pool, id: i64) -> Result<()> {
    crate::baitai_jobs::mark_done(pool, id).await
}

/// Record a failure of a processing job without a claim.
pub async fn mark_failed(pool: &Pool, id: i64, error: &str, max_attempts: i64) -> Result<()> {
    crate::baitai_jobs::mark_failed(pool, id, error, max_attempts).await
}
