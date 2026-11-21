//! The hub's worker plane: a `worker`-role key atomically claims a job, then
//! reports progress / completion / failure against it.
//!
//! KEY DIFFERENCE from Sakka's in-tree worker plane: the hub never mints
//! capabilities (it has no signing secret). `next_job` RELAYS the refs the
//! client stored at submit time — `download_url` and the `outputs` array — so
//! there is no claim-time minting and no variant-path / format-slot logic here.
//! The hub also never touches bytes, so the ownership guard needs no
//! media-filename traversal check (the byte plane lives in Sakka).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use baitai_types::{
    BlenderParams, FailRequest, Job, JobKind, JobOutput, NextJobResponse, ProgressRequest,
    VideoParams,
};

use crate::auth::{KeyId, worker_auth};
use crate::{HubError, HubState};

/// Lease window: a claimed job whose progress isn't renewed within this many
/// seconds may be reclaimed by another worker.
const LEASE_SECS: i64 = 600;
/// Attempts before a job is terminally `failed`.
const MAX_ATTEMPTS: i64 = 3;

/// Query params for `GET /v1/baitai/jobs/next`.
#[derive(Debug, serde::Deserialize, Default)]
struct NextJobQuery {
    /// Comma-separated job kinds this worker supports. Absent/empty → any kind.
    kinds: Option<String>,
}

/// `GET /v1/baitai/jobs/next?kinds=a,b` — atomically claim the next job and relay its
/// stored capability refs.
async fn next_job(
    State(state): State<Arc<HubState>>,
    Extension(KeyId(kid)): Extension<KeyId>,
    Query(q): Query<NextJobQuery>,
) -> Result<Json<NextJobResponse>, HubError> {
    // Parse ?kinds=avif,video → ["avif","video"]; absent or empty → [].
    let kinds: Vec<String> = q
        .kinds
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();

    let row = crate::db::jobs::claim_next(&state.pool, kid, LEASE_SECS, &kinds).await?;
    let Some(r) = row else {
        return Ok(Json(NextJobResponse { job: None }));
    };
    // The job just transitioned pending → processing — notify admin subscribers.
    state.emit(r.id, "processing", r.progress);

    // Unrecognised kind → mark terminal so it is never re-dispatched, and tell
    // the worker there is nothing to do. A corrupted row must not be silently
    // treated as some default kind.
    let Some(kind) = JobKind::parse(&r.kind) else {
        crate::db::jobs::mark_failed(&state.pool, r.id, "unrecognised job kind", 0).await?;
        return Ok(Json(NextJobResponse { job: None }));
    };

    // Video/Blender jobs carry a params snapshot in params_json. Fall back to
    // defaults if absent/unparseable so the worker always gets a fully-specified
    // params struct (never None for a video/blender job) — mirrors Sakka.
    let video = (kind == JobKind::Video).then(|| {
        r.params_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(VideoParams {
                normalize: true,
                optimize: true,
                crf: 23,
                av1: false,
                max_height: 0,
            })
    });
    let blender = (kind == JobKind::Blender).then(|| {
        r.params_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(BlenderParams {
                frame: 1,
                format: "png".to_string(),
                engine: None,
            })
    });

    // RELAY the submit-time refs. The cap authority is the client's submit path
    // (it minted and stored these); the hub never mints. Missing refs (a job
    // enqueued without them) degrade to empty rather than fabricating caps.
    let download_url = r.download_url.clone().unwrap_or_default();
    let outputs: Vec<JobOutput> = r
        .outputs_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Vec<JobOutput>>(s).ok())
        .unwrap_or_default();

    let job = Job {
        id: r.id,
        claim_token: r.claim_token,
        media_filename: r.media_filename,
        kind,
        quality: r.quality.clamp(1, 100) as u8,
        video,
        blender,
        download_url,
        outputs,
    };
    Ok(Json(NextJobResponse { job: Some(job) }))
}

/// Load a job and assert it belongs to this worker key and is processing. The
/// hub never derives a path from the filename, so (unlike Sakka) no traversal
/// check is needed here.
fn claim_token(headers: &HeaderMap) -> Result<&str, HubError> {
    headers
        .get("x-baitai-claim")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HubError(StatusCode::FORBIDDEN, "claim token is required".into()))
}

async fn claimed(state: &HubState, id: i64, kid: i64, claim_token: &str) -> Result<(), HubError> {
    let job = crate::db::jobs::get(&state.pool, id)
        .await?
        .ok_or_else(|| HubError::not_found("job not found"))?;
    if job.status != "processing"
        || job.claimed_by != Some(kid)
        || job.claim_token.as_deref() != Some(claim_token)
    {
        return Err(HubError(
            StatusCode::FORBIDDEN,
            "job is not claimed by this key".to_string(),
        ));
    }
    Ok(())
}

/// `POST /v1/baitai/jobs/{id}/progress` — report incremental progress for a claimed job.
async fn progress(
    State(state): State<Arc<HubState>>,
    Extension(KeyId(kid)): Extension<KeyId>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<ProgressRequest>,
) -> Result<StatusCode, HubError> {
    let token = claim_token(&headers)?;
    claimed(&state, id, kid, token).await?;
    let pct = i64::from(body.percent.min(100));
    if !crate::db::jobs::set_progress_claimed(&state.pool, id, kid, token, pct).await? {
        return Err(HubError(
            StatusCode::FORBIDDEN,
            "claim is no longer current".into(),
        ));
    }
    state.emit(id, "processing", pct);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/baitai/jobs/{id}/complete` — mark a claimed job done.
async fn complete(
    State(state): State<Arc<HubState>>,
    Extension(KeyId(kid)): Extension<KeyId>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<StatusCode, HubError> {
    let token = claim_token(&headers)?;
    claimed(&state, id, kid, token).await?;
    if !crate::db::jobs::mark_done_claimed(&state.pool, id, kid, token).await? {
        return Err(HubError(
            StatusCode::FORBIDDEN,
            "claim is no longer current".into(),
        ));
    }
    state.emit(id, "done", 100);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/baitai/jobs/{id}/fail` — record a failure for a claimed job.
async fn fail(
    State(state): State<Arc<HubState>>,
    Extension(KeyId(kid)): Extension<KeyId>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<FailRequest>,
) -> Result<StatusCode, HubError> {
    let token = claim_token(&headers)?;
    claimed(&state, id, kid, token).await?;
    let stage = body.stage.as_deref().unwrap_or("encode");
    let log = body.log.as_deref().unwrap_or("");
    if !crate::db::jobs::mark_failed_detailed_claimed(
        &state.pool,
        id,
        kid,
        token,
        &body.error,
        stage,
        body.exit_code,
        log,
        MAX_ATTEMPTS,
    )
    .await?
    {
        return Err(HubError(
            StatusCode::FORBIDDEN,
            "claim is no longer current".into(),
        ));
    }
    // The resulting status may be `failed` or (auto-retry) `pending`; either
    // differs from the worker's `processing`, so admins refetch the true state.
    state.emit(id, "failed", 0);
    Ok(StatusCode::NO_CONTENT)
}

/// Worker-plane routes, gated by the worker-key middleware (which also enforces
/// the per-key rate limit).
pub fn worker_routes(state: Arc<HubState>) -> Router<Arc<HubState>> {
    Router::new()
        .route("/v1/baitai/jobs/next", get(next_job))
        .route("/v1/baitai/jobs/{id}/progress", post(progress))
        .route("/v1/baitai/jobs/{id}/complete", post(complete))
        .route("/v1/baitai/jobs/{id}/fail", post(fail))
        .layer(axum::middleware::from_fn_with_state(state, worker_auth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    /// A hub state with a key of `role`/`raw` minted. Returns (state, key_id).
    async fn state_with_key(role: &str, raw: &str) -> (Arc<HubState>, i64) {
        let pool = crate::db::init_in_memory().await.unwrap();
        let st = HubState::new(pool);
        let id = crate::db::keys::create(&st.pool, &crate::auth::sha256_hex(raw), role, "t")
            .await
            .unwrap();
        (st, id)
    }

    /// Enqueue an avif job with stored caps, attributed to `created_by`.
    async fn enqueue_avif(st: &HubState, created_by: i64) -> i64 {
        crate::db::jobs::enqueue(
            &st.pool,
            "blog/cat.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
            Some(created_by),
            Some("/media-cap/READ"),
            Some(r#"[{"format":"avif","url":"/media-cap/WRITE"}]"#),
        )
        .await
        .unwrap()
    }

    async fn body_json<T: serde::de::DeserializeOwned>(res: axum::response::Response) -> T {
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn next_requires_a_worker_key() {
        let (st, _) = state_with_key("submit", "skey").await; // only a submit key exists
        // No auth → 401.
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        // A submit key must not claim.
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer skey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn empty_queue_returns_job_none() {
        let (st, _) = state_with_key("worker", "wkey").await;
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer wkey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let parsed: NextJobResponse = body_json(res).await;
        assert!(parsed.job.is_none());
    }

    /// The claim must RELAY the stored caps verbatim — not fabricate fresh ones.
    #[tokio::test]
    async fn claim_relays_stored_refs() {
        let (st, kid) = state_with_key("worker", "wkey").await;
        let id = enqueue_avif(&st, kid).await;

        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer wkey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let job = body_json::<NextJobResponse>(res).await.job.expect("a job");
        assert_eq!(job.id, id);
        assert_eq!(job.kind, JobKind::Avif);
        // The refs come from the stored row, NOT freshly minted.
        assert_eq!(
            job.download_url, "/media-cap/READ",
            "download_url must be the stored cap"
        );
        assert_eq!(job.outputs.len(), 1);
        assert_eq!(job.outputs[0].format, "avif");
        assert_eq!(
            job.outputs[0].url, "/media-cap/WRITE",
            "output url must be the stored cap"
        );

        // The row is now processing.
        let row = crate::db::jobs::get(&st.pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "processing");
        assert_eq!(row.claimed_by, Some(kid));
        assert_eq!(job.claim_token, row.claim_token);
    }

    /// A video job with av1=true relays its two stored output caps in order.
    #[tokio::test]
    async fn claim_relays_video_params_and_dual_outputs() {
        let (st, kid) = state_with_key("worker", "wkey").await;
        let params = serde_json::to_string(&VideoParams {
            normalize: true,
            optimize: true,
            crf: 28,
            av1: true,
            max_height: 0,
        })
        .unwrap();
        let id = crate::db::jobs::enqueue(
            &st.pool,
            "media/film.mkv",
            Some("media"),
            "local",
            "video",
            0,
            Some(&params),
            Some(kid),
            Some("/media-cap/VID-READ"),
            Some(r#"[{"format":"mp4","url":"/media-cap/MP4"},{"format":"av1","url":"/media-cap/AV1"}]"#),
        )
        .await
        .unwrap();

        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer wkey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let job = body_json::<NextJobResponse>(res)
            .await
            .job
            .expect("a video job");
        assert_eq!(job.id, id);
        assert_eq!(job.kind, JobKind::Video);
        let vp = job.video.expect("video params populated");
        assert_eq!(vp.crf, 28);
        assert!(vp.av1);
        assert_eq!(job.outputs.len(), 2, "av1=true relays two outputs");
        assert_eq!(job.outputs[0].format, "mp4");
        assert_eq!(job.outputs[1].format, "av1");
    }

    /// A bogus-kind job must be terminally failed and NOT dispatched.
    #[tokio::test]
    async fn claim_fails_unrecognised_kind() {
        let (st, kid) = state_with_key("worker", "wkey").await;
        let bogus = crate::db::jobs::enqueue(
            &st.pool,
            "x.png",
            None,
            "local",
            "bogus",
            0,
            None,
            Some(kid),
            None,
            None,
        )
        .await
        .unwrap();

        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer wkey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(
            body_json::<NextJobResponse>(res).await.job.is_none(),
            "bogus job must not dispatch"
        );
        let row = crate::db::jobs::get(&st.pool, bogus)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.status, "failed");
        assert_eq!(row.last_error.as_deref(), Some("unrecognised job kind"));
    }

    /// Full progress → complete round trip for the claiming worker.
    #[tokio::test]
    async fn progress_then_complete_round_trip() {
        let (st, kid) = state_with_key("worker", "wkey").await;
        let id = enqueue_avif(&st, kid).await;
        let auth = "Bearer wkey";

        // Claim.
        let _ = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let claim = crate::db::jobs::get(&st.pool, id)
            .await
            .unwrap()
            .unwrap()
            .claim_token
            .unwrap();

        // Progress.
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{id}/progress"))
                    .header("authorization", auth)
                    .header("x-baitai-claim", &claim)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"percent":50}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            crate::db::jobs::get(&st.pool, id)
                .await
                .unwrap()
                .unwrap()
                .progress,
            50
        );

        // Complete.
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{id}/complete"))
                    .header("authorization", auth)
                    .header("x-baitai-claim", &claim)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let row = crate::db::jobs::get(&st.pool, id).await.unwrap().unwrap();
        assert_eq!(row.status, "done");
        assert_eq!(row.progress, 100);
    }

    /// `fail` with diagnostics persists stage/exit_code/log into error_log.
    #[tokio::test]
    async fn fail_persists_diagnostics() {
        let (st, kid) = state_with_key("worker", "wkey").await;
        let id = enqueue_avif(&st, kid).await;
        let auth = "Bearer wkey";

        let _ = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let claim = crate::db::jobs::get(&st.pool, id)
            .await
            .unwrap()
            .unwrap()
            .claim_token
            .unwrap();

        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{id}/fail"))
                    .header("authorization", auth)
                    .header("x-baitai-claim", &claim)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"error":"boom","stage":"transcode","exit_code":1,"log":"ffmpeg: bad"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        let row = crate::db::jobs::get(&st.pool, id).await.unwrap().unwrap();
        assert_eq!(row.last_error.as_deref(), Some("boom"));
        let entries: Vec<crate::db::jobs::AttemptFailure> =
            serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].stage, "transcode");
        assert_eq!(entries[0].exit_code, Some(1));
        assert!(entries[0].log.contains("ffmpeg"));
    }

    /// Ownership guard: a DIFFERENT worker key cannot complete a job claimed by
    /// the first key.
    #[tokio::test]
    async fn another_key_cannot_complete_someones_job() {
        let (st, kid_a) = state_with_key("worker", "wA").await;
        // A second worker key.
        crate::db::keys::create(&st.pool, &crate::auth::sha256_hex("wB"), "worker", "b")
            .await
            .unwrap();
        let id = enqueue_avif(&st, kid_a).await;

        // Worker A claims it.
        let _ = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer wA")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let claim = crate::db::jobs::get(&st.pool, id)
            .await
            .unwrap()
            .unwrap()
            .claim_token
            .unwrap();

        // Worker B tries to complete it → 403.
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{id}/complete"))
                    .header("authorization", "Bearer wB")
                    .header("x-baitai-claim", &claim)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "another key must not complete the job"
        );
        // The job is untouched (still processing).
        assert_eq!(
            crate::db::jobs::get(&st.pool, id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "processing"
        );
    }

    /// The worker plane is rate-limited per key: within burst → pass, over → 429
    /// with a Retry-After header; a different key has an independent budget.
    #[tokio::test]
    async fn worker_plane_is_rate_limited_per_key() {
        // Deterministic bucket: burst 3, no refill, so the 4th call on a key is
        // always throttled regardless of wall-clock timing.
        let pool = crate::db::init_in_memory().await.unwrap();
        let st = HubState::new_with_limiter(pool, crate::ratelimit::TokenBucket::new(3, 0.0));
        crate::db::keys::create(
            &st.pool,
            &crate::auth::sha256_hex("key-one"),
            "worker",
            "k1",
        )
        .await
        .unwrap();
        crate::db::keys::create(
            &st.pool,
            &crate::auth::sha256_hex("key-two"),
            "worker",
            "k2",
        )
        .await
        .unwrap();

        let poll = |bearer: &str| {
            let st = st.clone();
            let auth = format!("Bearer {bearer}");
            async move {
                crate::router(st)
                    .oneshot(
                        Request::builder()
                            .uri("/v1/baitai/jobs/next")
                            .header("authorization", auth)
                            .body(Body::empty())
                            .unwrap(),
                    )
                    .await
                    .unwrap()
            }
        };

        // key-one: 3 polls within the burst succeed (empty queue → 200).
        for i in 0..3 {
            assert_eq!(
                poll("key-one").await.status(),
                StatusCode::OK,
                "poll {i} within burst"
            );
        }
        // 4th poll on the same key is throttled with a Retry-After header.
        let res = poll("key-one").await;
        assert_eq!(
            res.status(),
            StatusCode::TOO_MANY_REQUESTS,
            "over-budget key is throttled"
        );
        assert!(
            res.headers().get(axum::http::header::RETRY_AFTER).is_some(),
            "429 must advertise Retry-After"
        );
        // key-two has its own bucket.
        assert_eq!(
            poll("key-two").await.status(),
            StatusCode::OK,
            "a different key has an independent budget"
        );
    }
}
