//! Standalone-encoder contract (`/api/v1/convert/...`). The `sakka-convert`
//! worker authenticates with a `convert`-scoped API token, atomically claims a
//! job, downloads the original, and PUTs the produced variant back. The variant
//! path is derived SERVER-SIDE from the job's own filename, so the worker has no
//! way to write to an arbitrary path.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};

use sakka_convert_types::{ConvertJob, FailRequest, JobKind, NextJobResponse, ProgressRequest};
use sakka_media as media;

use crate::serve::AppState;

use super::{bearer_token, ApiError};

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

/// Identifies the authenticated convert worker (the api_tokens.id), injected by
/// `convert_auth_middleware`. Used as `claimed_by`.
#[derive(Clone, Copy)]
pub struct ConvertToken(pub i64);

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing convert token" }).to_string(),
    )
        .into_response()
}

/// Accept ONLY `convert`-scoped API tokens. Session cookies, `user`-scoped
/// tokens, and the global token are all rejected here.
async fn convert_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(token) = bearer_token(&req) else {
        return unauthorized();
    };
    let hash = super::auth::sha256_hex(token);
    match sakka_db::api_tokens::find_by_hash(&state.pool, &hash).await {
        Ok(Some(tok)) if tok.scope == "convert" => {
            let pool = state.pool.clone();
            let tid = tok.id;
            tokio::spawn(async move {
                let _ = sakka_db::api_tokens::touch_last_used(&pool, tid).await;
            });
            req.extensions_mut().insert(ConvertToken(tid));
            next.run(req).await
        }
        _ => unauthorized(),
    }
}

/// `GET /v1/convert/jobs/next` — atomically claim the next job.
async fn next_job(
    State(state): State<Arc<AppState>>,
    Extension(ConvertToken(tid)): Extension<ConvertToken>,
) -> Result<Json<NextJobResponse>, ApiError> {
    let row = sakka_db::convert_jobs::claim_next(&state.pool, tid, LEASE_SECS).await?;
    let job = row.map(|r| {
        let kind = JobKind::parse(&r.kind).unwrap_or(JobKind::Avif);
        ConvertJob {
            id: r.id,
            media_filename: r.media_filename,
            kind,
            quality: r.quality.clamp(1, 100) as u8,
            download_url: format!("/v1/convert/jobs/{}/source", r.id),
            upload_url: format!("/v1/convert/jobs/{}/variant/{}", r.id, kind.as_str()),
        }
    });
    Ok(Json(NextJobResponse { job }))
}

/// Load a claimed job and assert it belongs to this worker and is processing.
async fn claimed_job(
    state: &AppState,
    id: i64,
    tid: i64,
) -> Result<sakka_db::convert_jobs::ConvertJobRow, ApiError> {
    let job = sakka_db::convert_jobs::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("job not found"))?;
    if job.status != "processing" || job.claimed_by != Some(tid) {
        return Err(ApiError::forbidden("job is not claimed by this token"));
    }
    Ok(job)
}

/// `GET /v1/convert/jobs/{id}/source` — stream the original bytes.
async fn get_source(
    State(state): State<Arc<AppState>>,
    Extension(ConvertToken(tid)): Extension<ConvertToken>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let job = claimed_job(&state, id, tid).await?;
    let backend = state
        .backend(&job.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    let bytes = backend.get(&job.media_filename).await?;
    Ok((StatusCode::OK, bytes).into_response())
}

/// `PUT /v1/convert/jobs/{id}/variant/{format}` — store the produced variant.
/// The destination path is derived server-side from the job's filename; the
/// `{format}` segment only selects the variant slot and must match the job kind.
async fn put_variant(
    State(state): State<Arc<AppState>>,
    Extension(ConvertToken(tid)): Extension<ConvertToken>,
    Path((id, format)): Path<(i64, String)>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let job = claimed_job(&state, id, tid).await?;
    if format != job.kind {
        return Err(ApiError::bad_request("variant format does not match job kind"));
    }
    let paths = media::convert::image_variant_paths(&job.media_filename);
    let (variant_path, ct) = match format.as_str() {
        "avif" => (paths.avif, "image/avif"),
        "jxl" => (paths.jxl, "image/jxl"),
        other => return Err(ApiError::bad_request(format!("unsupported variant format: {other}"))),
    };
    let backend = state
        .backend(&job.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    // Variant output is deterministic; a retried job overwrites idempotently.
    let _ = backend.delete(&variant_path).await;
    backend.upload(&variant_path, &body, ct).await?;
    Ok(Json(serde_json::json!({ "stored": variant_path })))
}

/// `POST /v1/convert/jobs/{id}/progress`
async fn progress(
    State(state): State<Arc<AppState>>,
    Extension(ConvertToken(tid)): Extension<ConvertToken>,
    Path(id): Path<i64>,
    Json(body): Json<ProgressRequest>,
) -> Result<StatusCode, ApiError> {
    claimed_job(&state, id, tid).await?;
    sakka_db::convert_jobs::set_progress(&state.pool, id, body.percent.min(100) as i64).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/convert/jobs/{id}/complete`
async fn complete(
    State(state): State<Arc<AppState>>,
    Extension(ConvertToken(tid)): Extension<ConvertToken>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    claimed_job(&state, id, tid).await?;
    sakka_db::convert_jobs::mark_done(&state.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/convert/jobs/{id}/fail`
async fn fail(
    State(state): State<Arc<AppState>>,
    Extension(ConvertToken(tid)): Extension<ConvertToken>,
    Path(id): Path<i64>,
    Json(body): Json<FailRequest>,
) -> Result<StatusCode, ApiError> {
    claimed_job(&state, id, tid).await?;
    // Truncate the worker-supplied error string so a misbehaving worker cannot
    // write unbounded text to the DB.
    let msg: String = body.error.chars().take(MAX_ERROR_MSG_CHARS).collect();
    sakka_db::convert_jobs::mark_failed(&state.pool, id, &msg, MAX_ATTEMPTS).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The convert sub-router, gated by `convert_auth_middleware`. Merged at the top
/// level in `router()` (NOT under the user `auth_middleware`).
pub fn convert_routes(state: Arc<AppState>) -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/convert/jobs/next", get(next_job))
        .route("/v1/convert/jobs/{id}/source", get(get_source))
        .route(
            "/v1/convert/jobs/{id}/variant/{format}",
            put(put_variant).layer(DefaultBodyLimit::max(MAX_VARIANT_BYTES)),
        )
        .route("/v1/convert/jobs/{id}/progress", post(progress))
        .route("/v1/convert/jobs/{id}/complete", post(complete))
        .route("/v1/convert/jobs/{id}/fail", post(fail))
        .layer(middleware::from_fn_with_state(state, convert_auth_middleware))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tempfile::TempDir;
    use tower::ServiceExt; // oneshot

    async fn state_with_convert_token(tmp: &std::path::Path) -> (Arc<AppState>, String) {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let state = Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await);
        // Owner user + a convert-scoped token.
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        let uid = sakka_db::users::create(&pool, "encoder-owner", &hash, sakka_db::users::Role::Admin)
            .await
            .unwrap();
        let raw = "convert-secret-token";
        let token_hash = crate::api::auth::sha256_hex(raw);
        sakka_db::api_tokens::create(&pool, uid, "encoder", &token_hash, "convert", None)
            .await
            .unwrap();
        (state, raw.to_string())
    }

    #[tokio::test]
    async fn next_job_requires_a_convert_token() {
        let tmp = TempDir::new().unwrap();
        let (state, _raw) = state_with_convert_token(tmp.path()).await;
        let app = crate::api::router(state);

        // No Authorization header → 401.
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/convert/jobs/next")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_user_scoped_token_is_rejected_on_convert_routes() {
        let tmp = TempDir::new().unwrap();
        let (state, _raw) = state_with_convert_token(tmp.path()).await;
        // Mint a user-scoped token too.
        let pool = state.pool.clone();
        let uhash = crate::api::auth::sha256_hex("user-token");
        let uid = sakka_db::users::find_by_id(&pool, 1).await.unwrap().unwrap().id;
        sakka_db::api_tokens::create(&pool, uid, "u", &uhash, "user", None).await.unwrap();

        let app = crate::api::router(state);
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/v1/convert/jobs/next")
                    .header("authorization", "Bearer user-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "user token must not reach convert routes");
    }

    #[tokio::test]
    async fn claim_download_complete_round_trip() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_convert_token(tmp.path()).await;

        // Upload an original through the default backend so /source can serve it.
        let backend = state.backend(&state.default_backend).unwrap();
        backend.upload("blog/photo.png", b"PNGDATA", "image/png").await.unwrap();
        // Enqueue an AVIF job for it.
        sakka_db::convert_jobs::enqueue(&state.pool, "blog/photo.png", Some("blog"), &state.default_backend, "avif", 80)
            .await
            .unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim.
        let res = app.clone().oneshot(
            Request::builder().uri("/v1/convert/jobs/next")
                .header("authorization", &auth).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let parsed: sakka_convert_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a job");
        assert_eq!(job.kind, sakka_convert_types::JobKind::Avif);
        assert_eq!(job.download_url, format!("/v1/convert/jobs/{}/source", job.id));

        // Download the original.
        let res = app.clone().oneshot(
            Request::builder().uri(&job.download_url)
                .header("authorization", &auth).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let src = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        assert_eq!(&src[..], b"PNGDATA");

        // PUT the variant.
        let res = app.clone().oneshot(
            Request::builder().method("PUT").uri(&job.upload_url)
                .header("authorization", &auth).body(Body::from("AVIFDATA")).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // Complete.
        let res = app.clone().oneshot(
            Request::builder().method("POST").uri(format!("/v1/convert/jobs/{}/complete", job.id))
                .header("authorization", &auth).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        // The variant landed at the server-derived .variants path; the job is done.
        let stored = state.backend(&state.default_backend).unwrap()
            .get("blog/.variants/photo.png.avif").await.unwrap();
        assert_eq!(&stored[..], b"AVIFDATA");
        let done = sakka_db::convert_jobs::get(&state.pool, job.id).await.unwrap().unwrap();
        assert_eq!(done.status, "done");
    }

    #[tokio::test]
    async fn put_variant_rejects_mismatched_format() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_convert_token(tmp.path()).await;
        state.backend(&state.default_backend).unwrap()
            .upload("a.png", b"x", "image/png").await.unwrap();
        sakka_db::convert_jobs::enqueue(&state.pool, "a.png", None, &state.default_backend, "avif", 80)
            .await.unwrap();
        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim it (so it is 'processing' and claimed by this token).
        let _ = app.clone().oneshot(Request::builder().uri("/v1/convert/jobs/next")
            .header("authorization", &auth).body(Body::empty()).unwrap()).await.unwrap();

        // The job is AVIF; PUT a JXL variant → 400.
        let id = sakka_db::convert_jobs::list_recent(&state.pool, 1).await.unwrap()[0].id;
        let res = app.oneshot(Request::builder().method("PUT")
            .uri(format!("/v1/convert/jobs/{id}/variant/jxl"))
            .header("authorization", &auth).body(Body::from("x")).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    /// A retried job (one that PUT its variant but died before `complete`) must
    /// not 500 because the destination already exists. Variant output is
    /// deterministic, so overwriting is correct.
    #[tokio::test]
    async fn put_variant_is_idempotent_on_retry() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_convert_token(tmp.path()).await;

        state.backend(&state.default_backend).unwrap()
            .upload("blog/photo.png", b"PNGDATA", "image/png").await.unwrap();
        sakka_db::convert_jobs::enqueue(
            &state.pool, "blog/photo.png", Some("blog"), &state.default_backend, "avif", 80,
        ).await.unwrap();

        let app = crate::api::router(state.clone());
        let auth = format!("Bearer {raw}");

        // Claim the job (puts it in 'processing' state).
        let res = app.clone().oneshot(
            Request::builder().uri("/v1/convert/jobs/next")
                .header("authorization", &auth).body(Body::empty()).unwrap(),
        ).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let parsed: sakka_convert_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        let job = parsed.job.expect("a job should be claimed");
        let upload_url = &job.upload_url;

        // First PUT — simulates the worker writing the variant before dying.
        let res = app.clone().oneshot(
            Request::builder().method("PUT").uri(upload_url)
                .header("authorization", &auth).body(Body::from("AVIFDATA_V1")).unwrap(),
        ).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "first PUT must succeed");

        // Second PUT (retry) — must NOT 500 even though the file already exists.
        let res = app.clone().oneshot(
            Request::builder().method("PUT").uri(upload_url)
                .header("authorization", &auth).body(Body::from("AVIFDATA_V2")).unwrap(),
        ).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "retried PUT must be idempotent (not 500)");

        // The stored bytes must reflect the latest PUT.
        let stored = state.backend(&state.default_backend).unwrap()
            .get("blog/.variants/photo.png.avif").await.unwrap();
        assert_eq!(&stored[..], b"AVIFDATA_V2", "retry must overwrite with latest data");
    }
}
