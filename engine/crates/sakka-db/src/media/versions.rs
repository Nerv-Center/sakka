//! Durable filename revisions fence stale readers and worker capabilities.
//! Revisions survive deletion; derivative writes preserve their source revision.

use crate::{Db, Pool};
use anyhow::Result;
use sqlx::Transaction;

/// Current revision, including a tombstone for a previously deleted filename.
pub async fn get(pool: &Pool, filename: &str) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(crate::sq(
        "SELECT version FROM media_versions WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| row.0))
}

/// Stamp previously unversioned media before issuing source-bound capabilities.
pub async fn ensure(pool: &Pool, filename: &str) -> Result<String> {
    let mut tx = pool.begin().await?;
    let version = ensure_in(&mut tx, filename).await?;
    tx.commit().await?;
    Ok(version)
}

/// [`ensure`] inside the caller's transaction, so the stamp commits with the
/// write that needs it or not at all.
pub(crate) async fn ensure_in(tx: &mut Transaction<'_, Db>, filename: &str) -> Result<String> {
    sqlx::query(crate::sq(
        "INSERT INTO media_versions (filename, version) VALUES ($1, $2)
         ON CONFLICT(filename) DO NOTHING",
    ))
    .bind(filename)
    .bind(uuid::Uuid::new_v4().to_string())
    .execute(&mut **tx)
    .await?;
    let row: (String,) = sqlx::query_as(crate::sq(
        "SELECT version FROM media_versions WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_one(&mut **tx)
    .await?;
    Ok(row.0)
}

/// Give `filename` a new version and return the one this ends.
pub(super) async fn replace(
    tx: &mut Transaction<'_, Db>,
    filename: &str,
) -> Result<Option<String>> {
    let ended = sqlx::query_scalar(crate::sq(
        "SELECT version FROM media_versions WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(&mut **tx)
    .await?;
    sqlx::query(crate::sq(
        "INSERT INTO media_versions (filename, version) VALUES ($1, $2)
         ON CONFLICT(filename) DO UPDATE SET version = excluded.version",
    ))
    .bind(filename)
    .bind(uuid::Uuid::new_v4().to_string())
    .execute(&mut **tx)
    .await?;
    Ok(ended)
}

pub(super) async fn lock_matches(
    tx: &mut Transaction<'_, Db>,
    filename: &str,
    expected: &str,
) -> Result<bool> {
    let result = sqlx::query(crate::sq(
        "UPDATE media_versions SET version = version WHERE filename = $1 AND version = $2",
    ))
    .bind(filename)
    .bind(expected)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() == 1)
}

#[cfg(test)]
mod tests;
