//! The hub's admin plane: an `admin`-role key lists the queue, retries/cancels
//! jobs, and subscribes to a live SSE stream of job-state changes.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use baitai_types::{HubAdminJob, HubAdminJobsResponse, RetryJobRefs};
use serde::Serialize;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt as _};

use crate::auth::admin_auth;
use crate::{HubError, HubState};

/// A worker touches its key on every poll, so a recent `last_used_at` across
/// worker keys means an encoder is connected. Heuristic window (covers slow poll
/// intervals with slack); mirrors the in-tree signal. Not exact liveness.
const ENCODER_ONLINE_WINDOW_SECS: i64 = 120;
const MAX_REF_URL_LEN: usize = 2048;
const MAX_RETRY_OUTPUTS: usize = 8;

fn admin_job(r: crate::db::jobs::JobRow) -> HubAdminJob {
    HubAdminJob {
        id: r.id,
        media_filename: r.media_filename,
        space: r.space,
        backend: r.backend,
        kind: r.kind,
        status: r.status,
        progress: r.progress,
        attempts: r.attempts,
        last_error: r.last_error,
        created_at: r.created_at,
        completed_at: r.completed_at,
        claimed_at: r.claimed_at,
        params: r
            .params_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok()),
        error_log: r
            .error_log
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok()),
    }
}

#[derive(Serialize)]
struct RetryResponse {
    retried: bool,
}

#[derive(Serialize)]
struct CancelResponse {
    canceled: bool,
}

#[derive(Serialize)]
struct CapabilityHashesResponse {
    hashes: Vec<String>,
}

/// Return only hashes of a pending job's bearer capabilities. Sakka stores
/// these hashes before it asks the hub to cancel the job.
async fn capability_hashes(
    State(state): State<Arc<HubState>>,
    Path(id): Path<i64>,
) -> Result<Json<CapabilityHashesResponse>, HubError> {
    let row = crate::db::jobs::get(&state.pool, id)
        .await?
        .filter(|row| matches!(row.status.as_str(), "pending" | "processing"))
        .ok_or_else(|| HubError::not_found("pending job not found"))?;
    let mut urls = vec![
        row.download_url
            .ok_or_else(|| HubError::internal("job has no source capability"))?,
    ];
    let outputs: Vec<baitai_types::JobOutput> = serde_json::from_str(
        row.outputs_json
            .as_deref()
            .ok_or_else(|| HubError::internal("job has no output capabilities"))?,
    )
    .map_err(|_| HubError::internal("job has invalid output capabilities"))?;
    urls.extend(outputs.into_iter().map(|output| output.url));
    let hashes = urls
        .into_iter()
        .map(|url| {
            let token = url
                .rsplit_once("/media-cap/")
                .map(|(_, token)| token)
                .filter(|token| !token.is_empty() && !token.contains('/'))
                .ok_or_else(|| HubError::internal("job has invalid capability URL"))?;
            Ok(crate::auth::sha256_hex(token))
        })
        .collect::<Result<Vec<_>, HubError>>()?;
    Ok(Json(CapabilityHashesResponse { hashes }))
}

/// `GET /admin/jobs` — the most-recent jobs (capped at 100) plus the
/// encoder-online flag. Returns the shared `HubAdminJob` projection (the
/// job-plane fields the hub owns); a proxying client layers byte-plane
/// derivations on top.
async fn list_jobs(
    State(state): State<Arc<HubState>>,
) -> Result<Json<HubAdminJobsResponse>, HubError> {
    let rows = crate::db::jobs::list_recent(&state.pool, 100).await?;
    let jobs = rows.into_iter().map(admin_job).collect();
    let now = chrono::Utc::now().timestamp();
    let encoder_online = crate::db::keys::latest_worker_used_at(&state.pool)
        .await?
        .is_some_and(|ts| now - ts <= ENCODER_ONLINE_WINDOW_SECS);
    Ok(Json(HubAdminJobsResponse {
        jobs,
        encoder_online,
    }))
}

/// `GET /admin/jobs/{id}` — one job by stable id, independent of list limits.
async fn get_job(
    State(state): State<Arc<HubState>>,
    Path(id): Path<i64>,
) -> Result<Json<HubAdminJob>, HubError> {
    let row = crate::db::jobs::get(&state.pool, id)
        .await?
        .ok_or_else(|| HubError::not_found("job not found"))?;
    Ok(Json(admin_job(row)))
}

/// `POST /admin/jobs/{id}/retry` — reset a terminally-`failed` job to `pending`.
async fn retry_job(
    State(state): State<Arc<HubState>>,
    Path(id): Path<i64>,
) -> Result<Json<RetryResponse>, HubError> {
    let retried = crate::db::jobs::retry(&state.pool, id).await?;
    if retried {
        state.emit(id, "pending", 0);
    }
    Ok(Json(RetryResponse { retried }))
}

fn validate_retry_refs(req: &RetryJobRefs) -> Result<(), HubError> {
    if req.download_url.trim().is_empty() {
        return Err(HubError::bad_request("download_url is required"));
    }
    if req.download_url.len() > MAX_REF_URL_LEN {
        return Err(HubError::bad_request("download_url is too long"));
    }
    if req.outputs.is_empty() || req.outputs.len() > MAX_RETRY_OUTPUTS {
        return Err(HubError::bad_request(
            "outputs must contain between 1 and 8 entries",
        ));
    }
    for output in &req.outputs {
        if !matches!(
            output.format.as_str(),
            "avif" | "jxl" | "mp4" | "av1" | "png" | "jpeg"
        ) {
            return Err(HubError::bad_request("unsupported output format"));
        }
        if output.url.trim().is_empty() {
            return Err(HubError::bad_request("output URLs are required"));
        }
        if output.url.len() > MAX_REF_URL_LEN {
            return Err(HubError::bad_request("an output URL is too long"));
        }
    }
    Ok(())
}

/// `POST /admin/jobs/{id}/retry-with-refs` — refresh expired capability refs
/// and reset a terminally failed job without changing its encoded snapshot.
async fn retry_job_with_refs(
    State(state): State<Arc<HubState>>,
    Path(id): Path<i64>,
    Json(req): Json<RetryJobRefs>,
) -> Result<Json<RetryResponse>, HubError> {
    validate_retry_refs(&req)?;
    let outputs_json = serde_json::to_string(&req.outputs)
        .map_err(|_| HubError::internal("could not serialize output refs"))?;
    let retried =
        crate::db::jobs::retry_with_refs(&state.pool, id, &req.download_url, &outputs_json).await?;
    if retried {
        state.emit(id, "pending", 0);
    }
    Ok(Json(RetryResponse { retried }))
}

/// `POST /admin/jobs/{id}/cancel` — soft-cancel a pending/processing job.
async fn cancel_job(
    State(state): State<Arc<HubState>>,
    Path(id): Path<i64>,
) -> Result<Json<CancelResponse>, HubError> {
    let canceled = crate::db::jobs::cancel(&state.pool, id).await?;
    if canceled {
        state.emit(id, "canceled", 0);
    }
    Ok(Json(CancelResponse { canceled }))
}

/// `GET /admin/events` — Server-Sent Events stream of job-state changes. Each
/// message is a JSON `BaitaiEvent`. Lagged events (a very slow client) are
/// dropped; the next reconcile fills the gap.
async fn events(
    State(state): State<Arc<HubState>>,
) -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    let stream = BroadcastStream::new(state.events.subscribe()).filter_map(|res| {
        res.ok()
            .map(|ev| Ok(Event::default().json_data(ev).unwrap_or_default()))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// Admin-plane routes, gated by the admin-key middleware.
pub fn admin_routes(state: Arc<HubState>) -> Router<Arc<HubState>> {
    Router::new()
        .route("/admin/jobs", get(list_jobs))
        .route("/admin/jobs/{id}", get(get_job))
        .route("/admin/jobs/{id}/capability-hashes", get(capability_hashes))
        .route("/admin/jobs/{id}/retry", post(retry_job))
        .route(
            "/admin/jobs/{id}/retry-with-refs",
            post(retry_job_with_refs),
        )
        .route("/admin/jobs/{id}/cancel", post(cancel_job))
        .route("/admin/events", get(events))
        .layer(axum::middleware::from_fn_with_state(state, admin_auth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    async fn state_with_admin() -> Arc<HubState> {
        let pool = crate::db::init_in_memory().await.unwrap();
        let st = HubState::new(pool);
        crate::db::keys::create(&st.pool, &crate::auth::sha256_hex("akey"), "admin", "t")
            .await
            .unwrap();
        st
    }

    #[tokio::test]
    async fn capability_hashes_require_admin_and_hide_bearer_urls() {
        let st = state_with_admin().await;
        let id = crate::db::jobs::enqueue(
            &st.pool,
            "blog/cat.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
            None,
            Some("/media-cap/read-proof"),
            Some(r#"[{"format":"avif","url":"/media-cap/write-proof"}]"#),
        )
        .await
        .unwrap();
        let uri = format!("/admin/jobs/{id}/capability-hashes");
        let app = crate::router(st.clone());
        let anonymous = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri.as_str())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri.as_str())
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let hashes = body["hashes"].as_array().unwrap();
        assert_eq!(hashes.len(), 2);
        assert!(hashes.contains(&serde_json::json!(crate::auth::sha256_hex("read-proof"))));
        assert!(hashes.contains(&serde_json::json!(crate::auth::sha256_hex("write-proof"))));
        assert!(!String::from_utf8_lossy(&bytes).contains("/media-cap/"));
        crate::db::jobs::cancel(&st.pool, id).await.unwrap();
        let canceled = app
            .oneshot(
                Request::builder()
                    .uri(uri.as_str())
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(canceled.status(), StatusCode::NOT_FOUND);
    }

    /// Enqueue an avif job attributed to a worker key (for claimed_by FK), then
    /// drive it to terminal `failed` so retry can act on it.
    async fn enqueue_failed(st: &HubState) -> i64 {
        let wkid = crate::db::keys::create(&st.pool, "wh", "worker", "w")
            .await
            .unwrap();
        let id = crate::db::jobs::enqueue(
            &st.pool,
            "blog/cat.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
            Some(wkid),
            Some("/r"),
            Some(r#"[{"format":"avif","url":"/w"}]"#),
        )
        .await
        .unwrap();
        crate::db::jobs::claim_next(&st.pool, wkid, 600, &[])
            .await
            .unwrap();
        crate::db::jobs::mark_failed(&st.pool, id, "boom", 1)
            .await
            .unwrap(); // max=1 → terminal
        id
    }

    #[tokio::test]
    async fn list_jobs_requires_an_admin_key() {
        let st = state_with_admin().await;
        // No auth → 401.
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/admin/jobs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn list_jobs_returns_recent() {
        let st = state_with_admin().await;
        let _ = enqueue_failed(&st).await;
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/admin/jobs")
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let jobs = val
            .get("jobs")
            .and_then(|j| j.as_array())
            .expect("jobs array");
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0]["status"], "failed");
        assert_eq!(jobs[0]["media_filename"], "blog/cat.png");
        // Job-plane enrichment: the hub surfaces the raw params + per-attempt
        // error log it owns. An avif job has no params; the failed attempt left
        // an error_log array.
        assert!(jobs[0]["params"].is_null(), "avif job has no params");
        let log = jobs[0]["error_log"]
            .as_array()
            .expect("error_log array on a failed job");
        assert_eq!(log.last().unwrap()["summary"], "boom");
        // The job was claimed via the DB directly (no HTTP poll), so no worker key
        // registered activity → encoder offline.
        assert_eq!(val["encoder_online"], false);
    }

    #[tokio::test]
    async fn get_job_returns_an_old_job_beyond_the_recent_list_cap() {
        let st = state_with_admin().await;
        let old_id = crate::db::jobs::enqueue(
            &st.pool,
            "old.png",
            None,
            "local",
            "avif",
            80,
            None,
            None,
            Some("/r"),
            Some(r#"[{"format":"avif","url":"/w"}]"#),
        )
        .await
        .unwrap();
        for i in 0..101 {
            crate::db::jobs::enqueue(
                &st.pool,
                &format!("new-{i}.png"),
                None,
                "local",
                "avif",
                80,
                None,
                None,
                Some("/r"),
                Some(r#"[{"format":"avif","url":"/w"}]"#),
            )
            .await
            .unwrap();
        }

        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri(format!("/admin/jobs/{old_id}"))
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let job: HubAdminJob = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(job.id, old_id);
        assert_eq!(job.media_filename, "old.png");
    }

    #[tokio::test]
    async fn get_job_requires_admin_auth_and_returns_404_when_missing() {
        let st = state_with_admin().await;
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/admin/jobs/9999")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/admin/jobs/9999")
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn list_jobs_reports_encoder_online_from_worker_activity() {
        let st = state_with_admin().await;
        // A worker key that has polled (touched) → encoder online.
        let wkid = crate::db::keys::create(&st.pool, "wh-online", "worker", "w")
            .await
            .unwrap();
        crate::db::keys::touch_last_used(&st.pool, wkid)
            .await
            .unwrap();
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/admin/jobs")
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            val["encoder_online"], true,
            "a recently-polled worker key means an encoder is online"
        );
    }

    #[tokio::test]
    async fn retry_failed_job_resets_to_pending() {
        let st = state_with_admin().await;
        let id = enqueue_failed(&st).await;
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/retry"))
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["retried"], true);
        assert_eq!(
            crate::db::jobs::get(&st.pool, id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "pending"
        );

        // A second retry on the now-pending job returns false.
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/retry"))
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["retried"], false, "non-failed job → retried:false");
    }

    #[tokio::test]
    async fn retry_with_refs_requires_an_admin_key() {
        let st = state_with_admin().await;
        let id = enqueue_failed(&st).await;
        let body = serde_json::json!({
            "download_url": "/media-cap/fresh-read",
            "outputs": [{"format":"avif","url":"/media-cap/fresh-write"}]
        });

        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/retry-with-refs"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn retry_with_refs_replaces_expired_caps() {
        let st = state_with_admin().await;
        let id = enqueue_failed(&st).await;
        let mut events = st.events.subscribe();
        let body = serde_json::json!({
            "download_url": "/media-cap/fresh-read",
            "outputs": [{"format":"avif","url":"/media-cap/fresh-write"}]
        });

        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/retry-with-refs"))
                    .header("authorization", "Bearer akey")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["retried"], true);
        let row = crate::db::jobs::get(&st.pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "pending");
        assert_eq!(row.download_url.as_deref(), Some("/media-cap/fresh-read"));
        assert_eq!(
            row.outputs_json.as_deref(),
            Some(r#"[{"format":"avif","url":"/media-cap/fresh-write"}]"#)
        );
        let event = events.try_recv().expect("successful retry emits pending");
        assert_eq!(event.job_id, id);
        assert_eq!(event.status, "pending");

        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/retry-with-refs"))
                    .header("authorization", "Bearer akey")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["retried"], false);
        assert!(events.try_recv().is_err(), "nonfailed retry must not emit");
    }

    #[tokio::test]
    async fn retry_with_refs_rejects_invalid_ref_sets() {
        let st = state_with_admin().await;
        let id = enqueue_failed(&st).await;
        let invalid = [
            serde_json::json!({"download_url":"","outputs":[{"format":"avif","url":"/w"}]}),
            serde_json::json!({"download_url":"/r","outputs":[]}),
            serde_json::json!({"download_url":"/r","outputs":[{"format":"exe","url":"/w"}]}),
            serde_json::json!({"download_url":"/r","outputs":[{"format":"avif","url":""}]}),
            serde_json::json!({
                "download_url":"/r",
                "outputs": (0..9).map(|_| serde_json::json!({"format":"avif","url":"/w"})).collect::<Vec<_>>()
            }),
            serde_json::json!({
                "download_url":"x".repeat(2049),
                "outputs":[{"format":"avif","url":"/w"}]
            }),
            serde_json::json!({
                "download_url":"/r",
                "outputs":[{"format":"avif","url":"x".repeat(2049)}]
            }),
        ];

        for body in invalid {
            let res = crate::router(st.clone())
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/admin/jobs/{id}/retry-with-refs"))
                        .header("authorization", "Bearer akey")
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST, "payload: {body}");
        }

        assert_eq!(
            crate::db::jobs::get(&st.pool, id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "failed"
        );
    }

    #[tokio::test]
    async fn cancel_pending_job() {
        let st = state_with_admin().await;
        let id = crate::db::jobs::enqueue(
            &st.pool, "x.mp4", None, "local", "video", 0, None, None, None, None,
        )
        .await
        .unwrap();
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/cancel"))
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["canceled"], true);
        assert_eq!(
            crate::db::jobs::get(&st.pool, id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "canceled"
        );

        // A second cancel returns false.
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/jobs/{id}/cancel"))
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            val["canceled"], false,
            "already-canceled job → canceled:false"
        );
    }

    /// SSE smoke: subscribe to the broadcast channel, emit a state change, and
    /// assert the subscriber receives exactly that event. (Drives the same
    /// channel the `/admin/events` handler streams, without parsing chunked SSE.)
    #[tokio::test]
    async fn events_channel_delivers_emitted_state() {
        let st = state_with_admin().await;
        let mut rx = st.events.subscribe();
        st.emit(42, "done", 100);
        let ev = rx.recv().await.expect("subscriber receives the broadcast");
        assert_eq!(ev.job_id, 42);
        assert_eq!(ev.status, "done");
        assert_eq!(ev.progress, 100);
    }

    /// SSE end-to-end: hit `/admin/events`, then emit; the first streamed chunk
    /// must carry the JSON event as an SSE `data:` line.
    #[tokio::test]
    async fn events_endpoint_streams_an_sse_data_frame() {
        use http_body_util::BodyExt;

        let st = state_with_admin().await;
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/admin/events")
                    .header("authorization", "Bearer akey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers().get(axum::http::header::CONTENT_TYPE).unwrap(),
            "text/event-stream",
        );

        // Emit after the subscription is live, then read the first body frame.
        let mut body = res.into_body();
        st.emit(7, "processing", 33);
        let frame = body.frame().await.expect("a frame").unwrap();
        let chunk = frame.into_data().expect("data frame");
        let text = String::from_utf8_lossy(&chunk);
        assert!(
            text.contains("data:"),
            "must be an SSE data frame, got: {text}"
        );
        assert!(
            text.contains("\"job_id\":7"),
            "must carry the event JSON, got: {text}"
        );
        assert!(
            text.contains("\"progress\":33"),
            "must carry the progress, got: {text}"
        );
    }

    #[tokio::test]
    async fn events_requires_an_admin_key() {
        let st = state_with_admin().await;
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/admin/events")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
}
