//! Unauthenticated capability media endpoints (presigned-URL style).
//!
//! `GET/PUT /media-cap/{cap}` — the `cap` (a signed [`sakka_auth::media_cap`]
//! token) IS the authorization, bound to one canonical source revision. The
//! byte plane rejects changed or uncertain sources even before token expiry.
//! Submit and explicit retry mint the refs; dispatch relays them to workers.
//! Output writes authenticate and acquire shared admission before buffering,
//! then retain that admission through owned storage completion.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use sakka_auth::media_cap::{CapOp, MediaCapPayload, create_media_cap, validate_media_cap};

use super::ApiError;
use crate::serve::AppState;

/// Capability body cap (matches the media upload route + the worker variant cap).
pub(super) const MAX_CAP_BODY_BYTES: usize = 55 * 1024 * 1024;

fn now_ts() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Storage content-type for a variant/source path. Explicit for the variant
/// types baitai produces; octet-stream otherwise.
fn content_type_for_path(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "avif" => "image/avif",
        "jxl" => "image/jxl",
        "webp" => "image/webp",
        "mp4" | "av1" => "video/mp4",
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// `GET /media-cap/{cap}` — serve the source the cap authorizes (read op only).
async fn get_cap(
    State(state): State<Arc<AppState>>,
    Path(cap): Path<String>,
) -> Result<Response, ApiError> {
    let p = validate_media_cap(state.share_secret.as_bytes(), &cap, now_ts())
        .map_err(|_| ApiError::forbidden("invalid or expired capability"))?;
    if p.op != CapOp::Read {
        return Err(ApiError::forbidden("capability does not permit reading"));
    }
    let bytes = read_bound(&state, &p).await?;
    Ok((StatusCode::OK, bytes).into_response())
}

/// `PUT /media-cap/{cap}` — store the variant the cap authorizes (write op only).
async fn put_cap(
    State(state): State<Arc<AppState>>,
    Path(cap): Path<String>,
    request: Request,
) -> Result<StatusCode, ApiError> {
    let p = validate_media_cap(state.share_secret.as_bytes(), &cap, now_ts())
        .map_err(|_| ApiError::forbidden("invalid or expired capability"))?;
    if p.op != CapOp::Write {
        return Err(ApiError::forbidden("capability does not permit writing"));
    }
    store_output(state, p, request).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn verify_source(state: &AppState, p: &MediaCapPayload) -> Result<(), ApiError> {
    let token = create_media_cap(
        state.share_secret.as_bytes(),
        &p.backend,
        &p.media_path,
        p.op,
        p.expires_at,
        &p.source_filename,
        &p.source_version,
    );
    let token_hash = super::auth::sha256_hex(&token);
    if sakka_db::media_cap_revocations::contains(&state.pool, &token_hash).await? {
        return Err(ApiError::forbidden("media capability was revoked"));
    }
    if sakka_db::media::versions::get(&state.pool, &p.source_filename)
        .await?
        .as_deref()
        != Some(p.source_version.as_str())
        || sakka_db::media::uploads::read_blocked(&state.pool, &p.source_filename).await?
    {
        return Err(ApiError::forbidden("media capability source has changed"));
    }
    let row = sakka_db::media::find(&state.pool, &p.source_filename)
        .await?
        .ok_or_else(|| ApiError::forbidden("media capability source is no longer indexed"))?;
    if row.backend != p.backend {
        return Err(ApiError::forbidden("media capability backend has changed"));
    }
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::forbidden("media capability backend is unavailable"))?;
    sakka_media::local_identity::validate(backend.as_ref(), &p.source_filename)
        .await
        .map_err(|_| ApiError::forbidden("media capability source has changed"))?;
    Ok(())
}

pub(crate) async fn read_bound(state: &AppState, p: &MediaCapPayload) -> Result<Vec<u8>, ApiError> {
    if p.op != CapOp::Read || p.media_path != p.source_filename {
        return Err(ApiError::forbidden(
            "capability does not permit source reading",
        ));
    }
    verify_source(state, p).await?;
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    let data = backend.get(&p.media_path).await?;
    verify_source(state, p).await?;
    Ok(data)
}

pub(crate) async fn store_output(
    state: Arc<AppState>,
    capability: MediaCapPayload,
    request: Request,
) -> Result<(), ApiError> {
    if capability.op != CapOp::Write || !sakka_media::is_variant_path(&capability.media_path) {
        return Err(ApiError::forbidden(
            "capability does not permit variant writing",
        ));
    }
    verify_source(&state, &capability).await?;
    let permit = state
        .upload_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "media upload capacity is busy".into(),
            )
        })?;
    let body = axum::body::to_bytes(request.into_body(), MAX_CAP_BODY_BYTES)
        .await
        .map_err(|error| {
            if std::error::Error::source(&error)
                .is_some_and(|source| source.is::<http_body_util::LengthLimitError>())
            {
                ApiError(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "worker output is too large".into(),
                )
            } else {
                ApiError::bad_request("failed to read worker output")
            }
        })?;
    tokio::spawn(async move {
        let _permit = permit;
        write_bound(&state, &capability, body).await
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "worker output task failed");
        ApiError::internal("worker output storage failed")
    })?
}

async fn write_bound(state: &AppState, p: &MediaCapPayload, body: Bytes) -> Result<(), ApiError> {
    verify_source(state, p).await?;
    let Some(mut claim) = sakka_db::media::uploads::acquire_for_version(
        &state.pool,
        &p.source_filename,
        &p.source_version,
        &p.backend,
    )
    .await?
    else {
        verify_source(state, p).await?;
        return Err(ApiError::conflict("file has an active operation"));
    };
    claim.storage_confirmed();
    verify_source(state, p).await?;
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    claim.storage_started();
    let result: anyhow::Result<()> = async {
        backend.delete(&p.media_path).await?;
        backend
            .upload(&p.media_path, &body, content_type_for_path(&p.media_path))
            .await?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        claim.uncertain().await?;
        tracing::error!(%error, "worker output storage outcome is uncertain");
        return Err(ApiError::internal("worker output storage failed"));
    }
    claim.storage_confirmed();
    claim.finish().await?;
    Ok(())
}

/// The capability media routes. No auth layer — the cap self-authenticates.
/// Returns `Router<Arc<AppState>>`; state is applied when merged into the main
/// router (mirrors the other baitai sub-routers).
pub fn media_cap_routes() -> Router<Arc<AppState>> {
    Router::new().route(
        "/media-cap/{cap}",
        get(get_cap)
            .put(put_cap)
            .layer(DefaultBodyLimit::max(MAX_CAP_BODY_BYTES)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use sakka_auth::media_cap::create_media_cap;
    use tempfile::TempDir;
    use tower::ServiceExt;

    mod canceled_job;

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    async fn test_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    async fn bound_cap(
        state: &Arc<AppState>,
        backend: &str,
        path: &str,
        op: CapOp,
        expiry: u64,
    ) -> String {
        let source = if sakka_media::is_variant_path(path) {
            "blog/cat.png"
        } else {
            path
        };
        if sakka_db::media::find(&state.pool, source)
            .await
            .unwrap()
            .is_none()
        {
            if state.backend(backend).unwrap().get(source).await.is_err() {
                state
                    .backend(backend)
                    .unwrap()
                    .upload_new(source, b"original", "image/png")
                    .await
                    .unwrap();
            }
            sakka_db::media::upsert(
                &state.pool,
                &sakka_db::media::MediaRow {
                    filename: source.into(),
                    content_type: "image/png".into(),
                    size: 8,
                    sha256: "test-source".into(),
                    uploaded_at: 1,
                    uploaded_by: None,
                    backend: backend.into(),
                    is_private: false,
                    probe_json: None,
                },
            )
            .await
            .unwrap();
        }
        let version = sakka_db::media::versions::ensure(&state.pool, source)
            .await
            .unwrap();
        create_media_cap(
            state.share_secret.as_bytes(),
            backend,
            path,
            op,
            expiry,
            source,
            &version,
        )
    }

    #[tokio::test]
    async fn read_cap_serves_the_source() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        state
            .backend(&backend)
            .unwrap()
            .upload("blog/cat.png", b"PNGBYTES", "image/png")
            .await
            .unwrap();
        let cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() + 3600).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        assert_eq!(&bytes[..], b"PNGBYTES");
    }

    #[tokio::test]
    async fn write_cap_stores_the_variant() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(
            &state,
            &backend,
            "blog/.variants/cat.png.avif",
            CapOp::Write,
            now() + 3600,
        )
        .await;
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::from(b"AVIFBYTES".to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let stored = state
            .backend(&backend)
            .unwrap()
            .get("blog/.variants/cat.png.avif")
            .await
            .unwrap();
        assert_eq!(&stored[..], b"AVIFBYTES");
    }

    #[tokio::test]
    async fn read_cap_cannot_write() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "x.avif", CapOp::Read, now() + 3600).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::from(vec![1, 2, 3]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "a read cap must not write"
        );
    }

    #[tokio::test]
    async fn write_cap_cannot_read() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "x.png", CapOp::Write, now() + 3600).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "a write cap must not read"
        );
    }

    #[tokio::test]
    async fn expired_cap_is_forbidden() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() - 10).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "expired cap must be rejected"
        );
    }

    #[tokio::test]
    async fn tampered_cap_is_forbidden() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() + 3600).await;
        let mut chars: Vec<char> = cap.chars().collect();
        let mid = chars.len() / 2;
        chars[mid] = if chars[mid] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{tampered}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "tampered cap must be rejected"
        );
    }
}
