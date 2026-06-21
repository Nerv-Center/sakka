//! Sakka's client to the standalone baitai-hub.
//!
//! Sakka mints the capability refs (it owns the bytes + the signing secret),
//! then submits the job to the hub's control plane over HTTP. Uses `ureq` (the
//! engine's existing HTTP client — no new dependency) on a blocking thread, so
//! the async upload/render handlers don't block the runtime.

use std::io::BufRead;

use anyhow::{Context, Result};
use baitai_types::{BaitaiEvent, HubAdminJobsResponse, HubSubmit};
use serde::Deserialize;
use tokio::sync::broadcast;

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

// ── Admin event relay (hub SSE → Sakka's local event channel) ────────────────
// The hub owns the live job state in cutover mode, so Sakka subscribes to the
// hub's admin SSE and re-broadcasts each event into its OWN `baitai_events`
// channel. Sakka's existing `/admin/baitai/events` handler then streams the
// hub's live state to admins unchanged — the browser never talks to the hub.

/// Backoff before reconnecting the relay after the stream ends or errors.
const RELAY_RECONNECT_BACKOFF: std::time::Duration = std::time::Duration::from_secs(5);

/// Parse one SSE line into a `BaitaiEvent`. Returns `None` for non-`data:` lines
/// (comments `:`, `event:`, blank keep-alive lines) and for `data:` payloads that
/// aren't a valid event — a malformed frame must never crash the relay.
fn parse_sse_data_line(line: &str) -> Option<BaitaiEvent> {
    let data = line.strip_prefix("data:")?;
    serde_json::from_str::<BaitaiEvent>(data.trim()).ok()
}

/// Open ONE connection to the hub's admin SSE and forward every event into `tx`
/// until the stream ends or errors. `Ok(())` on a clean stream end.
fn connect_and_read(url: &str, admin_key: &str, tx: &broadcast::Sender<BaitaiEvent>) -> Result<()> {
    let resp = ureq::get(url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .call()
        .context("connect to baitai-hub admin events failed")?;
    let reader = std::io::BufReader::new(resp.into_body().into_reader());
    for line in reader.lines() {
        let line = line.context("read baitai-hub SSE line")?;
        if let Some(ev) = parse_sse_data_line(&line) {
            // No subscribers (no admin watching) is fine — the event is dropped.
            let _ = tx.send(ev);
        }
    }
    Ok(())
}

/// Relay the hub's admin SSE into `tx` forever, reconnecting with a fixed backoff
/// after any disconnect (hub restart, network blip). Runs on a dedicated thread.
fn relay_admin_events(hub_url: &str, admin_key: &str, tx: broadcast::Sender<BaitaiEvent>) {
    let url = format!("{}/admin/events", hub_url.trim_end_matches('/'));
    loop {
        if let Err(e) = connect_and_read(&url, admin_key, &tx) {
            tracing::warn!("baitai-hub admin SSE relay disconnected: {e:#}");
        }
        std::thread::sleep(RELAY_RECONNECT_BACKOFF);
    }
}

/// Spawn the admin-SSE relay on a dedicated OS thread (a forever blocking read
/// loop — not a tokio task, so it never ties up the async runtime's threads).
/// Call once at startup when a hub + admin key are configured; events land in
/// `tx` (Sakka's `baitai_events`), so the existing admin SSE handler streams the
/// hub's live job state to admins with no other change.
pub fn spawn_admin_event_relay(
    hub_url: String,
    admin_key: String,
    tx: broadcast::Sender<BaitaiEvent>,
) {
    std::thread::Builder::new()
        .name("baitai-sse-relay".into())
        .spawn(move || relay_admin_events(&hub_url, &admin_key, tx))
        .expect("spawn baitai-sse-relay thread");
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

    #[test]
    fn parse_sse_data_line_extracts_events_and_ignores_noise() {
        // A well-formed data line yields the event.
        let ev = parse_sse_data_line(
            r#"data: {"job_id":7,"status":"processing","progress":33}"#,
        )
        .expect("a data line must parse");
        assert_eq!(ev.job_id, 7);
        assert_eq!(ev.status, "processing");
        assert_eq!(ev.progress, 33);
        // No space after the colon still parses.
        assert!(parse_sse_data_line(r#"data:{"job_id":1,"status":"done","progress":100}"#).is_some());
        // Non-data lines (comment/keep-alive, event:, blank) are ignored.
        assert!(parse_sse_data_line(":keep-alive").is_none());
        assert!(parse_sse_data_line("event: message").is_none());
        assert!(parse_sse_data_line("").is_none());
        // A data line that isn't a valid event must not crash the relay.
        assert!(parse_sse_data_line("data: not-json").is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn admin_event_relay_forwards_hub_events() {
        // A hub with an admin key; keep the state handle so we can emit on it.
        let pool = baitai_hub::db::init_in_memory().await.unwrap();
        let hub_state = baitai_hub::HubState::new(pool.clone());
        let admin_raw = "adm-relay".to_string();
        baitai_hub::db::keys::create(&pool, &baitai_hub::auth::sha256_hex(&admin_raw), "admin", "s")
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = hub_state.clone();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(served)).await.unwrap();
        });
        let hub_url = format!("http://{addr}");

        // Sakka's local channel; subscribe BEFORE the relay starts so no event is missed.
        let (tx, mut rx) = broadcast::channel::<BaitaiEvent>(256);
        spawn_admin_event_relay(hub_url, admin_raw, tx);

        // Emit on the hub until the relay (once its HTTP stream is live) forwards
        // one into our channel. Polling absorbs the connection-setup latency.
        let mut got = None;
        for _ in 0..100 {
            hub_state.emit(7, "processing", 33);
            if let Ok(ev) = rx.try_recv() {
                got = Some(ev);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let ev = got.expect("relay must forward a hub event within the poll window");
        assert_eq!(ev.job_id, 7);
        assert_eq!(ev.progress, 33);
    }
}
