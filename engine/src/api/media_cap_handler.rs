//! Unauthenticated capability media endpoints (presigned-URL style).
//!
//! `GET/PUT /media-cap/{cap}` — the `cap` (a signed [`sakka_auth::media_cap`]
//! token) IS the authorization. The media path lives inside the signed payload,
//! so a holder can reach exactly one path with exactly one operation until the
//! cap expires — no login, no traversal. Backs the baitai byte plane: a worker
//! fetches a job's source and pushes its variants using short-lived caps minted
//! at claim time.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use sakka_auth::media_cap::{CapOp, validate_media_cap};

use super::ApiError;
use crate::serve::AppState;

/// Capability body cap (matches the media upload route + the worker variant cap).
const MAX_CAP_BODY_BYTES: usize = 55 * 1024 * 1024;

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
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    let bytes = backend.get(&p.media_path).await?;
    Ok((StatusCode::OK, bytes).into_response())
}

/// `PUT /media-cap/{cap}` — store the variant the cap authorizes (write op only).
async fn put_cap(
    State(state): State<Arc<AppState>>,
    Path(cap): Path<String>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let p = validate_media_cap(state.share_secret.as_bytes(), &cap, now_ts())
        .map_err(|_| ApiError::forbidden("invalid or expired capability"))?;
    if p.op != CapOp::Write {
        return Err(ApiError::forbidden("capability does not permit writing"));
    }
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    let ct = content_type_for_path(&p.media_path);
    // Deterministic path; a retried upload overwrites idempotently.
    let _ = backend.delete(&p.media_path).await;
    backend.upload(&p.media_path, &body, ct).await?;
    Ok(StatusCode::NO_CONTENT)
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
        let cap = create_media_cap(
            state.share_secret.as_bytes(),
            &backend,
            "blog/cat.png",
            CapOp::Read,
            now() + 3600,
        );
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
        let cap = create_media_cap(
            state.share_secret.as_bytes(),
            &backend,
            "blog/.variants/cat.png.avif",
            CapOp::Write,
            now() + 3600,
        );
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
        let cap = create_media_cap(
            state.share_secret.as_bytes(),
            &backend,
            "x.avif",
            CapOp::Read,
            now() + 3600,
        );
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
        let cap = create_media_cap(
            state.share_secret.as_bytes(),
            &backend,
            "x.png",
            CapOp::Write,
            now() + 3600,
        );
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
        let cap = create_media_cap(
            state.share_secret.as_bytes(),
            &backend,
            "blog/cat.png",
            CapOp::Read,
            now() - 10,
        );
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
        let cap = create_media_cap(
            state.share_secret.as_bytes(),
            &backend,
            "blog/cat.png",
            CapOp::Read,
            now() + 3600,
        );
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
