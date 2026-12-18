//! Sakka's record of a job a remote hub runs.
//!
//! [`super::admit`] writes the record (with [`super::JobRoute::Hub`]) before
//! the hub sees the job, so the creator's authority and in-flight limit are
//! checked as for local jobs. The record gets the hub's job id once the hub
//! accepts, and ends when the hub reports the job ended. Local workers never
//! claim a record. A record does not say whether the hub still runs the job;
//! callers ask the hub for that.

use anyhow::Result;

use super::{JobRow, fence};
use crate::Pool;

/// How the hub reports a job ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubEnd {
    Done,
    Failed,
    Canceled,
}

impl HubEnd {
    fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }
}

/// Record that the hub accepted in-flight record `id` as hub job `hub_job_id`.
/// False when `id` is not an in-flight hub record.
pub async fn set_hub_job_id(pool: &Pool, id: i64, hub_job_id: i64) -> Result<bool> {
    let result = sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET hub_job_id = $1
          WHERE id = $2 AND hub_routed = TRUE AND status IN ('pending', 'processing')",
    ))
    .bind(hub_job_id.to_string())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The record of hub job `hub_job_id`, if Sakka admitted it.
pub async fn find_by_hub_job_id(pool: &Pool, hub_job_id: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(crate::sq(
        "SELECT * FROM baitai_jobs WHERE hub_routed = TRUE AND hub_job_id = $1",
    ))
    .bind(hub_job_id.to_string())
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// End in-flight record `id` as the hub reported, keeping no more of its
/// creator's ended jobs than a local end does. False when it had already
/// ended or is not a hub record.
pub async fn end_hub_record(
    pool: &Pool,
    id: i64,
    end: HubEnd,
    error: Option<&str>,
) -> Result<bool> {
    let creator = sqlx::query_as::<_, (Option<i64>, Option<i64>)>(crate::sq(
        "UPDATE baitai_jobs SET status = $1, last_error = $2, completed_at = $3
          WHERE id = $4 AND hub_routed = TRUE AND status IN ('pending', 'processing')
          RETURNING created_by, created_by_key",
    ))
    .bind(end.as_str())
    .bind(error)
    .bind(sakka_content::dates::now_seconds())
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if let Some((user, key)) = creator {
        super::prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(creator.is_some())
}

/// Record `id` while it may act: a hub record the hub accepted, still in
/// flight, whose creator holds the authority it was admitted under (`CREATOR`,
/// which includes the creator's reach to the source).
pub async fn prove_hub_record(pool: &Pool, id: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(crate::sq(&format!(
        "SELECT j.* FROM baitai_jobs j
          WHERE j.id = $1 AND j.hub_routed = TRUE AND j.hub_job_id IS NOT NULL
            AND j.status IN ('pending', 'processing') AND {}",
        fence::creator()
    )))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}
