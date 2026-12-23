//! Durable automatic video selection, independent of diagnostic job retention.
//! Completion records only the current media revision; manual encodes do not
//! replace automatic selection. Reading never rehydrates state from job history.

use crate::{Db, Pool, sq};
use anyhow::Result;
use std::collections::HashMap;

pub(super) async fn record_completed_in(tx: &mut sqlx::Transaction<'_, Db>, id: i64) -> Result<()> {
    let row: Option<(String, String, Option<String>, Option<String>, i64)> = sqlx::query_as(sq(
        "SELECT media_filename,backend,source_version,params_json,created_at
         FROM baitai_jobs WHERE id=$1 AND kind='video' AND status='done'",
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((filename, backend, Some(version), params, created_at)) = row else {
        return Ok(());
    };
    let params = params.and_then(|p| serde_json::from_str::<serde_json::Value>(&p).ok());
    if params.as_ref().is_some_and(|p| {
        p.get(baitai_types::encoding::ENCODING_METADATA_KEY)
            .is_some()
    }) {
        return Ok(());
    }
    let av1 = params
        .as_ref()
        .and_then(|p| p.get("av1").and_then(serde_json::Value::as_bool))
        .unwrap_or(false);
    sqlx::query(sq("INSERT INTO automatic_video_variants
           (filename,backend,source_version,has_av1,job_created_at,job_id)
         SELECT m.filename,m.backend,v.version,$4,$5,$6
         FROM media m JOIN media_versions v ON v.filename=m.filename
         WHERE m.filename=$1 AND m.backend=$2 AND v.version=$3
         ON CONFLICT(filename) DO UPDATE SET
           backend=excluded.backend,source_version=excluded.source_version,
           has_av1=excluded.has_av1,job_created_at=excluded.job_created_at,job_id=excluded.job_id
         WHERE automatic_video_variants.source_version<>excluded.source_version
            OR automatic_video_variants.backend<>excluded.backend
            OR automatic_video_variants.job_created_at<excluded.job_created_at
            OR (automatic_video_variants.job_created_at=excluded.job_created_at
                AND automatic_video_variants.job_id<excluded.job_id)"))
    .bind(filename)
    .bind(backend)
    .bind(version)
    .bind(av1)
    .bind(created_at)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Select the encodes made for `ended`, a former version of `filename`, for its
/// current version. A job that has not finished stays with its version.
pub(crate) async fn carry_over_in(
    tx: &mut sqlx::Transaction<'_, Db>,
    filename: &str,
    ended: &str,
) -> Result<()> {
    sqlx::query(sq("UPDATE automatic_video_variants SET source_version=
           (SELECT version FROM media_versions WHERE filename=$1)
         WHERE filename=$1 AND source_version=$2"))
    .bind(filename)
    .bind(ended)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The selections made for the current revision of their video.
const CURRENT: &str = "SELECT a.filename,a.has_av1 FROM automatic_video_variants a
         JOIN media m ON m.filename=a.filename AND m.backend=a.backend
         JOIN media_versions v ON v.filename=a.filename AND v.version=a.source_version";

pub(super) async fn manifest(pool: &Pool) -> Result<HashMap<String, bool>> {
    let rows: Vec<(String, bool)> = sqlx::query_as(sq(CURRENT)).fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

pub(super) async fn of_video(pool: &Pool, filename: &str) -> Result<Option<bool>> {
    let row: Option<(String, bool)> = sqlx::query_as(sq(&format!("{CURRENT} WHERE a.filename=$1")))
        .bind(filename)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|(_, has_av1)| has_av1))
}
