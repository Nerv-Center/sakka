//! baitai control plane (`/v1/baitai/submit`, `/v1/baitai/status/{id}`).
//!
//! Clients (Sakka, a CLI, automation) submit encode jobs and read their status,
//! authenticated by a `submit`-role baitai API key — decoupled from Sakka's
//! user-scoped tokens. This is the API that replaces the in-process `enqueue()`
//! call; when baitai extracts into its own service this module moves with it.
//!
//! Scope: image/video kinds. Blender stays on the admin-render endpoint. Not
//! done yet: submitting blender jobs through this API. Image `quality` is
//! defaulted here. Not done yet: a client-specified quality, which waits for
//! Sakka's upload path to move onto this plane.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};

use baitai_types::{JobKind, JobStatusView, JobSubmit, SubmitResponse};

use crate::serve::AppState;

use super::{ApiError, bearer_token};

/// Default image-encode quality when the submitter doesn't specify one. Image
/// jobs read `quality` from the job column (avif/jxl); a sane default keeps the
/// control plane usable before client-supplied quality lands.
const DEFAULT_IMAGE_QUALITY: i64 = 80;

/// Per-submit-key ceiling on in-flight (`pending` + `processing`) jobs. Bounds
/// queue and disk growth from a single key — e.g. a leaked submit key driven in a
/// tight loop — without throttling legitimate bursts (a key that drains its queue
/// keeps submitting). Matches the standalone hub's `MAX_PENDING_PER_KEY`: the
/// submit-key control plane is a MACHINE client (Sakka, a CLI, automation), so it
/// gets the hub's generous machine bound, not the interactive upload path's
/// smaller per-user cap (50). Generous; legitimate use won't approach it.
const MAX_PENDING_JOBS_PER_SUBMIT_KEY: i64 = 1000;
const MAX_PARAMS_JSON_BYTES: usize = 8 * 1024;

/// The exact authenticated submit key, injected by `submit_auth_middleware`.
#[derive(Clone)]
struct SubmitKey {
    id: i64,
    hash: String,
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing baitai submit key" }).to_string(),
    )
        .into_response()
}

/// Accept ONLY `submit`-role baitai API keys. Worker keys, Sakka session cookies,
/// and user tokens are all rejected here.
async fn submit_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(token) = bearer_token(&req) else {
        return unauthorized();
    };
    let hash = super::auth::sha256_hex(token);
    match sakka_db::baitai_api_keys::find_by_hash(&state.pool, &hash).await {
        Ok(Some(k)) if k.role == "submit" => {
            let pool = state.pool.clone();
            let id = k.id;
            tokio::spawn(async move {
                let _ = sakka_db::baitai_api_keys::touch_last_used(&pool, id).await;
            });
            req.extensions_mut().insert(SubmitKey { id, hash });
            next.run(req).await
        }
        _ => unauthorized(),
    }
}

/// `POST /v1/baitai/submit` — enqueue an encode job for image/video kinds.
async fn submit(
    State(state): State<Arc<AppState>>,
    Extension(key): Extension<SubmitKey>,
    Json(req): Json<JobSubmit>,
) -> Result<Json<SubmitResponse>, ApiError> {
    // Only Sakka's authenticated media workflow may allocate manual variants.
    if req.params.as_ref().is_some_and(|p| {
        p.get(baitai_types::encoding::ENCODING_METADATA_KEY)
            .is_some()
    }) {
        return Err(ApiError::bad_request("encoding metadata is server-managed"));
    }
    // Image and video are handled here; blender stays on the admin-render endpoint.
    let quality = match req.kind {
        JobKind::Avif | JobKind::Jxl => DEFAULT_IMAGE_QUALITY,
        JobKind::Video => 0,
        JobKind::Blender => {
            return Err(ApiError::bad_request(
                "blender submission is not yet on the control plane",
            ));
        }
    };
    if req.media_filename.is_empty() {
        return Err(ApiError::bad_request("media_filename is required"));
    }
    // Path safety + existence. A submit key authorizes encoding EXISTING media —
    // not reading an arbitrary backend path. Without these checks a key holder
    // could mint a read cap for any path (the cap byte plane has no per-file
    // authz and bypasses the `is_private` gate), so refuse unsafe paths (400) and
    // require the file to exist (404), mirroring the admin render path.
    if crate::api::baitai_handler::is_unsafe_media_filename(&req.media_filename) {
        return Err(ApiError::bad_request("invalid media filename"));
    }
    // Bind the row and let the mint authority derive the backend from it — any
    // `backend` in the request body is ignored, so a key holder cannot steer a
    // cap onto a different backend (mirrors the admin render path).
    let row = sakka_db::media::find(&state.pool, &req.media_filename)
        .await?
        .ok_or_else(|| ApiError::not_found("no such media file"))?;
    // Per-submit-key in-flight ceiling: bound queue/disk growth from a single
    // (possibly leaked) submit key. The key drains its quota as jobs complete;
    // an over-ceiling submit is rejected (429) rather than enqueued.
    if sakka_db::baitai_jobs::count_pending_for_creator_key(&state.pool, key.id).await?
        >= MAX_PENDING_JOBS_PER_SUBMIT_KEY
    {
        return Err(ApiError::too_many_requests());
    }
    let params = req.params.as_ref().map(|v| v.to_string());
    if params
        .as_ref()
        .is_some_and(|json| json.len() > MAX_PARAMS_JSON_BYTES)
    {
        return Err(ApiError::bad_request("params are too large"));
    }
    // Mint submit-time caps + enqueue with the refs stored (the cap authority).
    let job_id = crate::api::baitai_submit::submit_key(
        &state,
        &row,
        req.space.as_deref(),
        req.kind,
        quality,
        params.as_deref(),
        key.id,
        &key.hash,
        MAX_PENDING_JOBS_PER_SUBMIT_KEY,
    )
    .await?
    .map_err(|e| ApiError::internal(format!("enqueue failed: {e}")))?;
    crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0);
    Ok(Json(SubmitResponse { job_id }))
}

/// `GET /v1/baitai/status/{id}` — read a job's status.
async fn status(
    State(state): State<Arc<AppState>>,
    Extension(key): Extension<SubmitKey>,
    Path(id): Path<i64>,
) -> Result<Json<JobStatusView>, ApiError> {
    let row = sakka_db::baitai_jobs::get_for_creator_key(&state.pool, id, key.id)
        .await?
        .ok_or_else(|| ApiError::not_found("no such job"))?;
    Ok(Json(JobStatusView {
        id: row.id,
        kind: row.kind,
        status: row.status,
        progress: row.progress,
        last_error: row.last_error,
    }))
}

/// The control-plane sub-router, gated by the submit-key middleware. Returns a
/// `Router<Arc<AppState>>`; state is applied when merged into the main router
/// (mirrors `baitai_handler::baitai_routes`).
pub fn baitai_control_routes(state: Arc<AppState>) -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/baitai/submit", post(submit))
        .route("/v1/baitai/status/{id}", get(status))
        .layer(middleware::from_fn_with_state(
            state,
            submit_auth_middleware,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tempfile::TempDir;
    use tower::ServiceExt;

    async fn state_with_submit_key(tmp: &std::path::Path) -> (Arc<AppState>, String) {
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await);
        let raw = "submit-secret";
        let hash = crate::api::auth::sha256_hex(raw);
        sakka_db::baitai_api_keys::create(&pool, &hash, "submit", "sakka")
            .await
            .unwrap();
        (state, raw.to_string())
    }

    /// Like `state_with_submit_key` but with a SECOND media backend "other"
    /// rooted at a distinct directory, so a same-named object on "other" is
    /// genuinely different bytes from the one on the default "local" backend.
    async fn state_with_two_backends(tmp: &std::path::Path) -> (Arc<AppState>, String) {
        let pool = sakka_db::test_support::pool().await;
        let mut st = crate::serve::test_app_state(tmp, pool.clone()).await;
        let other_dir = tmp.join("other-backend");
        st.media_backends.insert(
            "other".to_string(),
            Arc::new(sakka_media::local::LocalBackend::new(&other_dir)),
        );
        let raw = "submit-secret";
        let hash = crate::api::auth::sha256_hex(raw);
        sakka_db::baitai_api_keys::create(&pool, &hash, "submit", "sakka")
            .await
            .unwrap();
        (Arc::new(st), raw.to_string())
    }

    /// Seed a media DB row so submit's existence check passes.
    async fn seed_media(pool: &sakka_db::Pool, filename: &str) {
        sakka_db::media::upsert(
            pool,
            &sakka_db::media::MediaRow {
                filename: filename.to_string(),
                content_type: "image/png".into(),
                size: 10,
                sha256: "abc123".into(),
                uploaded_at: 1_000_000,
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }

    struct ObservedBody {
        rx: tokio::sync::mpsc::Receiver<Result<axum::body::Bytes, std::io::Error>>,
        started: Arc<tokio::sync::Notify>,
    }

    impl tokio_stream::Stream for ObservedBody {
        type Item = Result<axum::body::Bytes, std::io::Error>;

        fn poll_next(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<Self::Item>> {
            let result = self.rx.poll_recv(cx);
            if matches!(result, std::task::Poll::Ready(Some(_))) {
                self.started.notify_one();
            }
            result
        }
    }

    #[tokio::test]
    async fn held_submit_key_request_cannot_queue_after_revocation() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        let media_name = "ctf-submit-after-key-revocation.png";
        seed_media(&state.pool, media_name).await;
        let payload = serde_json::json!({
            "kind":"avif","media_filename":media_name,
            "space":null,"backend":null,"params":null
        })
        .to_string();
        let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
        let started = Arc::new(tokio::sync::Notify::new());
        body_tx
            .send(Ok(axum::body::Bytes::from_static(b"{")))
            .await
            .unwrap();
        let held = Request::builder()
            .method("POST")
            .uri("/v1/baitai/submit")
            .header("authorization", format!("Bearer {raw}"))
            .header("content-type", "application/json")
            .body(Body::from_stream(ObservedBody {
                rx: body_rx,
                started: started.clone(),
            }))
            .unwrap();
        let app = crate::api::router(state.clone());
        let in_flight = tokio::spawn({
            let app = app.clone();
            async move { app.oneshot(held).await.unwrap() }
        });
        tokio::time::timeout(std::time::Duration::from_secs(2), started.notified())
            .await
            .expect("submit request reached body extraction");
        sqlx::query("UPDATE baitai_api_keys SET revoked=TRUE WHERE key_hash=$1")
            .bind(crate::api::auth::sha256_hex(&raw))
            .execute(&state.pool)
            .await
            .unwrap();
        let fresh = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(payload.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);
        body_tx
            .send(Ok(axum::body::Bytes::from(payload[1..].to_string())))
            .await
            .unwrap();
        drop(body_tx);
        assert_eq!(in_flight.await.unwrap().status(), StatusCode::UNAUTHORIZED);
        assert!(
            sakka_db::baitai_jobs::list_recent(&state.pool, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn concurrent_submit_key_requests_do_not_exceed_pending_limit() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        let key = sakka_db::baitai_api_keys::find_by_hash(
            &state.pool,
            &crate::api::auth::sha256_hex(&raw),
        )
        .await
        .unwrap()
        .unwrap();
        let media_name = "ctf-submit-key-quota.png";
        seed_media(&state.pool, media_name).await;
        for _ in 0..(MAX_PENDING_JOBS_PER_SUBMIT_KEY - 1) {
            sakka_db::baitai_jobs::enqueue_with_refs(
                &state.pool,
                "seed.png",
                None,
                "local",
                "avif",
                80,
                None,
                None,
                Some(key.id),
                None,
                None,
            )
            .await
            .unwrap();
        }
        let payload = serde_json::json!({
            "kind":"avif","media_filename":media_name,
            "space":null,"backend":null,"params":null
        })
        .to_string();
        let app = crate::api::router(state.clone());
        let mut bodies = Vec::new();
        let mut starts = Vec::new();
        let mut requests = tokio::task::JoinSet::new();
        for _ in 0..32 {
            let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
            let started = Arc::new(tokio::sync::Notify::new());
            body_tx
                .send(Ok(axum::body::Bytes::from_static(b"{")))
                .await
                .unwrap();
            let held = Request::builder()
                .method("POST")
                .uri("/v1/baitai/submit")
                .header("authorization", format!("Bearer {raw}"))
                .header("content-type", "application/json")
                .body(Body::from_stream(ObservedBody {
                    rx: body_rx,
                    started: started.clone(),
                }))
                .unwrap();
            let app = app.clone();
            requests.spawn(async move { app.oneshot(held).await.unwrap().status() });
            bodies.push(body_tx);
            starts.push(started);
        }
        for started in starts {
            tokio::time::timeout(std::time::Duration::from_secs(3), started.notified())
                .await
                .expect("concurrent submit reached body extraction");
        }
        for body_tx in bodies {
            body_tx
                .send(Ok(axum::body::Bytes::from(payload[1..].to_string())))
                .await
                .unwrap();
        }
        let mut accepted = 0;
        while let Some(result) = requests.join_next().await {
            let status = result.unwrap();
            assert!(matches!(
                status,
                StatusCode::OK | StatusCode::TOO_MANY_REQUESTS
            ));
            if status == StatusCode::OK {
                accepted += 1;
            }
        }
        assert_eq!(accepted, 1, "only the last available slot may be used");
        assert_eq!(
            sakka_db::baitai_jobs::count_pending_for_creator_key(&state.pool, key.id)
                .await
                .unwrap(),
            MAX_PENDING_JOBS_PER_SUBMIT_KEY
        );
    }

    #[tokio::test]
    async fn submit_requires_a_submit_key() {
        let tmp = TempDir::new().unwrap();
        let (state, _raw) = state_with_submit_key(tmp.path()).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"a.png","space":null,"backend":null,"params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn worker_key_is_rejected_on_submit() {
        let tmp = TempDir::new().unwrap();
        let (state, _raw) = state_with_submit_key(tmp.path()).await;
        let wh = crate::api::auth::sha256_hex("worker-key");
        sakka_db::baitai_api_keys::create(&state.pool, &wh, "worker", "w")
            .await
            .unwrap();
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", "Bearer worker-key")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"a.png","space":null,"backend":null,"params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::UNAUTHORIZED,
            "worker key must not submit"
        );
    }

    #[tokio::test]
    async fn submit_rejects_missing_media() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        // No seed → the referenced media does not exist.
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"ghost/missing.png","space":null,"backend":null,"params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NOT_FOUND,
            "submit for absent media must be 404"
        );
    }

    #[tokio::test]
    async fn submit_rejects_unsafe_filename() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"../../etc/passwd","space":null,"backend":null,"params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "a traversal filename must be 400"
        );
    }

    #[tokio::test]
    async fn submit_enqueues_and_returns_job_id() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        seed_media(&state.pool, "blog/cat.png").await;
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"blog/cat.png","space":"blog","backend":null,"params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let parsed: baitai_types::SubmitResponse = serde_json::from_slice(&bytes).unwrap();
        let row = sakka_db::baitai_jobs::get(&state.pool, parsed.job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.media_filename, "blog/cat.png");
        assert_eq!(row.kind, "avif");
        assert_eq!(row.status, "pending");
    }

    #[tokio::test]
    async fn submit_rejects_blender_scope_boundary() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"blender","media_filename":"s.blend","space":null,"backend":null,"params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn submit_key_cannot_store_oversized_params() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        seed_media(&state.pool, "oversized-params.png").await;
        let body = serde_json::json!({
            "kind": "avif",
            "media_filename": "oversized-params.png",
            "space": null,
            "backend": null,
            "params": {"padding": "x".repeat(16 * 1024)}
        });
        let response = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            sakka_db::baitai_jobs::list_recent(&state.pool, 1)
                .await
                .unwrap()
                .is_empty(),
            "rejected params must not leave a queued job",
        );
    }

    #[tokio::test]
    async fn status_returns_job_state() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        let owner = sakka_db::baitai_api_keys::find_by_hash(
            &state.pool,
            &crate::api::auth::sha256_hex(&raw),
        )
        .await
        .unwrap()
        .unwrap();
        let id = sakka_db::baitai_jobs::enqueue_with_refs(
            &state.pool,
            "blog/cat.png",
            Some("blog"),
            &state.default_backend,
            "avif",
            80,
            None,
            None,
            Some(owner.id),
            None,
            None,
        )
        .await
        .unwrap();
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/baitai/status/{id}"))
                    .header("authorization", format!("Bearer {raw}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let view: baitai_types::JobStatusView = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(view.id, id);
        assert_eq!(view.status, "pending");
    }

    #[tokio::test]
    async fn another_submit_key_cannot_read_job_status() {
        let tmp = TempDir::new().unwrap();
        let (state, owner_raw) = state_with_submit_key(tmp.path()).await;
        let owner = sakka_db::baitai_api_keys::find_by_hash(
            &state.pool,
            &crate::api::auth::sha256_hex(&owner_raw),
        )
        .await
        .unwrap()
        .unwrap();
        sakka_db::baitai_api_keys::create(
            &state.pool,
            &crate::api::auth::sha256_hex("other-submit"),
            "submit",
            "other",
        )
        .await
        .unwrap();
        let id = sakka_db::baitai_jobs::enqueue_with_refs(
            &state.pool,
            "blog/cat.png",
            Some("blog"),
            &state.default_backend,
            "avif",
            80,
            None,
            None,
            Some(owner.id),
            None,
            None,
        )
        .await
        .unwrap();
        let response = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/baitai/status/{id}"))
                    .header("authorization", "Bearer other-submit")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    /// A submit key must NOT be able to steer the minted cap onto a caller-chosen
    /// backend. The mint authority derives the backend from the media row alone;
    /// any `backend` in the request body is ignored. Here the row for
    /// `blog/cat.png` lives on "local", but a same-named object (with no DB row)
    /// is planted on "other"; a submit requesting "other" must still mint a read
    /// cap bound to "local" — otherwise a key holder could read a cross-backend
    /// object that bypasses the `is_private` gate.
    #[tokio::test]
    async fn submit_cap_binds_row_backend_not_caller_backend() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_two_backends(tmp.path()).await;
        // The media row lives on "local".
        seed_media(&state.pool, "blog/cat.png").await;
        // Plant distinct bytes at ("other", blog/cat.png) — NOT a registered row.
        state
            .backend("other")
            .unwrap()
            .upload("blog/cat.png", b"OTHER-BACKEND-SECRET", "image/png")
            .await
            .unwrap();

        // Submit requesting backend "other".
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"blog/cat.png","space":"blog","backend":"other","params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let parsed: baitai_types::SubmitResponse = serde_json::from_slice(&bytes).unwrap();

        // The minted read cap must bind the ROW's backend ("local"), not "other".
        let row = sakka_db::baitai_jobs::get(&state.pool, parsed.job_id)
            .await
            .unwrap()
            .unwrap();
        let dl = row.download_url.expect("submit stores a download_url");
        let cap = dl
            .strip_prefix("/media-cap/")
            .expect("relative media-cap ref");
        let now = sakka_content::dates::now_seconds() as u64;
        let payload =
            sakka_auth::media_cap::validate_media_cap(state.share_secret.as_bytes(), cap, now)
                .expect("cap must validate");
        assert_eq!(
            payload.backend, "local",
            "cap must bind the row's real backend, not the caller-supplied one"
        );
        assert_eq!(payload.media_path, "blog/cat.png");
    }

    /// A single submit key must not fill the queue unboundedly: once it has
    /// `MAX_PENDING_JOBS_PER_SUBMIT_KEY` in-flight jobs, further submits are
    /// rejected (429) and the pending count stops at the ceiling. Without it a
    /// leaked key could flood the queue/disk from one credential.
    #[tokio::test]
    async fn submit_rejects_over_the_per_key_ceiling() {
        let tmp = TempDir::new().unwrap();
        let (state, raw) = state_with_submit_key(tmp.path()).await;
        seed_media(&state.pool, "blog/cat.png").await;

        // Resolve the submit key's id — the attribution basis for the ceiling.
        let kid = sakka_db::baitai_api_keys::find_by_hash(
            &state.pool,
            &crate::api::auth::sha256_hex("submit-secret"),
        )
        .await
        .unwrap()
        .unwrap()
        .id;

        // Fill the key's in-flight quota to the ceiling (seed directly for speed).
        for i in 0..MAX_PENDING_JOBS_PER_SUBMIT_KEY {
            sakka_db::baitai_jobs::enqueue_with_refs(
                &state.pool,
                &format!("blog/seed{i}.png"),
                Some("blog"),
                "local",
                "avif",
                80,
                None,
                None,      // created_by (Sakka user)
                Some(kid), // created_by_key (the submit key)
                None,
                None,
            )
            .await
            .unwrap();
        }
        assert_eq!(
            sakka_db::baitai_jobs::count_pending_for_creator_key(&state.pool, kid)
                .await
                .unwrap(),
            MAX_PENDING_JOBS_PER_SUBMIT_KEY,
            "precondition: the key is exactly at the ceiling"
        );

        // The next submit must be rejected (429), not enqueued.
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baitai/submit")
                    .header("authorization", format!("Bearer {raw}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"avif","media_filename":"blog/cat.png","space":"blog","params":null}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::TOO_MANY_REQUESTS,
            "over-ceiling submit must be rejected"
        );

        // The count must not have advanced past the ceiling.
        assert_eq!(
            sakka_db::baitai_jobs::count_pending_for_creator_key(&state.pool, kid)
                .await
                .unwrap(),
            MAX_PENDING_JOBS_PER_SUBMIT_KEY,
            "the rejected submit must not have enqueued a job"
        );
    }
}
