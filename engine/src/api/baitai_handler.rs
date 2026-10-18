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
mod tests;
