//! Sakka's client to the standalone baitai-hub.
//!
//! Sakka mints the capability refs (it owns the bytes + the signing secret),
//! then submits the job to the hub's control plane over HTTP. Uses `ureq` (the
//! engine's existing HTTP client — no new dependency) on a blocking thread, so
//! the async upload/render handlers don't block the runtime.

use anyhow::{Context, Result};
use baitai_types::{HubAdminJobsResponse, HubSubmit};
use serde::Deserialize;

#[derive(Deserialize)]
struct SubmitResp {
    job_id: i64,
}

#[derive(Deserialize)]
struct RetryResp {
    retried: bool,
}

#[derive(Deserialize)]
struct CancelResp {
    canceled: bool,
}

/// Blocking POST of a job to the hub's `/v1/jobs`. Returns the hub's job id.
fn submit_blocking(hub_url: &str, submit_key: &str, spec: &HubSubmit) -> Result<i64> {
    let url = format!("{}/v1/jobs", hub_url.trim_end_matches('/'));
    let resp: SubmitResp = ureq::post(&url)
        .header("authorization", &format!("Bearer {submit_key}"))
        .send_json(spec)
        .context("submit to baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub submit response")?;
    Ok(resp.job_id)
}

/// Submit a job to the hub from an async context. Runs the blocking `ureq` call
/// on a blocking thread so the runtime isn't stalled.
pub async fn submit(hub_url: &str, submit_key: &str, spec: HubSubmit) -> Result<i64> {
    let hub_url = hub_url.to_string();
    let submit_key = submit_key.to_string();
    tokio::task::spawn_blocking(move || submit_blocking(&hub_url, &submit_key, &spec))
        .await
        .context("baitai-hub submit task panicked")?
}

// ── Admin plane (Sakka proxies the hub's queue to its own admin UI) ──────────
// An `admin`-role hub key authorizes these; Sakka holds it server-side and never
// exposes the hub to the browser. Sakka enriches the returned rows with its own
// byte-plane data before rendering.

/// Blocking GET of the hub's admin queue (`GET {hub}/admin/jobs`).
fn list_jobs_blocking(hub_url: &str, admin_key: &str) -> Result<HubAdminJobsResponse> {
    let url = format!("{}/admin/jobs", hub_url.trim_end_matches('/'));
    let resp: HubAdminJobsResponse = ureq::get(&url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .call()
        .context("list jobs from baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub admin jobs response")?;
    Ok(resp)
}

/// Fetch the hub's admin queue from an async context.
pub async fn list_jobs(hub_url: &str, admin_key: &str) -> Result<HubAdminJobsResponse> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || list_jobs_blocking(&hub_url, &admin_key))
        .await
        .context("baitai-hub list-jobs task panicked")?
}

/// Blocking POST `{hub}/admin/jobs/{id}/retry`. Returns the hub's `retried` flag.
fn retry_blocking(hub_url: &str, admin_key: &str, id: i64) -> Result<bool> {
    let url = format!("{}/admin/jobs/{}/retry", hub_url.trim_end_matches('/'), id);
    let resp: RetryResp = ureq::post(&url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .send_empty()
        .context("retry on baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub retry response")?;
    Ok(resp.retried)
}

/// Retry a hub job from an async context.
pub async fn retry(hub_url: &str, admin_key: &str, id: i64) -> Result<bool> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || retry_blocking(&hub_url, &admin_key, id))
        .await
        .context("baitai-hub retry task panicked")?
}

/// Blocking POST `{hub}/admin/jobs/{id}/cancel`. Returns the hub's `canceled` flag.
fn cancel_blocking(hub_url: &str, admin_key: &str, id: i64) -> Result<bool> {
    let url = format!("{}/admin/jobs/{}/cancel", hub_url.trim_end_matches('/'), id);
    let resp: CancelResp = ureq::post(&url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .send_empty()
        .context("cancel on baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub cancel response")?;
    Ok(resp.canceled)
}

/// Cancel a hub job from an async context.
pub async fn cancel(hub_url: &str, admin_key: &str, id: i64) -> Result<bool> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || cancel_blocking(&hub_url, &admin_key, id))
        .await
        .context("baitai-hub cancel task panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use baitai_types::{JobKind, JobOutput};

    /// Serve a real baitai-hub on an ephemeral port; return
    /// (url, hub pool, raw submit key, raw admin key).
    async fn spawn_hub() -> (String, baitai_hub::db::Pool, String, String) {
        let pool = baitai_hub::db::init_in_memory().await.unwrap();
        let state = baitai_hub::HubState::new(pool.clone());
        let submit_raw = "sub-key".to_string();
        baitai_hub::db::keys::create(&pool, &baitai_hub::auth::sha256_hex(&submit_raw), "submit", "sakka")
            .await
            .unwrap();
        let admin_raw = "adm-key".to_string();
        baitai_hub::db::keys::create(&pool, &baitai_hub::auth::sha256_hex(&admin_raw), "admin", "sakka")
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(state)).await.unwrap();
        });
        (format!("http://{addr}"), pool, submit_raw, admin_raw)
    }

    fn spec() -> HubSubmit {
        HubSubmit {
            kind: JobKind::Avif,
            media_filename: "blog/cat.png".into(),
            space: Some("blog".into()),
            backend: "local".into(),
            quality: 80,
            params: None,
            download_url: "https://sakka.example/media-cap/READ".into(),
            outputs: vec![JobOutput {
                format: "avif".into(),
                url: "https://sakka.example/media-cap/WRITE".into(),
            }],
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn submit_reaches_the_hub_and_stores_absolute_refs() {
        let (hub_url, pool, key, _admin) = spawn_hub().await;
        let job_id = submit(&hub_url, &key, spec()).await.unwrap();

        // The job landed in the HUB's DB with the absolute caps stored verbatim.
        let row = baitai_hub::db::jobs::get(&pool, job_id).await.unwrap().unwrap();
        assert_eq!(row.media_filename, "blog/cat.png");
        assert_eq!(row.kind, "avif");
        assert_eq!(row.download_url.as_deref(), Some("https://sakka.example/media-cap/READ"));
        assert!(row.outputs_json.as_deref().unwrap().contains("media-cap/WRITE"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn submit_with_a_bad_key_errors() {
        let (hub_url, _pool, _key, _admin) = spawn_hub().await;
        let err = submit(&hub_url, "WRONG-KEY", spec()).await;
        assert!(err.is_err(), "the hub must reject an invalid submit key");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn list_jobs_reads_the_hub_queue() {
        let (hub_url, _pool, submit_key, admin_key) = spawn_hub().await;
        // Submit two jobs so the admin queue has something to list.
        submit(&hub_url, &submit_key, spec()).await.unwrap();
        submit(&hub_url, &submit_key, spec()).await.unwrap();

        let resp = list_jobs(&hub_url, &admin_key).await.unwrap();
        assert_eq!(resp.jobs.len(), 2, "both submitted jobs must be listed");
        assert_eq!(resp.jobs[0].media_filename, "blog/cat.png");
        assert_eq!(resp.jobs[0].kind, "avif");
        // No worker has polled → encoder offline.
        assert!(!resp.encoder_online);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn list_jobs_with_a_bad_admin_key_errors() {
        let (hub_url, _pool, _submit, _admin) = spawn_hub().await;
        assert!(
            list_jobs(&hub_url, "WRONG-ADMIN-KEY").await.is_err(),
            "the hub must reject an invalid admin key"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_then_retry_round_trips_through_the_hub() {
        let (hub_url, pool, submit_key, admin_key) = spawn_hub().await;
        let job_id = submit(&hub_url, &submit_key, spec()).await.unwrap();

        // Cancel the pending job → true, and the hub row is canceled.
        assert!(cancel(&hub_url, &admin_key, job_id).await.unwrap());
        assert_eq!(
            baitai_hub::db::jobs::get(&pool, job_id).await.unwrap().unwrap().status,
            "canceled"
        );
        // A second cancel is a no-op → false.
        assert!(!cancel(&hub_url, &admin_key, job_id).await.unwrap());

        // Retry only resurrects terminal `failed` jobs, never `canceled` → false.
        assert!(!retry(&hub_url, &admin_key, job_id).await.unwrap());
    }
}
