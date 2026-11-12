//! The hub's control plane: clients (Sakka, a CLI) submit jobs and read status,
//! authenticated by a `submit`-role key. The client mints the capability refs
//! and includes them; the hub stores and relays them.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use baitai_types::HubSubmit;
use serde::{Deserialize, Serialize};

use crate::auth::{KeyId, submit_auth};
use crate::{HubError, HubState};

/// Per-submit-key cap on in-flight (`pending` + `processing`) jobs. Bounds queue
/// and disk growth from a single key — e.g. a leaked submit key driven in a tight
/// loop — without throttling legitimate bursts (a key that drains its queue keeps
/// submitting). Generous; legitimate use won't approach it.
const MAX_PENDING_PER_KEY: i64 = 1000;

/// Max accepted length for a media path or capability-URL field. Bounds per-row
/// storage so a single submit can't inflate a row toward the body limit.
const MAX_FIELD_LEN: usize = 2048;
const MAX_PARAMS_LEN: usize = 8 * 1024;

fn validate_outputs(req: &HubSubmit) -> Result<(), HubError> {
    let formats: Vec<&str> = req
        .outputs
        .iter()
        .map(|output| output.format.as_str())
        .collect();
    let valid = match req.kind {
        baitai_types::JobKind::Avif => formats == ["avif"],
        baitai_types::JobKind::Jxl => formats == ["jxl"],
        baitai_types::JobKind::Video => formats == ["mp4"] || formats == ["mp4", "av1"],
        baitai_types::JobKind::Blender => formats == ["png"] || formats == ["jpeg"],
    };
    if !valid {
        return Err(HubError::bad_request("outputs do not match the job kind"));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitResponse {
    pub job_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobStatus {
    pub id: i64,
    pub kind: String,
    pub status: String,
    pub progress: i64,
    pub last_error: Option<String>,
}

/// `POST /v1/jobs` — enqueue a job (attributed to the submitting key).
async fn submit(
    State(state): State<Arc<HubState>>,
    Extension(KeyId(kid)): Extension<KeyId>,
    Json(req): Json<HubSubmit>,
) -> Result<Json<SubmitResponse>, HubError> {
    if req.media_filename.is_empty() {
        return Err(HubError::bad_request("media_filename is required"));
    }
    // Bound per-field sizes so a row can't be inflated toward the request body
    // limit (defense against storage amplification).
    if req.media_filename.len() > MAX_FIELD_LEN
        || req.download_url.len() > MAX_FIELD_LEN
        || req.backend.len() > MAX_FIELD_LEN
        || req
            .space
            .as_deref()
            .is_some_and(|s| s.len() > MAX_FIELD_LEN)
        || req
            .outputs
            .iter()
            .any(|o| o.url.len() > MAX_FIELD_LEN || o.format.len() > 64)
    {
        return Err(HubError::bad_request(
            "a media path or capability URL is too long",
        ));
    }
    validate_outputs(&req)?;
    let params = req.params.as_ref().map(|v| v.to_string());
    if params
        .as_ref()
        .is_some_and(|json| json.len() > MAX_PARAMS_LEN)
    {
        return Err(HubError::bad_request("params are too large"));
    }
    let outputs_json = serde_json::to_string(&req.outputs)
        .map_err(|_| HubError::internal("could not serialize output refs"))?;
    let admitted = crate::db::jobs::enqueue_authorized(
        &state.pool,
        &req.media_filename,
        req.space.as_deref(),
        &req.backend,
        req.kind.as_str(),
        req.quality,
        params.as_deref(),
        kid,
        &req.download_url,
        &outputs_json,
        MAX_PENDING_PER_KEY,
    )
    .await?;
    let job_id = match admitted {
        Some(id) => id,
        None if !crate::db::keys::is_active(&state.pool, kid, "submit").await? => {
            return Err(HubError(
                StatusCode::UNAUTHORIZED,
                "submit key revoked".into(),
            ));
        }
        None => return Err(HubError::too_many("submit quota exceeded")),
    };
    state.emit(job_id, "pending", 0);
    Ok(Json(SubmitResponse { job_id }))
}

/// `GET /v1/jobs/{id}` — read a job's status.
async fn status(
    State(state): State<Arc<HubState>>,
    Extension(KeyId(kid)): Extension<KeyId>,
    Path(id): Path<i64>,
) -> Result<Json<JobStatus>, HubError> {
    let row = crate::db::jobs::get_for_creator(&state.pool, id, kid)
        .await?
        .ok_or_else(|| HubError::not_found("no such job"))?;
    Ok(Json(JobStatus {
        id: row.id,
        kind: row.kind,
        status: row.status,
        progress: row.progress,
        last_error: row.last_error,
    }))
}

/// Control-plane routes, gated by the submit-key middleware.
pub fn control_routes(state: Arc<HubState>) -> Router<Arc<HubState>> {
    Router::new()
        .route("/v1/jobs", post(submit))
        .route("/v1/jobs/{id}", get(status))
        .layer(axum::middleware::from_fn_with_state(state, submit_auth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    async fn state_with_key(role: &str, raw: &str) -> Arc<HubState> {
        let pool = crate::db::init_in_memory().await.unwrap();
        let st = HubState::new(pool);
        crate::db::keys::create(&st.pool, &crate::auth::sha256_hex(raw), role, "t")
            .await
            .unwrap();
        st
    }

    fn submit_body() -> String {
        serde_json::json!({
            "kind": "avif", "media_filename": "blog/cat.png", "space": "blog",
            "backend": "local", "quality": 80, "params": null,
            "download_url": "/media-cap/r",
            "outputs": [{"format": "avif", "url": "/media-cap/w"}]
        })
        .to_string()
    }

    #[tokio::test]
    async fn submit_requires_a_submit_key() {
        let st = state_with_key("worker", "wkey").await; // only a worker key exists
        // No auth → 401.
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs")
                    .header("content-type", "application/json")
                    .body(Body::from(submit_body()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        // A worker key must not submit.
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs")
                    .header("authorization", "Bearer wkey")
                    .header("content-type", "application/json")
                    .body(Body::from(submit_body()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn submit_rejects_an_oversized_field() {
        let st = state_with_key("submit", "skey").await;
        let long = "a".repeat(3000); // exceeds MAX_FIELD_LEN
        let body = serde_json::json!({
            "kind": "avif", "media_filename": long, "space": "blog",
            "backend": "local", "quality": 80, "params": null,
            "download_url": "/media-cap/r",
            "outputs": [{"format": "avif", "url": "/media-cap/w"}]
        })
        .to_string();
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs")
                    .header("authorization", "Bearer skey")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "oversized field must be rejected"
        );
    }

    #[tokio::test]
    async fn submit_stores_job_and_status_reads_it() {
        let st = state_with_key("submit", "skey").await;
        let res = crate::router(st.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs")
                    .header("authorization", "Bearer skey")
                    .header("content-type", "application/json")
                    .body(Body::from(submit_body()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let parsed: SubmitResponse = serde_json::from_slice(&bytes).unwrap();

        let row = crate::db::jobs::get(&st.pool, parsed.job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.media_filename, "blog/cat.png");
        assert_eq!(row.download_url.as_deref(), Some("/media-cap/r"));
        assert!(row.outputs_json.as_deref().unwrap().contains("avif"));

        // Status endpoint returns it.
        let res = crate::router(st)
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/jobs/{}", parsed.job_id))
                    .header("authorization", "Bearer skey")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        let s: JobStatus = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(s.status, "pending");
    }
}
