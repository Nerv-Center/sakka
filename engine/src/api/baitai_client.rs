//! Sakka's client to the standalone baitai-hub.
//!
//! Sakka mints the capability refs (it owns the bytes + the signing secret),
//! then submits the job to the hub's control plane over HTTP. Uses `ureq` (the
//! engine's existing HTTP client — no new dependency) on a blocking thread, so
//! the async upload/render handlers don't block the runtime.

use anyhow::{Context, Result};
use baitai_types::HubSubmit;
use serde::Deserialize;

#[derive(Deserialize)]
struct SubmitResp {
    job_id: i64,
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

#[cfg(test)]
mod tests {
    use super::*;
    use baitai_types::{JobKind, JobOutput};

    /// Serve a real baitai-hub on an ephemeral port; return (url, hub pool, raw submit key).
    async fn spawn_hub() -> (String, baitai_hub::db::Pool, String) {
        let pool = baitai_hub::db::init_in_memory().await.unwrap();
        let state = baitai_hub::HubState::new(pool.clone());
        let raw = "sub-key".to_string();
        baitai_hub::db::keys::create(&pool, &baitai_hub::auth::sha256_hex(&raw), "submit", "sakka")
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(state)).await.unwrap();
        });
        (format!("http://{addr}"), pool, raw)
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
        let (hub_url, pool, key) = spawn_hub().await;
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
        let (hub_url, _pool, _key) = spawn_hub().await;
        let err = submit(&hub_url, "WRONG-KEY", spec()).await;
        assert!(err.is_err(), "the hub must reject an invalid submit key");
    }
}
