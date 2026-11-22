//! Standalone-encoder contract (`/api/v1/baitai/...`). The `baitai`
//! worker authenticates with a `baitai`-scoped API token, atomically claims a
//! job, downloads the original, and PUTs the produced variant back. The variant
//! path is derived SERVER-SIDE from the job's own filename, so the worker has no
//! way to write to an arbitrary path.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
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
pub(super) const MAX_VARIANT_BYTES: usize = 55 * 1024 * 1024;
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

/// Accept only `baitai`-scoped API tokens owned by a current admin. Session
/// cookies, `user`-scoped tokens, and the global token are rejected here.
async fn baitai_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(token) = bearer_token(&req) else {
        return unauthorized();
    };
    let hash = super::auth::sha256_hex(token);
    match sakka_db::api_tokens::find_admin_baitai_by_hash(&state.pool, &hash).await {
        Ok(Some(tok)) => {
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

    let claim = sakka_db::baitai_jobs::claim_next(&state.pool, tid, LEASE_SECS, &kinds).await?;
    let Some(claim) = claim else {
        return Ok(Json(NextJobResponse { job: None }));
    };
    let r = claim.job().clone();
    // The job just transitioned pending → processing — notify the admin queue.
    crate::api::baitai_admin_handler::emit(&state, r.id, "processing", r.progress);
    // Unrecognised kind → mark the job terminal so it is never re-dispatched, and
    // tell the worker there is nothing to do. A corrupted DB row must not be
    // silently treated as Avif and written to the wrong variant path.
    let Some(kind) = JobKind::parse(&r.kind) else {
        claim
            .fail(terminal_failure("unrecognised job kind"))
            .await?;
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
    // Only submit-time source-bound refs are valid. Unbound queued work must
    // be resubmitted rather than acquiring authority over a reused filename.
    if let Err(error) = async {
        let source = job_capability(&state, &r, None)?;
        super::media_cap_handler::verify_source(&state, &source).await?;
        for (format, _) in
            super::baitai_submit::derive_outputs(kind, &r.media_filename, r.params_json.as_deref())
        {
            let _ = job_capability(&state, &r, Some(&format))?;
        }
        Ok::<(), ApiError>(())
    }
    .await
    {
        claim.fail(terminal_failure(&error.1)).await?;
        return Ok(Json(NextJobResponse { job: None }));
    }
    let (download_url, outputs) = match (&r.download_url, &r.outputs_json) {
        (Some(dl), Some(oj)) => {
            let outputs: Vec<JobOutput> = serde_json::from_str(oj).unwrap_or_default();
            (dl.clone(), outputs)
        }
        _ => return Err(ApiError::forbidden("job has no bound media capabilities")),
    };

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

/// A failure that ends the job at once, for a job that can never run.
fn terminal_failure(summary: &str) -> sakka_db::baitai_jobs::Failure<'_> {
    sakka_db::baitai_jobs::Failure {
        summary,
        stage: "encode",
        exit_code: None,
        log: "",
        max_attempts: 0,
    }
}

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

/// Prove that `tid` holds a live claim on job `id` under `claim_token`.
async fn claimed_job(
    state: &AppState,
    id: i64,
    tid: i64,
    claim_token: &str,
) -> Result<sakka_db::baitai_jobs::LiveClaim, ApiError> {
    use sakka_db::baitai_jobs::{LiveClaim, Presented};
    let presented = Presented::Worker {
        job: id,
        token: tid,
        claim: claim_token,
    };
    let Some(claim) = LiveClaim::prove(&state.pool, presented).await? else {
        if sakka_db::baitai_jobs::get(&state.pool, id).await?.is_none() {
            return Err(ApiError::not_found("job not found"));
        }
        return Err(ApiError::forbidden("job is not claimed by this token"));
    };
    // Self-defense: never derive a backend path from an unsafe media_filename.
    reject_unsafe_media_filename(&claim.media_filename)?;
    Ok(claim)
}

fn request_claim_token(headers: &HeaderMap) -> Result<&str, ApiError> {
    headers
        .get("x-baitai-claim")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("claim token is required"))
}

fn job_capability(
    state: &AppState,
    job: &sakka_db::baitai_jobs::JobRow,
    output: Option<&str>,
) -> Result<sakka_auth::media_cap::MediaCapPayload, ApiError> {
    use sakka_auth::media_cap::{CapOp, validate_media_cap};
    let (url, expected_path, expected_op) = if let Some(format) = output {
        let kind = JobKind::parse(&job.kind)
            .ok_or_else(|| ApiError::bad_request("unrecognised job kind"))?;
        let path = super::baitai_submit::derive_outputs(
            kind,
            &job.media_filename,
            job.params_json.as_deref(),
        )
        .into_iter()
        .find(|(slot, _)| slot == format)
        .map(|(_, path)| path)
        .ok_or_else(|| ApiError::bad_request("format is not an output of this job"))?;
        let outputs: Vec<JobOutput> =
            serde_json::from_str(job.outputs_json.as_deref().unwrap_or(""))
                .map_err(|_| ApiError::forbidden("job has no bound output capabilities"))?;
        let url = outputs
            .into_iter()
            .find(|item| item.format == format)
            .map(|item| item.url)
            .ok_or_else(|| ApiError::forbidden("job has no bound output capability"))?;
        (url, path, CapOp::Write)
    } else {
        (
            job.download_url
                .clone()
                .ok_or_else(|| ApiError::forbidden("job has no bound source capability"))?,
            job.media_filename.clone(),
            CapOp::Read,
        )
    };
    let token = url
        .rsplit_once("/media-cap/")
        .map(|(_, token)| token)
        .ok_or_else(|| ApiError::forbidden("job has an invalid media capability"))?;
    let capability = validate_media_cap(
        state.share_secret.as_bytes(),
        token,
        sakka_content::dates::now_seconds().max(0) as u64,
    )
    .map_err(|_| ApiError::forbidden("job media capability is invalid or expired"))?;
    if capability.backend != job.backend
        || capability.source_filename != job.media_filename
        || capability.media_path != expected_path
        || capability.op != expected_op
    {
        return Err(ApiError::forbidden(
            "job media capability does not match its source",
        ));
    }
    Ok(capability)
}

/// `GET /v1/baitai/jobs/{id}/source` — stream the original bytes.
async fn get_source(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let job = claimed_job(&state, id, tid, request_claim_token(&headers)?).await?;
    let capability = job_capability(&state, job.job(), None)?;
    let bytes = super::media_cap_handler::read_bound(&state, &capability).await?;
    Ok((StatusCode::OK, bytes).into_response())
}

/// `PUT /v1/baitai/jobs/{id}/variant/{format}` — store the produced variant.
/// The destination path is derived server-side from the job's filename; the
/// `{format}` segment only selects the variant slot and must match the job kind.
async fn put_variant(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    Path((id, format)): Path<(i64, String)>,
    request: Request<axum::body::Body>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let job = claimed_job(&state, id, tid, request_claim_token(request.headers())?).await?;
    let capability = job_capability(&state, job.job(), Some(&format))?;
    let stored = capability.media_path.clone();
    super::media_cap_handler::store_output(state, capability, request).await?;
    Ok(Json(serde_json::json!({ "stored": stored })))
}

/// `POST /v1/baitai/jobs/{id}/progress`
async fn progress(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<ProgressRequest>,
) -> Result<StatusCode, ApiError> {
    let claim = claimed_job(&state, id, tid, request_claim_token(&headers)?).await?;
    let pct = i64::from(body.percent.min(100));
    if !claim.renew(pct).await? {
        return Err(ApiError::forbidden("claim is no longer current"));
    }
    crate::api::baitai_admin_handler::emit(&state, id, "processing", pct);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/baitai/jobs/{id}/complete`
async fn complete(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let claim = claimed_job(&state, id, tid, request_claim_token(&headers)?).await?;
    if !claim.complete().await? {
        return Err(ApiError::forbidden("claim is no longer current"));
    }
    crate::api::baitai_admin_handler::emit(&state, id, "done", 100);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/baitai/jobs/{id}/fail`
async fn fail(
    State(state): State<Arc<AppState>>,
    Extension(BaitaiToken(tid)): Extension<BaitaiToken>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<FailRequest>,
) -> Result<StatusCode, ApiError> {
    let claim = claimed_job(&state, id, tid, request_claim_token(&headers)?).await?;
    // Truncate the worker-supplied error string so a misbehaving worker cannot
    // write unbounded text to the DB.
    let msg: String = body.error.chars().take(MAX_ERROR_MSG_CHARS).collect();
    let stage = body.stage.as_deref().unwrap_or("encode");
    let log = body.log.as_deref().unwrap_or("");
    let failure = sakka_db::baitai_jobs::Failure {
        summary: &msg,
        stage,
        exit_code: body.exit_code,
        log,
        max_attempts: MAX_ATTEMPTS,
    };
    if !claim.fail(failure).await? {
        return Err(ApiError::forbidden("claim is no longer current"));
    }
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
mod tests;
