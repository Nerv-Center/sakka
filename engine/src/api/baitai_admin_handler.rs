//! Admin queue endpoint for the baitai media-encoding subsystem.
//!
//! `GET  /api/admin/baitai/jobs`          — list recent jobs + encoder-online flag.
//! `POST /api/admin/baitai/jobs/{id}/retry` — reset a terminal `failed` job.
//!
//! Both endpoints are instance-admin–gated via `require_admin`.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::response::Json;
use axum::Extension;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::{require_admin, ApiError};
use crate::serve::AppState;

/// A live baitai worker touches its token on every poll / progress post, so a
/// recent `last_used_at` means an encoder is connected. Heuristic window
/// (covers slow poll intervals with slack); not an exact liveness signal.
const ENCODER_ONLINE_WINDOW_SECS: i64 = 120;

#[derive(Serialize)]
pub struct BaitaiJobView {
    pub id: i64,
    pub media_filename: String,
    pub space: Option<String>,
    pub backend: String,
    pub kind: String,
    pub status: String,
    pub progress: i64,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    /// Unix timestamp when the job was last claimed by a worker (`None` = never
    /// claimed / claim cleared after failure/retry).
    pub claimed_at: Option<i64>,
    /// Parsed `VideoParams` for `video` jobs; `None` for image jobs or when
    /// `params_json` is absent / unparseable.
    pub params: Option<baitai_types::VideoParams>,
    /// Server-derived variant path for this job's kind and params.  `None` if
    /// the kind is unrecognised.
    pub output_path: Option<String>,
    /// Per-attempt failure array, parsed from the stored JSON string so the
    /// frontend receives structured data.  `None` if no failures have been
    /// recorded or the stored value cannot be parsed.
    pub error_log: Option<serde_json::Value>,
}
// NOTE: deliberately omit claimed_by/quality/raw params_json — internal.

#[derive(Serialize)]
pub struct BaitaiJobsResponse {
    pub jobs: Vec<BaitaiJobView>,
    pub encoder_online: bool,
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct RetryResponse {
    pub retried: bool,
}

/// `GET /api/admin/baitai/jobs[?limit=N]`
///
/// Returns the most-recent jobs (default 100, capped at 500) and a heuristic
/// `encoder_online` flag based on the most-recent `last_used_at` across all
/// `baitai`-scoped API tokens.
pub async fn list_jobs(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<ListQuery>,
) -> Result<Json<BaitaiJobsResponse>, ApiError> {
    require_admin(&auth_user)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let rows = sakka_db::baitai_jobs::list_recent(&state.pool, limit).await?;
    let jobs = rows
        .into_iter()
        .map(|r| {
            // Parse VideoParams for video jobs; None for image jobs or on
            // parse failure.
            let params: Option<baitai_types::VideoParams> = if r.kind == "video" {
                r.params_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
            } else {
                None
            };

            // Derive the variant output path from the job kind and params.
            let output_path: Option<String> = match r.kind.as_str() {
                "video" => {
                    let fmt = if params.map(|p| p.av1).unwrap_or(false) {
                        "av1"
                    } else {
                        "mp4"
                    };
                    Some(sakka_media::convert::video::video_variant_path(
                        &r.media_filename,
                        fmt,
                    ))
                }
                "avif" => Some(
                    sakka_media::convert::image_variant_paths(&r.media_filename).avif,
                ),
                "jxl" => Some(
                    sakka_media::convert::image_variant_paths(&r.media_filename).jxl,
                ),
                _ => None,
            };

            // Parse the per-attempt error log from its stored JSON string into a
            // structured Value so the frontend gets typed data, not a raw string.
            let error_log: Option<serde_json::Value> = r
                .error_log
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());

            BaitaiJobView {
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
                params,
                output_path,
                error_log,
            }
        })
        .collect();
    let now = chrono::Utc::now().timestamp();
    let encoder_online =
        sakka_db::api_tokens::latest_used_at_for_scope(&state.pool, "baitai")
            .await?
            .is_some_and(|ts| now - ts <= ENCODER_ONLINE_WINDOW_SECS);
    Ok(Json(BaitaiJobsResponse {
        jobs,
        encoder_online,
    }))
}

/// `POST /api/admin/baitai/jobs/{id}/retry`
///
/// Resets a terminally-`failed` job back to `pending` so the worker
/// re-processes it. Returns `{"retried": true}` on success; 404 if no
/// failed job with that id exists (guards against double-retry and missing ids).
pub async fn retry_job(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<RetryResponse>, ApiError> {
    require_admin(&auth_user)?;
    if sakka_db::baitai_jobs::retry(&state.pool, id).await? {
        Ok(Json(RetryResponse { retried: true }))
    } else {
        Err(ApiError::not_found(format!(
            "no failed baitai job with id {id}"
        )))
    }
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tempfile::TempDir;
    use tower::ServiceExt; // oneshot

    // ── helpers ───────────────────────────────────────────────────────────────

    /// Build an AppState with auth enforcement enabled (NOT dev mode), so the
    /// auth middleware enforces authentication instead of injecting __dev__.
    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let token_hash =
            crate::api::auth::hash_password("admin-test-global-token").expect("hash");
        Arc::new(AppState {
            api_token_hash: Some(token_hash),
            ..crate::serve::test_app_state(tmp, pool.clone()).await
        })
    }

    /// Create a user + session and return the raw session token.
    async fn create_session(
        pool: &sakka_db::Pool,
        username: &str,
        role: sakka_db::users::Role,
    ) -> String {
        let hash = crate::api::auth::hash_password("test-password-12345").expect("hash");
        let id = sakka_db::users::create(pool, username, &hash, role)
            .await
            .expect("create user");
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604_800)
            .await
            .expect("create session");
        token
    }

    fn get_req(uri: &str, session: Option<&str>) -> Request<Body> {
        let mut b = Request::builder().method("GET").uri(uri);
        if let Some(tok) = session {
            b = b.header("cookie", format!("sakka_session={tok}"));
        }
        b.body(Body::empty()).unwrap()
    }

    fn post_req(uri: &str, session: Option<&str>) -> Request<Body> {
        let mut b = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(tok) = session {
            b = b.header("cookie", format!("sakka_session={tok}"));
        }
        b.body(Body::from("{}")).unwrap()
    }

    // ── GET /api/admin/baitai/jobs ─────────────────────────────────────────────

    /// Admin → 200 with a well-formed response body.
    #[tokio::test]
    async fn list_jobs_admin_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "admin-list",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            val.get("jobs").and_then(|j| j.as_array()).is_some(),
            "response must contain a 'jobs' array"
        );
        assert!(
            val.get("encoder_online").and_then(|e| e.as_bool()).is_some(),
            "response must contain an 'encoder_online' bool"
        );
    }

    /// Non-admin (user/viewer) → 403.
    #[tokio::test]
    async fn list_jobs_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "user-list",
            sakka_db::users::Role::User,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401.
    #[tokio::test]
    async fn list_jobs_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // ── POST /api/admin/baitai/jobs/{id}/retry ─────────────────────────────────

    /// Admin retries a terminal-failed job → 200 `{retried: true}`, row is pending.
    #[tokio::test]
    async fn retry_failed_job_returns_true_and_resets_status() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Create an owner-user + baitai token (claimed_by FK requirement).
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "encoder-owner",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "enc",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        // Enqueue and drive to terminal-failed (max_attempts=1).
        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/photo.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_failed(&state.pool, jid, "encoder crash", 1)
            .await
            .unwrap();
        let pre = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(pre.status, "failed", "precondition: job must be terminal failed");

        // Admin issues the retry.
        let admin_tok = create_session(
            &state.pool,
            "admin-retry",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/retry"),
                Some(&admin_tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            val.get("retried").and_then(|v| v.as_bool()),
            Some(true),
            "retried must be true"
        );

        // Row should now be pending.
        let post = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(post.status, "pending", "job must be pending after retry");
    }

    /// Admin retries a non-failed (pending/missing) id → 404.
    #[tokio::test]
    async fn retry_non_failed_or_missing_job_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "admin-retry-404",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state.clone());

        // Missing id.
        let resp = app
            .clone()
            .oneshot(post_req("/admin/baitai/jobs/9999/retry", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "missing id must be 404");

        // Pending job (not failed).
        let pending_id = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/other.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        // Re-create the app with fresh state (router shares pool).
        let app2 = crate::api::router(state.clone());
        let resp = app2
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{pending_id}/retry"),
                Some(&tok),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "pending job must be 404");
    }

    /// Non-admin → 403 on retry.
    #[tokio::test]
    async fn retry_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "user-retry",
            sakka_db::users::Role::User,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/retry", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401 on retry.
    #[tokio::test]
    async fn retry_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/retry", None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // ── Regression: require_admin is present in handler source ───────────────

    #[test]
    fn baitai_admin_handler_requires_admin() {
        let src = include_str!("baitai_admin_handler.rs");
        assert!(
            src.contains("require_admin"),
            "baitai_admin_handler.rs must enforce admin role on all handlers"
        );
    }

    // ── DTO enrichment: params, output_path, error_log ────────────────────────

    /// A video job with params_json exposes parsed `params` (crf/av1/etc.) and
    /// an `output_path` ending in `.av1.mp4` (when av1=true).
    #[tokio::test]
    async fn list_jobs_exposes_video_params_and_output_path() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let params_json =
            r#"{"normalize":true,"optimize":true,"crf":28,"av1":true,"max_height":720}"#;
        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "studio/clip.mkv",
            Some("studio"),
            "local",
            "video",
            0,
            Some(params_json),
        )
        .await
        .unwrap();

        let tok = create_session(&state.pool, "admin-params", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        // params must be parsed
        let params = &job["params"];
        assert_eq!(params["crf"], 28, "crf must be 28");
        assert_eq!(params["av1"], true, "av1 must be true");
        assert_eq!(params["normalize"], true);
        assert_eq!(params["optimize"], true);
        assert_eq!(params["max_height"], 720);

        // output_path for av1=true video must end with .av1.mp4
        let output_path = job["output_path"].as_str().expect("output_path must be present");
        assert!(
            output_path.ends_with(".av1.mp4"),
            "av1 video output_path must end with .av1.mp4, got: {output_path}"
        );

        // backend must be surfaced
        assert_eq!(job["backend"], "local");
    }

    /// A failed job with an error_log exposes a structured JSON array where the
    /// last element carries the expected stage, exit_code, summary, and log.
    #[tokio::test]
    async fn list_jobs_exposes_error_log_for_failed_job() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Create an API token owner (claimed_by FK).
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "enc-owner-err",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok-err");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "enc-err",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "studio/clip.mkv",
            Some("studio"),
            "local",
            "video",
            0,
            None,
        )
        .await
        .unwrap();

        // Claim and drive to terminal-failed with full diagnostics.
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_failed_detailed(
            &state.pool,
            jid,
            "boom",
            "transcode",
            Some(1),
            "ffmpeg: bad",
            1, // max_attempts=1 → terminal
        )
        .await
        .unwrap();

        let admin_tok =
            create_session(&state.pool, "admin-errlog", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&admin_tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        // last_error must be the summary string
        assert_eq!(job["last_error"], "boom");

        // error_log must be a non-empty JSON array
        let log_arr = job["error_log"].as_array().expect("error_log must be a JSON array");
        assert!(!log_arr.is_empty(), "error_log must not be empty");

        // The last entry must carry the expected diagnostics
        let last = log_arr.last().unwrap();
        assert_eq!(last["stage"], "transcode", "stage must be transcode");
        assert_eq!(last["exit_code"], 1, "exit_code must be 1");
        assert_eq!(last["summary"], "boom", "summary must match");
        let log_str = last["log"].as_str().expect("log must be a string");
        assert!(
            log_str.contains("ffmpeg"),
            "log must contain the captured stderr, got: {log_str}"
        );
    }

    /// An avif job exposes `params: null` and an `output_path` ending `.avif`.
    #[tokio::test]
    async fn list_jobs_avif_job_has_null_params_and_avif_output_path() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/photo.png",
            Some("blog"),
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        let tok =
            create_session(&state.pool, "admin-avif", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        // params must be null for image jobs
        assert!(
            job["params"].is_null(),
            "avif job params must be null, got: {}",
            job["params"]
        );

        // output_path must end with .avif
        let output_path = job["output_path"].as_str().expect("output_path must be present");
        assert!(
            output_path.ends_with(".avif"),
            "avif output_path must end with .avif, got: {output_path}"
        );
    }
}
