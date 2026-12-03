//! Sakka's side of the jobs a remote hub runs.
//!
//! Sakka admits each hub job into its own record (`sakka_db::baitai_jobs`,
//! `JobRoute::Hub`) and mints the job's capabilities for that record. The
//! hub claims and dispatches the job and relays the same capabilities to
//! whichever worker holds it, so which worker may act is the hub's answer: a
//! capability acts only with the claim token of the job's current claim, as
//! the hub's claim check reports it, and Sakka ends its record when the hub
//! reports the job ended.

use sakka_db::baitai_jobs::{HubEnd, JobRow};

use baitai_types::{ClaimEndReason, ClaimState};

use super::ApiError;
use super::baitai_client::{HubClaimState, HubJobState};
use super::media_cap_handler::ClaimMoment;
use crate::serve::AppState;

/// The ended state a hub status names, if it names one.
pub(crate) fn hub_end(status: &str) -> Option<HubEnd> {
    match status {
        "done" => Some(HubEnd::Done),
        "failed" => Some(HubEnd::Failed),
        "canceled" => Some(HubEnd::Canceled),
        _ => None,
    }
}

/// The hub's id for record `record`.
pub(crate) fn hub_job_id(record: &JobRow) -> Result<i64, ApiError> {
    record
        .hub_job_id
        .as_deref()
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| ApiError::not_found("the hub has not accepted this job"))
}

/// End record `id` when hub status `status` names an end. Returns whether it
/// did.
pub(crate) async fn follow_hub_status(
    state: &AppState,
    id: i64,
    status: &str,
    last_error: Option<&str>,
) -> anyhow::Result<bool> {
    let Some(end) = hub_end(status) else {
        return Ok(false);
    };
    sakka_db::baitai_jobs::end_hub_record(&state.pool, id, end, last_error).await?;
    Ok(true)
}

/// `record` as it stands once the hub's view of its job is followed: an
/// in-flight hub record whose hub job ended comes back ended. Other records,
/// and every record when no hub admin key is configured, come back unchanged.
pub(crate) async fn synced(state: &AppState, record: JobRow) -> Result<JobRow, ApiError> {
    let (Some(hub_url), Some(admin_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_admin_key.as_deref(),
    ) else {
        return Ok(record);
    };
    if !record.hub_routed || !matches!(record.status.as_str(), "pending" | "processing") {
        return Ok(record);
    }
    let Ok(hub_id) = hub_job_id(&record) else {
        return Ok(record);
    };
    let job = super::baitai_client::get_job(hub_url, admin_key, hub_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, "baitai-hub job lookup failed");
            ApiError::internal("baitai-hub request failed")
        })?;
    let followed = match job {
        Some(job) => {
            follow_hub_status(state, record.id, &job.status, job.last_error.as_deref()).await?
        }
        None => false,
    };
    if !followed {
        return Ok(record);
    }
    sakka_db::baitai_jobs::get(&state.pool, record.id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such encoding job"))
}

/// Refuse unless the hub answers that `claim_token` is the current claim of
/// record `record`'s job; at [`ClaimMoment::Commit`], also the same claim
/// after its lease ran out with no newer claim. An unconfigured or
/// unreachable hub, a non-200 answer or any other answer refuses. When the
/// hub reports the job ended, or its claim check and status route both answer
/// that it has no such job, the record ends in the same request.
pub(crate) async fn require_claim(
    state: &AppState,
    record: &JobRow,
    claim_token: &str,
    moment: ClaimMoment,
) -> Result<(), ApiError> {
    let not_running = || ApiError::forbidden("the hub job behind this capability is not running");
    let (Some(hub_url), Some(submit_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_submit_key.as_deref(),
    ) else {
        return Err(not_running());
    };
    let hub_id = hub_job_id(record).map_err(|_| not_running())?;
    let answer = super::baitai_client::claim_check(hub_url, submit_key, hub_id, claim_token)
        .await
        .map_err(|error| {
            tracing::warn!(%error, record = record.id, "baitai-hub claim check failed");
            not_running()
        })?;
    let answer = match answer {
        HubClaimState::Found(answer) => answer,
        HubClaimState::Missing => {
            // A hub without the claim-check route also answers 404, for every
            // job. The record ends only when the status route agrees.
            match super::baitai_client::job_status(hub_url, submit_key, hub_id).await {
                Ok(HubJobState::Missing) => {
                    sakka_db::baitai_jobs::end_hub_record(
                        &state.pool,
                        record.id,
                        HubEnd::Failed,
                        Some("the hub has no record of this job"),
                    )
                    .await?;
                }
                Ok(HubJobState::Found(job)) => {
                    let ended =
                        follow_hub_status(state, record.id, &job.status, job.last_error.as_deref())
                            .await?;
                    if !ended {
                        tracing::warn!(
                            record = record.id,
                            hub_job = hub_id,
                            "baitai-hub has the job but answered 404 to its claim check; \
                             upgrade the hub to a version with claim checks"
                        );
                        return Err(ApiError::forbidden("the hub cannot check this job's claim"));
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, record = record.id, "baitai-hub job status check failed");
                }
            }
            return Err(not_running());
        }
    };
    if hub_end(answer.status.as_str()).is_some() {
        // The claim check carries no error text; the status call does.
        let last_error = match super::baitai_client::job_status(hub_url, submit_key, hub_id).await {
            Ok(HubJobState::Found(job)) => job.last_error,
            Ok(HubJobState::Missing) | Err(_) => None,
        };
        follow_hub_status(
            state,
            record.id,
            answer.status.as_str(),
            last_error.as_deref(),
        )
        .await?;
        return Err(not_running());
    }
    match (answer.claim, answer.reason, moment) {
        (ClaimState::Current, _, _)
        | (ClaimState::Stale, Some(ClaimEndReason::LeaseExpired), ClaimMoment::Commit) => Ok(()),
        _ => Err(ApiError::forbidden(
            "the worker's claim on this hub job is not current",
        )),
    }
}

/// Forward the hub's job events from `hub_events` into `tx` under Sakka's
/// record ids, so the admin UI sees one id per job. Events for hub jobs Sakka
/// did not admit are dropped. Runs until `hub_events` closes.
pub(crate) fn spawn_event_translation(
    pool: sakka_db::Pool,
    mut hub_events: tokio::sync::broadcast::Receiver<baitai_types::BaitaiEvent>,
    tx: tokio::sync::broadcast::Sender<baitai_types::BaitaiEvent>,
) -> tokio::task::JoinHandle<()> {
    use tokio::sync::broadcast::error::RecvError;
    tokio::spawn(async move {
        loop {
            let mut event = match hub_events.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            match sakka_db::baitai_jobs::find_by_hub_job_id(&pool, event.job_id).await {
                Ok(Some(record)) => {
                    event.job_id = record.id;
                    let _ = tx.send(event);
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "baitai-hub event lookup failed"),
            }
        }
    })
}

/// Admit a system AVIF job for `media_filename` as a hub record the hub
/// knows as `hub_job_id`. The media row must exist.
#[cfg(test)]
pub(crate) async fn seed_hub_record(
    pool: &sakka_db::Pool,
    media_filename: &str,
    quality: i64,
    params_json: Option<&str>,
    hub_job_id: i64,
) -> i64 {
    use sakka_db::baitai_jobs::{Admission, Admit, JobAuthority, JobRoute};
    let Admit::Admitted(id) = sakka_db::baitai_jobs::admit(
        pool,
        Admission {
            authority: JobAuthority::System,
            presented: None,
            media_filename,
            backend: "local",
            kind: "avif",
            quality,
            params_json,
            expected_version: None,
            expected_source: None,
            retry_of: None,
            route: JobRoute::Hub,
        },
    )
    .await
    .unwrap() else {
        panic!("the hub record was not admitted");
    };
    assert!(
        sakka_db::baitai_jobs::set_hub_job_id(pool, id, hub_job_id)
            .await
            .unwrap()
    );
    id
}
