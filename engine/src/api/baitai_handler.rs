//! Standalone-encoder contract (`/api/v1/baitai/...`). The `baitai`
//! worker authenticates with a `baitai`-scoped API token, atomically claims a
//! job, downloads the original, and PUTs the produced variant back. The variant
//! path is derived SERVER-SIDE from the job's own filename, so the worker has no
//! way to write to an arbitrary path.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};

use baitai_types::{
    BlenderParams, FailRequest, Job, JobKind, JobOutput, NextJobResponse, ProgressRequest,
    VideoParams,
};

use crate::serve::AppState;

use super::{ApiError, bearer_token};

/// Lease window: a claimed job whose progress isn't renewed within this many
/// seconds may be reclaimed by another worker. Comfortably longer than an image
/// encode.
const LEASE_SECS: i64 = 600;
/// Attempts before a job is terminally `failed`.
const MAX_ATTEMPTS: i64 = 3;
/// Variant upload body cap (matches the media upload route).
const MAX_VARIANT_BYTES: usize = 55 * 1024 * 1024;
/// Maximum length of a worker-supplied error message stored in `last_error`.
/// Prevents a misbehaving worker from writing unbounded text to the DB.
const MAX_ERROR_MSG_CHARS: usize = 2000;

/// Per-API-key rate limit for the baitai worker plane. Baitai limits by the
/// token id (its API key) and is blind to who holds it — like an AI API. The
/// burst is generous enough for a small worker fleet sharing one key and polling
/// steadily; a tight-loop abuser settles to the refill rate. These consts live
/// here (not in serve.rs) so baitai's tuning travels with baitai when it
/// extracts into its own service.
pub(crate) const BAITAI_API_BURST: u32 = 30;
pub(crate) const BAITAI_API_REFILL_PER_SEC: f64 = 5.0;
/// Seconds advertised in `Retry-After` on a 429 — roughly the time to regenerate
/// one token at the refill rate above. Lets any client back off correctly
/// instead of hammering a closed door.
const BAITAI_RETRY_AFTER_SECS: u64 = 1;

/// Identifies the authenticated baitai worker (the api_tokens.id), injected by
/// `baitai_auth_middleware`. Used as `claimed_by`.
#[derive(Clone, Copy)]
pub struct BaitaiToken(pub i64);

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing baitai token" }).to_string(),
    )
        .into_response()
}

/// `429 Too Many Requests` with a `Retry-After` header and a JSON body. The
/// header is the ergonomic half of the rate limit: a client (any client, not
/// just Sakka) reads it and backs off the right amount instead of hammering.
fn too_many_requests(retry_after_secs: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(
            axum::http::header::RETRY_AFTER,
            retry_after_secs.to_string(),
        )],
        serde_json::json!({
            "error": "baitai API rate limit exceeded for this token",
            "retry_after_secs": retry_after_secs,
        })
        .to_string(),
    )
        .into_response()
}

/// Accept ONLY `baitai`-scoped API tokens. Session cookies, `user`-scoped
/// tokens, and the global token are all rejected here.
async fn baitai_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(token) = bearer_token(&req) else {
        return unauthorized();
    };
    let hash = super::auth::sha256_hex(token);
    match sakka_db::api_tokens::find_by_hash(&state.pool, &hash).await {
        Ok(Some(tok)) if tok.scope == "baitai" => {
            let tid = tok.id;
            // Per-API-key rate limit across the ENTIRE worker plane. Baitai limits
            // by the token (its API key) and is blind to who holds it — like an AI
            // API. Checked here, in the shared auth middleware, so every route
            // (claim, source, variant, progress, fail) is covered in one place.
            // Over budget → 429 + Retry-After so the worker backs off cleanly.
            if !state.baitai_api_limiter.check(tid) {
                return too_many_requests(BAITAI_RETRY_AFTER_SECS);
            }
            let pool = state.pool.clone();
            tokio::spawn(async move {
                let _ = sakka_db::api_tokens::touch_last_used(&pool, tid).await;
            });
            req.extensions_mut().insert(BaitaiToken(tid));
            next.run(req).await
        }
        _ => unauthorized(),
    }
}

/// Query params for `GET /v1/baitai/jobs/next`.
#[derive(Debug, serde::Deserialize, Default)]
struct NextJobQuery {
    /// Comma-separated list of job kinds this worker supports.  When absent or
    /// empty, the server claims any kind (back-compat with old workers).
    kinds: Option<String>,
}

/// `GET /v1/baitai/jobs/next` — atomically claim the next job.
async fn next_job(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Query(q): Query<NextJobQuery>,
) -> Result<Json<NextJobResponse>, ApiError> {
    // Parse ?kinds=jxl,avif,blender → ["jxl","avif","blender"]; absent or empty → [].
    let kinds: Vec<String> = q
        .kinds
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();

    let row = sakka_db::baitai_jobs::claim_next(&state.pool, tid, LEASE_SECS, &kinds).await?;
    let Some(r) = row else {
        return Ok(Json(NextJobResponse { job: None }));
    };
    // The job just transitioned pending → processing — notify the admin queue.
    crate::api::baitai_admin_handler::emit(&state, r.id, "processing", r.progress);
    // Unrecognised kind → mark the job terminal so it is never re-dispatched, and
    // tell the worker there is nothing to do. A corrupted DB row must not be
    // silently treated as Avif and written to the wrong variant path.
    let Some(kind) = JobKind::parse(&r.kind) else {
        sakka_db::baitai_jobs::mark_failed(&state.pool, r.id, "unrecognised job kind", 0).await?;
        return Ok(Json(NextJobResponse { job: None }));
    };
    // For video jobs, deserialize the params snapshot stored at enqueue time.
    // Fall back to defaults if params_json is missing or unparseable so the
    // worker always gets a fully-specified VideoParams (never None for a video job).
    let video = if kind == JobKind::Video {
        let params: VideoParams = r
            .params_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(VideoParams {
                normalize: true,
                optimize: true,
                crf: 23,
                av1: false,
                max_height: 0,
            });
        Some(params)
    } else {
        None
    };
    // For blender jobs, deserialize the params snapshot stored at enqueue time.
    // Fall back to defaults if params_json is missing or unparseable so the
    // worker always gets a fully-specified BlenderParams (never None for a blender job).
    let blender = if kind == JobKind::Blender {
        let params: BlenderParams = r
            .params_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(BlenderParams {
                frame: 1,
                format: "png".to_string(),
                engine: None,
            });
        Some(params)
    } else {
        None
    };
    // Resolve the byte-plane capability refs. The cap authority is Sakka's
    // submit path (it mints at submit and stores the refs on the job), so the
    // happy path just RELAYS them. Legacy rows (minted before submit-time caps)
    // have NULL refs → fall back to minting at claim, lease-scoped.
    let (download_url, outputs) = match (&r.download_url, &r.outputs_json) {
        (Some(dl), Some(oj)) => {
            let outputs: Vec<JobOutput> = serde_json::from_str(oj).unwrap_or_default();
            (dl.clone(), outputs)
        }
        _ => crate::api::baitai_submit::mint_job_refs(
            state.share_secret.as_bytes(),
            "", // in-tree fallback: relative caps (resolved against the worker's base)
            &r.backend,
            &r.media_filename,
            kind,
            r.params_json.as_deref(),
            crate::api::baitai_submit::SUBMIT_CAP_TTL_SECS,
        ),
    };

    let job = Job {
        id: r.id,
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

/// Load a claimed job and assert it belongs to this worker and is processing.
/// Reject a media filename that could escape its directory when used to build a
/// backend path (`..`, absolute, backslash, null, or an empty/`.` component).
/// Allows a normal space-scope prefix like `space/file.ext`. baitai self-defends
/// here so a hostile or corrupted `media_filename` never reaches `backend.get`
/// or a variant-path builder — even with no upstream Sakka sanitizer in front
/// (the standalone case, where remote backends lack the local `is_variant_path`
/// guard).
/// True if `name` could escape its backend (empty, absolute, backslash, null, or
/// an empty/`.`/`..` path component). The single source of truth for media-path
/// safety; reused by every enqueue path (worker plane, control plane, the cap
/// mint chokepoint) so the check can't drift.
pub(crate) fn is_unsafe_media_filename(name: &str) -> bool {
    name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.contains('\0')
        || name
            .split('/')
            .any(|c| c.is_empty() || c == "." || c == "..")
}

fn reject_unsafe_media_filename(name: &str) -> Result<(), ApiError> {
    if is_unsafe_media_filename(name) {
        return Err(ApiError::bad_request("invalid media filename"));
    }
    Ok(())
}

async fn claimed_job(
    state: &AppState,
    id: i64,
    tid: i64,
) -> Result<sakka_db::baitai_jobs::JobRow, ApiError> {
    let job = sakka_db::baitai_jobs::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("job not found"))?;
    if job.status != "processing" || job.claimed_by != Some(tid) {
        return Err(ApiError::forbidden("job is not claimed by this token"));
    }
    // Self-defense: never derive a backend path from an unsafe media_filename.
    reject_unsafe_media_filename(&job.media_filename)?;
    Ok(job)
}

/// `GET /v1/baitai/jobs/{id}/source` — stream the original bytes.
async fn get_source(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let job = claimed_job(&state, id, tid).await?;
    let backend = state
        .backend(&job.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    let bytes = backend.get(&job.media_filename).await?;
    Ok((StatusCode::OK, bytes).into_response())
}

/// `PUT /v1/baitai/jobs/{id}/variant/{format}` — store the produced variant.
/// The destination path is derived server-side from the job's filename; the
/// `{format}` segment only selects the variant slot and must match the job kind.
async fn put_variant(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Path((id, format)): Path<(i64, String)>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let job = claimed_job(&state, id, tid).await?;
    // Defense-in-depth: a job with an unrecognised kind should never reach this
    // point (next_job would have terminated it), but reject the write explicitly
    // rather than silently misrouting to the wrong variant path.
    let job_kind =
        JobKind::parse(&job.kind).ok_or_else(|| ApiError::bad_request("unrecognised job kind"))?;
    // Validate that the requested format is legal for this job's kind and reject
    // cross-kind uploads (e.g. PUT avif to a video job, or mp4 to an image job).
    let variant_path = super::baitai_submit::derive_outputs(
        job_kind,
        &job.media_filename,
        job.params_json.as_deref(),
    )
    .into_iter()
    .find(|(fmt, _)| fmt == &format)
    .map(|(_, path)| path)
    .ok_or_else(|| ApiError::bad_request("format is not an output of this job"))?;
    let ct = match format.as_str() {
        "avif" => "image/avif",
        "jxl" => "image/jxl",
        "png" => "image/png",
        "jpeg" => "image/jpeg",
        _ => "video/mp4",
    };
    let backend = state
        .backend(&job.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    // Variant output is deterministic; a retried job overwrites idempotently.
    let _ = backend.delete(&variant_path).await;
    backend.upload(&variant_path, &body, ct).await?;
    Ok(Json(serde_json::json!({ "stored": variant_path })))
}

/// `POST /v1/baitai/jobs/{id}/progress`
async fn progress(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Path(id): Path<i64>,
    Json(body): Json<ProgressRequest>,
) -> Result<StatusCode, ApiError> {
    claimed_job(&state, id, tid).await?;
    let pct = body.percent.min(100) as i64;
    sakka_db::baitai_jobs::set_progress(&state.pool, id, pct).await?;
    crate::api::baitai_admin_handler::emit(&state, id, "processing", pct);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/baitai/jobs/{id}/complete`
async fn complete(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    claimed_job(&state, id, tid).await?;
    sakka_db::baitai_jobs::mark_done(&state.pool, id).await?;
    crate::api::baitai_admin_handler::emit(&state, id, "done", 100);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/baitai/jobs/{id}/fail`
async fn fail(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Path(id): Path<i64>,
    Json(body): Json<FailRequest>,
) -> Result<StatusCode, ApiError> {
    claimed_job(&state, id, tid).await?;
    // Truncate the worker-supplied error string so a misbehaving worker cannot
    // write unbounded text to the DB.
    let msg: String = body.error.chars().take(MAX_ERROR_MSG_CHARS).collect();
    let stage = body.stage.as_deref().unwrap_or("encode");
    let log = body.log.as_deref().unwrap_or("");
    sakka_db::baitai_jobs::mark_failed_detailed(
        &state.pool,
        id,
        &msg,
        stage,
        body.exit_code,
        log,
        MAX_ATTEMPTS,
    )
    .await?;
    // The resulting status may be `failed` or (auto-retry) `pending`; either way
    // this differs from the worker's `processing`, so the client refetches and
    // reads the true status from the enriched list.
    crate::api::baitai_admin_handler::emit(&state, id, "failed", 0);
    Ok(StatusCode::NO_CONTENT)
}

/// The baitai sub-router, gated by `baitai_auth_middleware`. Merged at the top
/// level in `router()` (NOT under the user `auth_middleware`).
pub fn baitai_routes(state: Arc<AppState>) -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/baitai/jobs/next", get(next_job))
        .route("/v1/baitai/jobs/{id}/source", get(get_source))
        .route(
            "/v1/baitai/jobs/{id}/variant/{format}",
            put(put_variant).layer(DefaultBodyLimit::max(MAX_VARIANT_BYTES)),
        )
        .route("/v1/baitai/jobs/{id}/progress", post(progress))
        .route("/v1/baitai/jobs/{id}/complete", post(complete))
        .route("/v1/baitai/jobs/{id}/fail", post(fail))
        .layer(middleware::from_fn_with_state(
            state,
            baitai_auth_middleware,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tempfile::TempDir;
    use tower::ServiceExt; // oneshot

    async fn state_with_baitai_token(tmp: &std::path::Path) -> (Arc<AppState>, String) {
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await);
        // Owner user + a baitai-scoped token.
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        let uid =
            sakka_db::users::create(&pool, "encoder-owner", &hash, sakka_db::users::Role::Admin)
                .await
                .unwrap();
        let raw = "baitai-secret-token";
        let token_hash = crate::api::auth::sha256_hex(raw);
        sakka_db::api_tokens::create(&pool, uid, "encoder", &token_hash, "baitai", None)
            .await
            .unwrap();
        (state, raw.to_string())
    }

    #[tokio::test]
    async fn next_job_requires_a_baitai_token() {
        let tmp = TempDir::new().unwrap();
        let (state, _raw) = state_with_baitai_token(tmp.path()).await;
        let app = crate::api::router(state);

        // No Authorization header → 401.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_user_scoped_token_is_rejected_on_baitai_routes() {
        let tmp = TempDir::new().unwrap();
        let (state, _raw) = state_with_baitai_token(tmp.path()).await;
        // Mint a user-scoped token too.
        let pool = state.pool.clone();
        let uhash = crate::api::auth::sha256_hex("user-token");
        let uid = sakka_db::users::find_by_id(&pool, 1)
            .await
            .unwrap()
            .unwrap()
            .id;
        sakka_db::api_tokens::create(&pool, uid, "u", &uhash, "user", None)
            .await
            .unwrap();

        let app = crate::api::router(state);
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", "Bearer user-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::UNAUTHORIZED,
            "user token must not reach baitai routes"
        );
    }

    #[tokio::test]
    async fn worker_plane_is_rate_limited_per_api_key() {
        // Baitai limits by API key (the token id), like an AI API. Prove: a key's
        // worker-plane calls pass up to the burst, then 429 with a Retry-After
        // header, and a DIFFERENT key has its own independent budget.
        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let mut st = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
        // Deterministic bucket: burst 3, NO refill, so the 4th call on a key is
        // always throttled regardless of wall-clock timing during the test.
        st.baitai_api_limiter = sakka_security::rate_limit::TokenBucket::new(3, 0.0);
        let state = Arc::new(st);

        // Two baitai-scoped tokens = two API keys (same owner is irrelevant —
        // baitai is blind to the holder; the key is the unit).
        let h = crate::api::auth_core::hash_password("password12345").unwrap();
        let uid = sakka_db::users::create(&pool, "enc", &h, sakka_db::users::Role::Admin)
            .await
            .unwrap();
        sakka_db::api_tokens::create(
            &pool,
            uid,
            "k1",
            &crate::api::auth::sha256_hex("key-one"),
            "baitai",
            None,
        )
        .await
        .unwrap();
        sakka_db::api_tokens::create(
            &pool,
            uid,
            "k2",
            &crate::api::auth::sha256_hex("key-two"),
            "baitai",
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state);
        let poll = |bearer: &str| {
            let app = app.clone();
            let auth = format!("Bearer {bearer}");
            async move {
                app.oneshot(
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

        // key-one: 3 polls within the burst succeed (empty queue → 200, job:null).
        for i in 0..3 {
            let res = poll("key-one").await;
            assert_eq!(
                res.status(),
                StatusCode::OK,
                "poll {i} within burst should pass"
            );
        }
        // 4th poll on the same key is throttled, with a Retry-After header.
        let res = poll("key-one").await;
        assert_eq!(
            res.status(),
            StatusCode::TOO_MANY_REQUESTS,
            "over-budget key is throttled"
        );
        assert!(
            res.headers().get(axum::http::header::RETRY_AFTER).is_some(),
            "429 must advertise Retry-After so the worker backs off"
        );

        // key-two has its own bucket — unaffected by key-one exhausting its budget.
        let res = poll("key-two").await;
        assert_eq!(
            res.status(),
            StatusCode::OK,
            "a different API key has an independent budget"
        );
    }

    #[tokio::test]
    async fn claim_download_complete_round_trip() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        // Upload an original through the default backend so /source can serve it.
        let backend = state.backend(&state.default_backend).unwrap();
        backend
            .upload("blog/photo.png", b"PNGDATA", "image/png")
            .await
            .unwrap();
        // Enqueue an AVIF job for it.
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/photo.png",
            Some("blog"),
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a job");
        assert_eq!(job.kind, baitai_types::JobKind::Avif);
        assert!(
            job.download_url.starts_with("/media-cap/"),
            "source is a capability URL"
        );

        // Download the original via the capability — NO auth header (cap is the auth).
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&job.download_url)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let src = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        assert_eq!(&src[..], b"PNGDATA");

        // avif job has exactly one output (format "avif") via a capability URL.
        assert_eq!(job.outputs.len(), 1, "avif job must have one output");
        assert_eq!(job.outputs[0].format, "avif");
        assert!(
            job.outputs[0].url.starts_with("/media-cap/"),
            "variant target is a capability URL"
        );

        // PUT the variant via the capability — NO auth header.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&job.outputs[0].url)
                    .body(Body::from("AVIFDATA"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        // Complete.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{}/complete", job.id))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        // The variant landed at the server-derived .variants path; the job is done.
        let stored = state
            .backend(&state.default_backend)
            .unwrap()
            .get("blog/.variants/photo.png.avif")
            .await
            .unwrap();
        assert_eq!(&stored[..], b"AVIFDATA");
        let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "done");
    }

    #[tokio::test]
    async fn next_job_relays_submit_time_refs() {
        // A job enqueued via the cap authority (submit-time minting) must have
        // next_job RELAY the stored caps verbatim — not re-mint at claim.
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;
        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("blog/cat.png", b"PNG", "image/png")
            .await
            .unwrap();

        let media_row = sakka_db::media::MediaRow {
            filename: "blog/cat.png".into(),
            content_type: "image/png".into(),
            size: 3,
            sha256: "abc".into(),
            uploaded_at: 1_000_000,
            uploaded_by: None,
            backend: state.default_backend.clone(),
            is_private: false,
            probe_json: None,
        };
        let id = crate::api::baitai_submit::submit(
            &state,
            &media_row,
            Some("blog"),
            baitai_types::JobKind::Avif,
            80,
            None,
            None,
            None,
        )
        .await
        .unwrap();

        let stored = sakka_db::baitai_jobs::get(&state.pool, id)
            .await
            .unwrap()
            .unwrap();
        let stored_dl = stored
            .download_url
            .clone()
            .expect("submit stores a download_url");
        assert!(
            stored_dl.starts_with("/media-cap/"),
            "stored ref is a capability URL"
        );

        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", format!("Bearer {raw}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let job = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
            .unwrap()
            .job
            .expect("a job");
        assert_eq!(
            job.download_url, stored_dl,
            "next_job must relay the stored cap, not re-mint"
        );
        assert_eq!(job.outputs.len(), 1);
        assert_eq!(job.outputs[0].format, "avif");
    }

    #[tokio::test]
    async fn put_variant_rejects_mismatched_format() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;
        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("a.png", b"x", "image/png")
            .await
            .unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "a.png",
            None,
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim it (so it is 'processing' and claimed by this token).
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        // The job is AVIF; PUT a JXL variant → 400.
        let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
            .await
            .unwrap()[0]
            .id;
        let res = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/baitai/jobs/{id}/variant/jxl"))
                    .header("authorization", &auth)
                    .body(Body::from("x"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    /// A job whose media_filename tries to escape its directory (a hostile or
    /// corrupted row, or a standalone deployment with no upstream sanitizer) must
    /// be refused before any backend path op — both on source read and variant write.
    #[tokio::test]
    async fn claimed_job_rejects_traversal_media_filename() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "../../etc/evil.png",
            None,
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");
        // Claim it — the claim itself never touches the filename as a path.
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
            .await
            .unwrap()[0]
            .id;

        let src = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/baitai/jobs/{id}/source"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            src.status(),
            StatusCode::BAD_REQUEST,
            "source read must reject traversal"
        );

        let put = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/baitai/jobs/{id}/variant/avif"))
                    .header("authorization", &auth)
                    .body(Body::from("x"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            put.status(),
            StatusCode::BAD_REQUEST,
            "variant write must reject traversal"
        );
    }

    /// A retried job (one that PUT its variant but died before `complete`) must
    /// not 500 because the destination already exists. Variant output is
    /// deterministic, so overwriting is correct.
    #[tokio::test]
    async fn put_variant_is_idempotent_on_retry() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("blog/photo.png", b"PNGDATA", "image/png")
            .await
            .unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/photo.png",
            Some("blog"),
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim the job (puts it in 'processing' state).
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a job should be claimed");
        assert_eq!(job.outputs.len(), 1, "avif job must have one output");
        let upload_url = job.outputs[0].url.clone();

        // First PUT — simulates the worker writing the variant before dying.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&upload_url)
                    .body(Body::from("AVIFDATA_V1"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "first PUT must succeed"
        );

        // Second PUT (retry) — must NOT 500 even though the file already exists.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&upload_url)
                    .body(Body::from("AVIFDATA_V2"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "retried PUT must be idempotent (not 500)"
        );

        // The stored bytes must reflect the latest PUT.
        let stored = state
            .backend(&state.default_backend)
            .unwrap()
            .get("blog/.variants/photo.png.avif")
            .await
            .unwrap();
        assert_eq!(
            &stored[..],
            b"AVIFDATA_V2",
            "retry must overwrite with latest data"
        );
    }

    /// Full video round-trip: enqueue a video job with params_json, claim via
    /// next_job (assert Job.video is populated + variants has /variant/mp4),
    /// PUT fake MP4 bytes, complete, verify storage at the server-derived path.
    #[tokio::test]
    async fn video_job_round_trip() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        // Upload a fake video source so /source can serve it.
        let backend = state.backend(&state.default_backend).unwrap();
        backend
            .upload("media/clip.mkv", b"VIDEODATA", "video/x-matroska")
            .await
            .unwrap();

        // Enqueue a video job with VideoParams snapshot.
        let params = baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 23,
            av1: false,
            max_height: 0,
        };
        let params_json = serde_json::to_string(&params).unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "media/clip.mkv",
            Some("media"),
            &state.default_backend,
            "video",
            0,
            Some(&params_json),
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim — next_job must populate Job.video and give exactly one variant (mp4 only).
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a video job");
        assert_eq!(job.kind, baitai_types::JobKind::Video, "kind must be Video");
        assert!(
            job.video.is_some(),
            "Job.video must be populated for video jobs"
        );
        let vp = job.video.unwrap();
        assert_eq!(vp.crf, 23);
        assert!(!vp.av1);
        assert_eq!(
            job.outputs.len(),
            1,
            "av1=false video job must have exactly one output"
        );
        assert_eq!(
            job.outputs[0].format, "mp4",
            "H.264 job output format must be mp4"
        );

        // PUT fake MP4 bytes via the capability URL — NO auth header.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&job.outputs[0].url)
                    .body(Body::from("MP4DATA"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "PUT variant must succeed"
        );

        // Complete.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{}/complete", job.id))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        // Variant must land at the server-derived video variant path.
        let stored = backend.get("media/.variants/clip.mkv.mp4").await.unwrap();
        assert_eq!(
            &stored[..],
            b"MP4DATA",
            "video bytes must land at the server-derived path"
        );
        let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "done");
    }

    /// Video job with av1=true must carry two variant URLs: /variant/mp4 first,
    /// /variant/av1 second. Both PUTs must succeed and land at their derived paths.
    #[tokio::test]
    async fn video_job_av1_dual_variant_round_trip() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        let backend = state.backend(&state.default_backend).unwrap();
        backend
            .upload("media/film.mkv", b"VIDEODATA", "video/x-matroska")
            .await
            .unwrap();

        // Enqueue a video job with av1=true.
        let params = baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 28,
            av1: true,
            max_height: 0,
        };
        let params_json = serde_json::to_string(&params).unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "media/film.mkv",
            Some("media"),
            &state.default_backend,
            "video",
            0,
            Some(&params_json),
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim — must give exactly two variants: mp4 first, av1 second.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a video job with av1=true");
        assert_eq!(job.kind, baitai_types::JobKind::Video);
        assert_eq!(
            job.outputs.len(),
            2,
            "av1=true video job must have two outputs"
        );
        assert_eq!(job.outputs[0].format, "mp4", "first output must be mp4");
        assert_eq!(job.outputs[1].format, "av1", "second output must be av1");

        // PUT both variants via their capability URLs — NO auth header.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&job.outputs[0].url)
                    .body(Body::from("MP4BYTES"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "PUT mp4 variant must succeed"
        );

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&job.outputs[1].url)
                    .body(Body::from("AV1BYTES"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "PUT av1 variant must succeed"
        );

        // Complete.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{}/complete", job.id))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        // Both variants must land at their server-derived paths.
        let mp4 = backend.get("media/.variants/film.mkv.mp4").await.unwrap();
        assert_eq!(
            &mp4[..],
            b"MP4BYTES",
            "mp4 bytes must land at .variants/film.mkv.mp4"
        );
        let av1 = backend
            .get("media/.variants/film.mkv.av1.mp4")
            .await
            .unwrap();
        assert_eq!(
            &av1[..],
            b"AV1BYTES",
            "av1 bytes must land at .variants/film.mkv.av1.mp4"
        );

        let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "done");
    }

    /// Video with av1=false: variants has exactly ["mp4"]; av1=true: ["mp4","av1"].
    /// Avif: ["avif"]. Blender: ["png"]. Validates the per-kind variant slots.
    #[tokio::test]
    async fn next_job_variants_per_kind() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;
        let backend = state.backend(&state.default_backend).unwrap();
        let auth = format!("Bearer {raw}");

        // Helper: extract format slugs from a claimed job's outputs.
        let fmt_slugs_of = |job: baitai_types::Job| -> Vec<String> {
            job.outputs.iter().map(|o| o.format.clone()).collect()
        };

        // avif → ["avif"]
        backend.upload("img.png", b"x", "image/png").await.unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "img.png",
            None,
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
            .unwrap()
            .job
            .expect("avif job");
        assert_eq!(
            fmt_slugs_of(j),
            ["avif"],
            "avif job must have variants=[avif]"
        );

        // video av1=false → ["mp4"]
        backend
            .upload("v.mkv", b"x", "video/x-matroska")
            .await
            .unwrap();
        let vp_no_av1 = serde_json::to_string(&baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 23,
            av1: false,
            max_height: 0,
        })
        .unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "v.mkv",
            None,
            &state.default_backend,
            "video",
            0,
            Some(&vp_no_av1),
        )
        .await
        .unwrap();
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
            .unwrap()
            .job
            .expect("video mp4 job");
        assert_eq!(
            fmt_slugs_of(j),
            ["mp4"],
            "video av1=false must have variants=[mp4]"
        );

        // video av1=true → ["mp4","av1"]
        backend
            .upload("a.mkv", b"x", "video/x-matroska")
            .await
            .unwrap();
        let vp_av1 = serde_json::to_string(&baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 28,
            av1: true,
            max_height: 0,
        })
        .unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "a.mkv",
            None,
            &state.default_backend,
            "video",
            0,
            Some(&vp_av1),
        )
        .await
        .unwrap();
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
            .unwrap()
            .job
            .expect("video av1 job");
        assert_eq!(
            fmt_slugs_of(j),
            ["mp4", "av1"],
            "video av1=true must have variants=[mp4,av1]"
        );

        // blender → ["png"]
        backend
            .upload("s.blend", b"x", "application/x-blender")
            .await
            .unwrap();
        let bp = r#"{"frame":1,"format":"png","engine":null}"#;
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "s.blend",
            None,
            &state.default_backend,
            "blender",
            0,
            Some(bp),
        )
        .await
        .unwrap();
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
            .unwrap()
            .job
            .expect("blender job");
        assert_eq!(
            fmt_slugs_of(j),
            ["png"],
            "blender png job must have variants=[png]"
        );
    }

    /// A job with an unrecognised kind must be terminally failed and NOT
    /// dispatched to the worker. Before this fix, `unwrap_or(JobKind::Avif)`
    /// would have returned it as an Avif job, causing wrong-format data to be
    /// written to the original's avif variant path.
    #[tokio::test]
    async fn next_job_fails_unrecognised_kind() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        // Enqueue a job with a bogus kind string that JobKind::parse cannot recognise.
        let bogus_id = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "x.png",
            None,
            &state.default_backend,
            "bogus",
            0,
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // GET /next — must return {"job": null}, not dispatch the bogus job.
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        assert!(
            parsed.job.is_none(),
            "bogus-kind job must not be dispatched; got: {:?}",
            parsed.job
        );

        // The bogus job must be in terminal 'failed' state in the DB.
        let row = sakka_db::baitai_jobs::get(&state.pool, bogus_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            row.status, "failed",
            "bogus-kind job must be marked terminal failed"
        );
        assert_eq!(row.last_error.as_deref(), Some("unrecognised job kind"));
    }

    /// POST /fail with stage + exit_code + log persists all fields to error_log.
    /// Mirrors the worker contract end-to-end at the HTTP layer.
    #[tokio::test]
    async fn fail_with_diagnostics_persists_stage_exit_code_and_log() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("x.png", b"x", "image/png")
            .await
            .unwrap();
        let job_id = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "x.png",
            None,
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim the job so it is 'processing'.
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        // POST /fail with full diagnostics.
        let fail_body = serde_json::json!({
            "error": "ffmpeg transcode failed",
            "stage": "transcode",
            "exit_code": 1,
            "log": "ffmpeg: invalid data found when processing input\nError reading stream"
        })
        .to_string();
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{job_id}/fail"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(fail_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT, "fail must return 204");

        // Verify the row: last_error set, error_log has the right entry.
        let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.last_error.as_deref(), Some("ffmpeg transcode failed"));

        let entries: Vec<sakka_db::baitai_jobs::AttemptFailure> =
            serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.stage, "transcode", "stage must persist");
        assert_eq!(entry.exit_code, Some(1), "exit_code must persist");
        assert!(
            entry.log.contains("invalid data"),
            "log tail must contain the captured stderr, got: {:?}",
            entry.log
        );
        assert_eq!(entry.summary, "ffmpeg transcode failed");
    }

    /// POST /fail with only `error` (old-worker payload) must still succeed —
    /// backward-compat for workers that predate the diagnostics fields.
    #[tokio::test]
    async fn fail_old_payload_without_diagnostics_still_works() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("y.png", b"y", "image/png")
            .await
            .unwrap();
        let job_id = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "y.png",
            None,
            &state.default_backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        // Old-style payload: only `error`.
        let fail_body = r#"{"error":"encoder produced no output"}"#;
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{job_id}/fail"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(fail_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "old-style fail payload must be accepted"
        );

        let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            row.last_error.as_deref(),
            Some("encoder produced no output")
        );

        let entries: Vec<sakka_db::baitai_jobs::AttemptFailure> =
            serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        // When stage is absent the handler defaults to "encode".
        assert_eq!(
            entries[0].stage, "encode",
            "missing stage defaults to 'encode'"
        );
    }

    /// Security: PUT /variant/avif to a VIDEO job must be rejected with 400.
    /// The format/kind mismatch guard must cover cross-kind uploads.
    #[tokio::test]
    async fn put_variant_rejects_image_format_on_video_job() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;
        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("v.mkv", b"x", "video/x-matroska")
            .await
            .unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "v.mkv",
            None,
            &state.default_backend,
            "video",
            0,
            None,
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim the video job.
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
            .await
            .unwrap()[0]
            .id;

        // PUT /variant/avif to a video job → 400 (format/kind mismatch).
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/baitai/jobs/{id}/variant/avif"))
                    .header("authorization", &auth)
                    .body(Body::from("x"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "avif format must be rejected on a video job"
        );

        // PUT /variant/jxl to a video job → also 400.
        let res = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/baitai/jobs/{id}/variant/jxl"))
                    .header("authorization", &auth)
                    .body(Body::from("x"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "jxl format must be rejected on a video job"
        );
    }

    // ── Blender tests ────────────────────────────────────────────────────────

    /// Claim with `?kinds=blender` returns only a blender job when both a video
    /// and a blender job are enqueued. The video job (older) must be skipped.
    #[tokio::test]
    async fn claim_with_kinds_blender_skips_video_job() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        let backend = state.backend(&state.default_backend).unwrap();
        backend
            .upload("clip.mkv", b"VIDEODATA", "video/x-matroska")
            .await
            .unwrap();
        backend
            .upload("scene.blend", b"BLENDDATA", "application/x-blender")
            .await
            .unwrap();

        // Enqueue video first (older), then blender.
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "clip.mkv",
            None,
            &state.default_backend,
            "video",
            0,
            None,
        )
        .await
        .unwrap();
        let blender_id = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "scene.blend",
            None,
            &state.default_backend,
            "blender",
            0,
            Some(r#"{"frame":1,"format":"png","engine":null}"#),
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim with ?kinds=blender — must skip the older video job and return
        // the blender job.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next?kinds=blender")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a blender job must be returned");
        assert_eq!(
            job.id, blender_id,
            "must return the blender job, not the video job"
        );
        assert_eq!(job.kind, baitai_types::JobKind::Blender);
    }

    /// Full blender round-trip: enqueue, claim, verify Job.blender + variants,
    /// PUT bytes, complete, verify storage path, job done.
    #[tokio::test]
    async fn blender_job_round_trip() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        let backend = state.backend(&state.default_backend).unwrap();
        backend
            .upload("renders/scene.blend", b"BLENDDATA", "application/x-blender")
            .await
            .unwrap();

        let params_json = r#"{"frame":3,"format":"png","engine":null}"#;
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "renders/scene.blend",
            Some("renders"),
            &state.default_backend,
            "blender",
            0,
            Some(params_json),
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim — next_job must populate Job.blender with exactly one variant (/variant/png).
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a blender job");
        assert_eq!(
            job.kind,
            baitai_types::JobKind::Blender,
            "kind must be Blender"
        );
        assert!(
            job.blender.is_some(),
            "Job.blender must be populated for blender jobs"
        );
        let bp = job.blender.as_ref().unwrap();
        assert_eq!(bp.frame, 3, "frame must match params_json");
        assert_eq!(bp.format, "png", "format must match params_json");
        assert_eq!(
            job.outputs.len(),
            1,
            "blender job must have exactly one output"
        );
        assert_eq!(
            job.outputs[0].format, "png",
            "blender output format must be png"
        );
        assert!(job.video.is_none(), "video must be None for a blender job");

        // PUT fake PNG bytes via the capability URL — NO auth header.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&job.outputs[0].url)
                    .body(Body::from("PNGDATA"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NO_CONTENT,
            "PUT variant must succeed"
        );

        // Complete.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baitai/jobs/{}/complete", job.id))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        // Variant must land at the server-derived blender variant path.
        // blender_variant_path("renders/scene.blend", 3, "png") =
        //   "renders/.variants/scene.blend.f0003.png"
        let stored = backend
            .get("renders/.variants/scene.blend.f0003.png")
            .await
            .unwrap();
        assert_eq!(
            &stored[..],
            b"PNGDATA",
            "bytes must land at the server-derived blender path"
        );
        let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "done");
    }

    /// PUT /variant/avif on a blender job → 400 (format not valid for blender).
    #[tokio::test]
    async fn put_variant_avif_on_blender_job_is_rejected() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_baitai_token(tmp.path()).await;

        state
            .backend(&state.default_backend)
            .unwrap()
            .upload("s.blend", b"x", "application/x-blender")
            .await
            .unwrap();
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "s.blend",
            None,
            &state.default_backend,
            "blender",
            0,
            Some(r#"{"frame":1,"format":"png","engine":null}"#),
        )
        .await
        .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim the blender job.
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/baitai/jobs/next")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
            .await
            .unwrap()[0]
            .id;

        // PUT /variant/avif on a blender job → 400.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/baitai/jobs/{id}/variant/avif"))
                    .header("authorization", &auth)
                    .body(Body::from("x"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "avif format must be rejected on a blender job"
        );
    }
}
