//! The hub's answers about one job, asked while a media request waits.
//!
//! A capability read or write for a hub job asks the hub whether the claim
//! token the worker presented is the job's current claim
//! (`POST {hub}/v1/jobs/{id}/claim-check`), and, once the hub reports the job
//! ended, for the job's status and last error (`GET {hub}/v1/jobs/{id}`). Both
//! use the submit key that queued the job. Each call has a short timeout of its
//! own: a hub that accepts the connection and never answers must not hold the
//! media request open, and the caller refuses on any failure.

use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};
use baitai_types::{ClaimCheckRequest, ClaimCheckResponse, JobStatusView};

/// Whole-call limit for the claim check and the job status check, connect
/// included.
const HUB_STATUS_TIMEOUT: Duration = Duration::from_secs(5);

fn status_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::Agent::config_builder()
                .timeout_global(Some(HUB_STATUS_TIMEOUT))
                .timeout_connect(Some(HUB_STATUS_TIMEOUT))
                .http_status_as_error(false)
                .build()
                .new_agent()
        })
        .clone()
}

/// What the hub said about a job.
#[derive(Debug, Clone)]
pub enum HubJobState {
    /// The job exists; its status as the hub reports it.
    Found(JobStatusView),
    /// The hub has no such job for this submit key (404).
    Missing,
}

fn job_status_blocking(hub_url: &str, submit_key: &str, id: i64) -> Result<HubJobState> {
    let url = format!("{}/v1/jobs/{id}", hub_url.trim_end_matches('/'));
    let mut response = status_agent()
        .get(&url)
        .header("authorization", &format!("Bearer {submit_key}"))
        .call()
        .context("baitai-hub job status request failed")?;
    match response.status().as_u16() {
        200 => Ok(HubJobState::Found(
            response
                .body_mut()
                .read_json()
                .context("parse baitai-hub job status")?,
        )),
        404 => Ok(HubJobState::Missing),
        status => anyhow::bail!("baitai-hub job status answered {status}"),
    }
}

/// Ask the hub for job `id`'s status, from an async context.
pub async fn job_status(hub_url: &str, submit_key: &str, id: i64) -> Result<HubJobState> {
    let hub_url = hub_url.to_string();
    let submit_key = submit_key.to_string();
    tokio::task::spawn_blocking(move || job_status_blocking(&hub_url, &submit_key, id))
        .await
        .context("baitai-hub job status task panicked")?
}

/// What the hub said about a worker's claim on a job.
#[derive(Debug, Clone)]
pub enum HubClaimState {
    /// The job exists; whether the claim is its current one.
    Found(ClaimCheckResponse),
    /// The hub has no such job for this submit key (404).
    Missing,
}

fn claim_check_blocking(
    hub_url: &str,
    submit_key: &str,
    id: i64,
    claim_token: &str,
) -> Result<HubClaimState> {
    let url = format!("{}/v1/jobs/{id}/claim-check", hub_url.trim_end_matches('/'));
    let mut response = status_agent()
        .post(&url)
        .header("authorization", &format!("Bearer {submit_key}"))
        .send_json(ClaimCheckRequest {
            claim_token: claim_token.to_owned(),
        })
        .context("baitai-hub claim check request failed")?;
    match response.status().as_u16() {
        200 => Ok(HubClaimState::Found(
            response
                .body_mut()
                .read_json()
                .context("parse baitai-hub claim check")?,
        )),
        404 => Ok(HubClaimState::Missing),
        status => anyhow::bail!("baitai-hub claim check answered {status}"),
    }
}

/// Ask the hub whether `claim_token` is job `id`'s current claim, from an
/// async context.
pub async fn claim_check(
    hub_url: &str,
    submit_key: &str,
    id: i64,
    claim_token: &str,
) -> Result<HubClaimState> {
    let hub_url = hub_url.to_string();
    let submit_key = submit_key.to_string();
    let claim_token = claim_token.to_string();
    tokio::task::spawn_blocking(move || {
        claim_check_blocking(&hub_url, &submit_key, id, &claim_token)
    })
    .await
    .context("baitai-hub claim check task panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel completes the connection, and nothing ever answers.
    #[tokio::test]
    async fn a_hub_that_never_answers_is_an_error_within_the_timeout() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let started = std::time::Instant::now();
        let outcome = job_status(&url, "key", 1).await;
        assert!(outcome.is_err(), "{outcome:?}");
        assert!(
            started.elapsed() < HUB_STATUS_TIMEOUT + Duration::from_secs(3),
            "the status check waited {:?}",
            started.elapsed()
        );
        drop(listener);
    }

    /// The kernel completes the connection, and nothing ever answers.
    #[tokio::test]
    async fn a_claim_check_that_never_answers_is_an_error_within_the_timeout() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let started = std::time::Instant::now();
        let outcome = claim_check(&url, "key", 1, "claim").await;
        assert!(outcome.is_err(), "{outcome:?}");
        assert!(
            started.elapsed() < HUB_STATUS_TIMEOUT + Duration::from_secs(3),
            "the claim check waited {:?}",
            started.elapsed()
        );
        drop(listener);
    }
}
