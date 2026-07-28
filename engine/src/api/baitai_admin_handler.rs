//! Admin queue endpoint for the baitai media-encoding subsystem.
//!
//! `GET  /api/admin/baitai/jobs`          — list recent jobs + encoder-online flag.
//! `POST /api/admin/baitai/jobs/{id}/retry` — reset a terminal `failed` job.
//!
//! Both endpoints are instance-admin–gated by the `enforce_policy` middleware.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::response::Json;
use axum::Extension;
use serde::{Deserialize, Serialize};

use axum::response::sse::{Event, KeepAlive, Sse};
use tokio_stream::{wrappers::BroadcastStream, Stream, StreamExt as _};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_limit;
use crate::api::ApiError;
use crate::serve::AppState;

/// A live baitai worker touches its token on every poll / progress post, so a
/// recent `last_used_at` means an encoder is connected. Heuristic window
/// (covers slow poll intervals with slack); not an exact liveness signal.
const ENCODER_ONLINE_WINDOW_SECS: i64 = 120;

// The admin read + push contract now lives in the shared `baitai-types` crate so
// any client (Sakka's Vue admin, a future standalone baitai-ui) uses one source
// of truth. Construction stays here; the types are the wire shape.
use baitai_types::{AttemptFailure, BaitaiEvent, BaitaiJobsResponse, BaitaiJobView, JobStatus, VideoSourceSpecs};

#[derive(Deserialize)]
pub struct ListQuery {
    pub limit: Option<i64>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct RetryResponse {
    pub retried: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct CancelResponse {
    pub canceled: bool,
}

/// Server-derived variant storage path for a job's kind + params, mirroring the
/// enqueue-time variant scheme. The byte plane stays on Sakka, so this path is
/// the same whether the queue is in-tree or proxied from the hub. `None` for
/// kinds whose single path isn't derived here (e.g. blender encodes the frame
/// in params and is shown without one).
fn derive_output_path(
    kind: &str,
    params: Option<&serde_json::Value>,
    media_filename: &str,
) -> Option<String> {
    match kind {
        "video" => {
            let av1 = params
                .and_then(|p| p.get("av1"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let fmt = if av1 { "av1" } else { "mp4" };
            Some(sakka_media::convert::video::video_variant_path(media_filename, fmt))
        }
        "avif" => Some(sakka_media::convert::image_variant_paths(media_filename).avif),
        "jxl" => Some(sakka_media::convert::image_variant_paths(media_filename).jxl),
        _ => None,
    }
}

/// `GET /api/admin/baitai/jobs[?limit=N]`
///
/// Returns the most-recent jobs (default 100, capped at 500) and a heuristic
/// `encoder_online` flag based on the most-recent `last_used_at` across all
/// `baitai`-scoped API tokens.
pub async fn list_jobs(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListQuery>,
) -> Result<Json<BaitaiJobsResponse>, ApiError> {
    let limit = clamp_limit(query.limit, 100, 500);

    // Proxy the standalone hub when configured (hub URL + admin key). Sakka
    // still owns the byte plane, so it enriches the hub's job-plane rows with
    // output_path + source_specs before rendering.
    #[cfg(feature = "serve")]
    if let (Some(hub_url), Some(admin_key)) =
        (state.baitai_hub_url.as_deref(), state.baitai_admin_key.as_deref())
    {
        return list_jobs_proxied(&state, hub_url, admin_key, limit).await;
    }

    // In-tree queue (default).
    let rows = sakka_db::baitai_jobs::list_recent(&state.pool, limit).await?;

    // Batch-fetch probe_json for video jobs. Collect video filenames, look up
    // in one query, build a filename->probe_json map for use in the mapping below.
    let video_filenames: Vec<String> = rows
        .iter()
        .filter(|r| r.kind == "video")
        .map(|r| r.media_filename.clone())
        .collect();
    let media_map = if video_filenames.is_empty() {
        std::collections::HashMap::new()
    } else {
        sakka_db::media::find_many(&state.pool, &video_filenames).await?
    };

    let jobs = rows
        .into_iter()
        .map(|r| {
            // Parse params_json into a generic JSON Value for any kind.
            // The shape is kind-specific but the frontend renders it generically,
            // so we don't need a typed struct here.  None for image jobs (no
            // params) or when params_json is absent / unparseable.
            let params: Option<serde_json::Value> = r
                .params_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());

            // Derive the variant output path from the job kind and params.
            let output_path = derive_output_path(&r.kind, params.as_ref(), &r.media_filename);

            // Parse the per-attempt error log from its stored JSON string into the
            // same typed shape `mark_failed_detailed` wrote it in.
            let error_log: Option<Vec<AttemptFailure>> = r
                .error_log
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());

            // For video jobs, parse probe_json from the batched media map into the
            // same typed shape `sakka_media::convert::video::VideoProbe` wrote it in.
            let source_specs: Option<VideoSourceSpecs> = if r.kind == "video" {
                media_map
                    .get(&r.media_filename)
                    .and_then(|m| m.probe_json.as_deref())
                    .and_then(|s| serde_json::from_str(s).ok())
            } else {
                None
            };

            BaitaiJobView {
                id: r.id,
                media_filename: r.media_filename,
                space: r.space,
                backend: r.backend,
                kind: r.kind,
                // Every write to this column (sakka_db::baitai_jobs) sets one of the
                // five known lifecycle literals; the fallback below is unreachable
                // outside direct DB tampering, so `Failed` (the loudest signal) is
                // the safe default rather than failing the whole admin listing.
                status: JobStatus::parse(&r.status).unwrap_or(JobStatus::Failed),
                progress: r.progress,
                attempts: r.attempts,
                last_error: r.last_error,
                created_at: r.created_at,
                completed_at: r.completed_at,
                claimed_at: r.claimed_at,
                params,
                output_path,
                error_log,
                source_specs,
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

/// Proxy the hub's admin queue and re-enrich it as Sakka's `BaitaiJobView`.
///
/// The hub returns the job-plane fields it owns (incl. parsed params +
/// error_log) and the encoder-online flag. Sakka layers on the byte-plane
/// derivations it alone can compute: `output_path` (the variant storage path)
/// and `source_specs` (video `probe_json` from Sakka's media DB).
///
/// NOTE: the hub caps its queue at its 100 most-recent jobs, so in proxy mode a
/// `limit` above 100 is bounded by that; the default (100) is unaffected.
#[cfg(feature = "serve")]
async fn list_jobs_proxied(
    state: &Arc<AppState>,
    hub_url: &str,
    admin_key: &str,
    limit: i64,
) -> Result<Json<BaitaiJobsResponse>, ApiError> {
    let mut hub = crate::api::baitai_client::list_jobs(hub_url, admin_key)
        .await
        .map_err(|e| {
            // Log the detail server-side; a remote service's error text must not
            // be forwarded into the admin response (topology / hub-controlled content).
            tracing::error!("baitai-hub list failed: {e:#}");
            ApiError::internal("baitai-hub request failed")
        })?;
    hub.jobs.truncate(limit.max(0) as usize);

    // source_specs come from Sakka's own media DB (the byte plane stays here).
    let video_filenames: Vec<String> = hub
        .jobs
        .iter()
        .filter(|j| j.kind == "video")
        .map(|j| j.media_filename.clone())
        .collect();
    let media_map = if video_filenames.is_empty() {
        std::collections::HashMap::new()
    } else {
        sakka_db::media::find_many(&state.pool, &video_filenames).await?
    };

    let jobs = hub
        .jobs
        .into_iter()
        .map(|j| {
            let output_path = derive_output_path(&j.kind, j.params.as_ref(), &j.media_filename);
            // source_specs is a byte-plane derivation Sakka owns; the hub's row
            // never carries it (see the `output_path` comment above the struct).
            let source_specs: Option<VideoSourceSpecs> = if j.kind == "video" {
                media_map
                    .get(&j.media_filename)
                    .and_then(|m| m.probe_json.as_deref())
                    .and_then(|s| serde_json::from_str(s).ok())
            } else {
                None
            };
            BaitaiJobView {
                id: j.id,
                media_filename: j.media_filename,
                space: j.space,
                backend: j.backend,
                kind: j.kind,
                // Same defensive fallback as the in-tree path above — the hub's
                // own status column is written by the identical closed set of
                // lifecycle transitions.
                status: JobStatus::parse(&j.status).unwrap_or(JobStatus::Failed),
                progress: j.progress,
                attempts: j.attempts,
                last_error: j.last_error,
                created_at: j.created_at,
                completed_at: j.completed_at,
                claimed_at: j.claimed_at,
                params: j.params,
                output_path,
                // The hub relays error_log as generic JSON; re-parse into the
                // typed shape so proxy and in-tree rows carry the same contract.
                error_log: j.error_log.and_then(|v| serde_json::from_value(v).ok()),
                source_specs,
            }
        })
        .collect();
    Ok(Json(BaitaiJobsResponse { jobs, encoder_online: hub.encoder_online }))
}

/// `POST /api/admin/baitai/render`
///
/// Submits a Blender render job for an existing `.blend` media file.
/// The file must already be present in the media DB; the endpoint derives its
/// space and backend from the stored row, then calls `baitai_jobs::enqueue`
/// with kind=`"blender"` and a snapshotted `BlenderParams`.
///
/// Validations (enforced before any DB write):
/// - Caller must be an instance admin (enforced by the `enforce_policy` middleware).
/// - `media_filename` must end with `.blend` (allow-list extension check).
/// - `format` must be `"png"` or `"jpeg"` (exhaustive allow-list; a bad value
///   must never reach `params_json` because `next_job` derives the variant URLs
///   and `put_variant` derives the filesystem path directly from the stored format).
/// - `frame` must be ≥ 0.
/// - The `.blend` file must exist as a known media DB row (→ 404 otherwise).
#[derive(Deserialize)]
pub struct RenderRequest {
    pub media_filename: String,
    pub frame: i64,
    pub format: String,
    #[serde(default)]
    pub engine: Option<String>,
}

#[derive(Serialize)]
pub struct RenderResponse {
    pub job_id: i64,
}

pub async fn render_job(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(req): Json<RenderRequest>,
) -> Result<Json<RenderResponse>, ApiError> {
    // ── 1. Authz — must be first ──────────────────────────────────────────────
    // ── 2. Input validation (allow-list; reject before any DB write) ──────────
    if !req.media_filename.ends_with(".blend") {
        return Err(ApiError::bad_request("media_filename must end with .blend"));
    }
    let fmt = req.format.to_lowercase();
    // CRITICAL: exhaustive allow-list. A bad value must never reach params_json
    // because next_job derives the variant URLs and put_variant derives the
    // filesystem path directly from the stored format string — arbitrary values
    // there are a path-injection vector.
    if fmt != "png" && fmt != "jpeg" {
        return Err(ApiError::bad_request("format must be png or jpeg"));
    }
    if req.frame < 0 {
        return Err(ApiError::bad_request("frame must be >= 0"));
    }
    // Engine, like format, is snapshotted into params_json and passed to
    // `blender -E <engine>` on the worker — allow-list it (None = blender default).
    const BLENDER_ENGINES: &[&str] =
        &["CYCLES", "BLENDER_EEVEE", "BLENDER_EEVEE_NEXT", "BLENDER_WORKBENCH"];
    if let Some(engine) = req.engine.as_deref() {
        if !BLENDER_ENGINES.contains(&engine) {
            return Err(ApiError::bad_request(
                "engine must be one of CYCLES, BLENDER_EEVEE, BLENDER_EEVEE_NEXT, BLENDER_WORKBENCH",
            ));
        }
    }

    // ── 3. Existence check — 404 if the .blend isn't in the media DB ─────────
    let db_row = sakka_db::media::find(&state.pool, &req.media_filename)
        .await?
        .ok_or_else(|| ApiError::not_found("no such media file"))?;

    // ── 4. Derive space from the filename; the backend comes from the stored
    //       row inside `submit` (the mint authority), not from here. ───────────
    let space = sakka_media::scoped_prefix(&req.media_filename).map(|s| s.to_string());

    // ── 5. Snapshot params and enqueue ───────────────────────────────────────
    // NOTE: `fmt` is already validated against the allow-list above; it is safe
    // to store in params_json.
    let params = serde_json::to_string(&baitai_types::BlenderParams {
        frame: req.frame,
        format: fmt,
        engine: req.engine,
    })
    .map_err(|e| ApiError::internal(format!("failed to serialize BlenderParams: {e}")))?;

    // Attribute the job to the triggering admin. Admin renders are not
    // quota-limited (the flood vector is the public upload path, not this
    // require_admin endpoint), but recording the creator keeps attribution
    // consistent across every enqueue path.
    let job_id = crate::api::baitai_submit::submit(
        &state,
        &db_row,
        space.as_deref(),
        baitai_types::JobKind::Blender,
        0,
        Some(&params),
        Some(auth_user.id).filter(|&id| id != 0),
        None, // created_by_key: admin render is user-attributed, not key-attributed
    )
    .await
    .map_err(|e| ApiError::internal(format!("enqueue failed: {e}")))?;

    emit(&state, job_id, "pending", 0);
    Ok(Json(RenderResponse { job_id }))
}

/// `POST /api/admin/baitai/jobs/{id}/retry`
///
/// Resets a terminally-`failed` job back to `pending` so the worker
/// re-processes it. Returns `{"retried": true}` on success; 404 if no
/// failed job with that id exists (guards against double-retry and missing ids).
pub async fn retry_job(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<RetryResponse>, ApiError> {
    // Proxy to the hub when configured. The hub emits its own state change,
    // which the SSE relay carries to admins, so we don't emit locally here.
    #[cfg(feature = "serve")]
    if let (Some(hub_url), Some(admin_key)) =
        (state.baitai_hub_url.as_deref(), state.baitai_admin_key.as_deref())
    {
        let retried = crate::api::baitai_client::retry(hub_url, admin_key, id)
            .await
            .map_err(|e| {
                tracing::error!("baitai-hub retry failed: {e:#}");
                ApiError::internal("baitai-hub request failed")
            })?;
        return if retried {
            Ok(Json(RetryResponse { retried: true }))
        } else {
            Err(ApiError::not_found(format!("no failed baitai job with id {id}")))
        };
    }

    if sakka_db::baitai_jobs::retry(&state.pool, id).await? {
        emit(&state, id, "pending", 0);
        Ok(Json(RetryResponse { retried: true }))
    } else {
        Err(ApiError::not_found(format!(
            "no failed baitai job with id {id}"
        )))
    }
}

/// `POST /api/admin/baitai/jobs/{id}/cancel`
///
/// Soft-cancels a `pending` or `processing` job: marks it `canceled` and
/// clears the claim. A processing job's worker has no inbound channel so it
/// keeps encoding, but its later `mark_done`/`mark_failed` are guarded
/// `WHERE status='processing'` and become no-ops — the result is discarded.
///
/// Returns `{"canceled": true}` on success; 404 if no pending/processing job
/// with that id exists (terminal `done`/`failed`/`canceled` and missing ids).
pub async fn cancel_job(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<CancelResponse>, ApiError> {
    // Proxy to the hub when configured. The hub emits its own state change,
    // which the SSE relay carries to admins, so we don't emit locally here.
    #[cfg(feature = "serve")]
    if let (Some(hub_url), Some(admin_key)) =
        (state.baitai_hub_url.as_deref(), state.baitai_admin_key.as_deref())
    {
        let canceled = crate::api::baitai_client::cancel(hub_url, admin_key, id)
            .await
            .map_err(|e| {
                tracing::error!("baitai-hub cancel failed: {e:#}");
                ApiError::internal("baitai-hub request failed")
            })?;
        return if canceled {
            Ok(Json(CancelResponse { canceled: true }))
        } else {
            Err(ApiError::not_found("no pending/processing baitai job with that id"))
        };
    }

    if sakka_db::baitai_jobs::cancel(&state.pool, id).await? {
        emit(&state, id, "canceled", 0);
        Ok(Json(CancelResponse { canceled: true }))
    } else {
        Err(ApiError::not_found(
            "no pending/processing baitai job with that id",
        ))
    }
}

/// `GET /api/admin/baitai/events` — Server-Sent Events stream of baitai job-state
/// changes for the live admin queue (instance-admin–gated). Each message is a
/// JSON `BaitaiEvent`; the client patches a row's `progress` in place, or
/// refetches the enriched list when a job's status changes or a new job appears.
/// Lagged events (a very slow client) are skipped — the next reconcile fills the
/// gap.
pub async fn events(
    State(state): State<Arc<AppState>>,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {    let stream = BroadcastStream::new(state.baitai_events.subscribe())
        .filter_map(|res| res.ok().map(|ev| Ok(Event::default().json_data(ev).unwrap_or_default())));
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// Push a job-state change to connected admin SSE clients. A send error just
/// means no admin is watching; the queue reconciles on the next connect/refetch,
/// so it's intentionally ignored.
pub(crate) fn emit(state: &AppState, job_id: i64, status: &str, progress: i64) {
    let _ = state.baitai_events.send(BaitaiEvent {
        job_id,
        status: status.to_string(),
        progress,
    });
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

    #[tokio::test]
    async fn emit_broadcasts_job_state_to_subscribers() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let mut rx = state.baitai_events.subscribe();
        emit(&state, 42, "done", 100);
        let ev = rx.recv().await.expect("subscriber receives the broadcast event");
        assert_eq!(ev.job_id, 42);
        assert_eq!(ev.status, "done");
        assert_eq!(ev.progress, 100);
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

    // ── POST /api/admin/baitai/jobs/{id}/cancel ────────────────────────────────

    /// Admin cancels a pending job → 200 `{canceled:true}` + row is `canceled`.
    #[tokio::test]
    async fn cancel_pending_job_returns_true_and_canceled_status() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/clip.mp4",
            None,
            "local",
            "video",
            0,
            None,
        )
        .await
        .unwrap();

        let admin_tok = create_session(
            &state.pool,
            "admin-cancel",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/cancel"),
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
            val.get("canceled").and_then(|v| v.as_bool()),
            Some(true),
            "canceled must be true"
        );

        let post = sakka_db::baitai_jobs::get(&state.pool, jid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(post.status, "canceled", "job must be canceled");
        assert!(post.claimed_by.is_none(), "claimed_by must be cleared");
    }

    /// Cancel a `done` job → 404.
    #[tokio::test]
    async fn cancel_done_job_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Create an API token owner (claimed_by FK).
        let hash = crate::api::auth::hash_password("pw").expect("hash");
        let uid = sakka_db::users::create(
            &state.pool,
            "enc-cancel-done",
            &hash,
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok-cancel-done");
        let tid = sakka_db::api_tokens::create(
            &state.pool,
            uid,
            "enc-c",
            &tok_hash,
            "baitai",
            None,
        )
        .await
        .unwrap();

        let jid = sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "test/done.png",
            None,
            "local",
            "avif",
            80,
            None,
        )
        .await
        .unwrap();

        // Drive to done.
        sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
            .await
            .unwrap();
        sakka_db::baitai_jobs::mark_done(&state.pool, jid).await.unwrap();

        let tok = create_session(
            &state.pool,
            "admin-cancel-done",
            sakka_db::users::Role::Admin,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req(
                &format!("/admin/baitai/jobs/{jid}/cancel"),
                Some(&tok),
            ))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "cancel of a done job must be 404"
        );
    }

    /// Non-admin → 403 on cancel.
    #[tokio::test]
    async fn cancel_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(
            &state.pool,
            "user-cancel",
            sakka_db::users::Role::User,
        )
        .await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/cancel", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401 on cancel.
    #[tokio::test]
    async fn cancel_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(post_req("/admin/baitai/jobs/1/cancel", None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // ── Regression: baitai admin routes are Admin-classified in the policy table ───────────────

    #[test]
    fn baitai_admin_handler_requires_admin() {
        use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
        let routes: Vec<_> = ROUTE_POLICIES
            .iter()
            .filter(|p| p.path.starts_with("/admin/baitai"))
            .collect();
        assert!(!routes.is_empty(), "no /admin/baitai routes in ROUTE_POLICIES");
        for p in routes {
            assert_eq!(p.auth, AuthLevel::Admin, "{} {} must be Admin", p.method, p.path);
        }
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

    // ── POST /api/admin/baitai/render ─────────────────────────────────────────

    /// Seed a media DB row for a .blend file so existence-check tests pass.
    async fn seed_blend(pool: &sakka_db::Pool, filename: &str) {
        sakka_db::media::upsert(pool, &sakka_db::media::MediaRow {
            filename:     filename.to_string(),
            content_type: "application/x-blender".into(),
            size:         42,
            sha256:       "cafebabe".into(),
            uploaded_at:  1_000_000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        })
        .await
        .unwrap();
    }

    fn render_req(uri: &str, session: Option<&str>, body: &str) -> Request<Body> {
        let mut b = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(tok) = session {
            b = b.header("cookie", format!("sakka_session={tok}"));
        }
        b.body(Body::from(body.to_string())).unwrap()
    }

    /// Admin + valid .blend → 200; a `blender` row exists with the right params.
    #[tokio::test]
    async fn render_job_admin_valid_blend_returns_job_id() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_blend(&state.pool, "renders/scene.blend").await;

        let tok = create_session(&state.pool, "admin-render", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"renders/scene.blend","frame":1,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "admin + valid blend must get 200");

        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job_id = val["job_id"].as_i64().expect("response must contain job_id");

        // Verify the DB row exists with the expected kind and params.
        let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
            .await
            .unwrap()
            .expect("job row must exist");
        assert_eq!(row.kind, "blender", "job kind must be blender");
        let params: serde_json::Value =
            serde_json::from_str(row.params_json.as_deref().expect("params_json must be set"))
                .expect("params_json must be valid JSON");
        assert_eq!(params["frame"], 1, "frame must be 1");
        assert_eq!(params["format"], "png", "format must be png");
    }

    /// Non-admin → 403.
    #[tokio::test]
    async fn render_job_non_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(&state.pool, "user-render", sakka_db::users::Role::User).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    /// Unauthenticated → 401.
    #[tokio::test]
    async fn render_job_unauthenticated_gets_401() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                None,
                r#"{"media_filename":"x.blend","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    /// `media_filename` without `.blend` extension → 400.
    #[tokio::test]
    async fn render_job_non_blend_filename_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok = create_session(&state.pool, "admin-rnd-ext", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"photo.png","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "non-.blend filename must be 400");
    }

    /// `format: "gif"` (not in allow-list) → 400; must never reach params_json.
    #[tokio::test]
    async fn render_job_bad_format_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-fmt", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":0,"format":"gif"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "format=gif must be rejected");
    }

    /// `frame: -1` → 400.
    #[tokio::test]
    async fn render_job_negative_frame_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-frm", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":-1,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "frame=-1 must be rejected");
    }

    #[tokio::test]
    async fn render_job_unknown_engine_gets_400() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-eng", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"x.blend","frame":1,"format":"png","engine":"NOT_AN_ENGINE"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "unknown blender engine must be rejected");
    }

    /// `.blend` filename that doesn't exist as a media row → 404.
    #[tokio::test]
    async fn render_job_missing_blend_gets_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let tok =
            create_session(&state.pool, "admin-rnd-404", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        // No seed_blend call — the file is absent from the DB.
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"absent.blend","frame":0,"format":"png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "missing blend must be 404");
    }

    /// Bad format must be rejected before any DB write — no job row must exist.
    #[tokio::test]
    async fn render_job_bad_format_never_reaches_db() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_blend(&state.pool, "renders/scene.blend").await;
        let tok =
            create_session(&state.pool, "admin-rnd-gate", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state.clone());
        let resp = app
            .oneshot(render_req(
                "/admin/baitai/render",
                Some(&tok),
                r#"{"media_filename":"renders/scene.blend","frame":0,"format":"gif"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        // No blender jobs must have been created.
        let jobs = sakka_db::baitai_jobs::list_recent(&state.pool, 100)
            .await
            .unwrap();
        assert!(
            jobs.iter().all(|j| j.kind != "blender"),
            "no blender job must exist when format validation fails"
        );
    }

    // -- DTO enrichment: source_specs -----------------------------------------------

    /// A video job whose media row has probe_json exposes source_specs.
    #[tokio::test]
    async fn list_jobs_video_with_probe_exposes_source_specs() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Insert a media row and then set probe_json (upsert does not write probe_json).
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "studio/clip.mkv".to_string(),
            content_type: "video/x-matroska".into(),
            size:         42,
            sha256:       "aabbcc".into(),
            uploaded_at:  1_000_000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        }).await.unwrap();
        sakka_db::media::set_probe_json(
            &state.pool,
            "studio/clip.mkv",
            r#"{"codec":"h264","width":1920,"height":1080,"fps":29.97,"duration_secs":123.0}"#,
        ).await.unwrap();

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "studio/clip.mkv",
            Some("studio"),
            "local",
            "video",
            0,
            None,
        ).await.unwrap();

        let tok = create_session(&state.pool, "admin-probe", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];

        let specs = &job["source_specs"];
        assert!(!specs.is_null(), "source_specs must be present for a video job with probe_json");
        assert_eq!(specs["codec"], "h264");
        assert_eq!(specs["width"], 1920);
        assert_eq!(specs["height"], 1080);
    }

    /// A video job whose media row has NO probe_json -> source_specs is null.
    #[tokio::test]
    async fn list_jobs_video_without_probe_has_null_source_specs() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // Insert a media row WITHOUT probe_json (the default).
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "blog/video.mp4".to_string(),
            content_type: "video/mp4".into(),
            size:         100,
            sha256:       "deadbeef".into(),
            uploaded_at:  1_000_000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        }).await.unwrap();

        sakka_db::baitai_jobs::enqueue(
            &state.pool,
            "blog/video.mp4",
            Some("blog"),
            "local",
            "video",
            0,
            None,
        ).await.unwrap();

        let tok = create_session(&state.pool, "admin-probe-null", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];
        assert!(job["source_specs"].is_null(), "source_specs must be null when no probe_json stored");
    }

    /// Non-video (avif) job -> source_specs is always null.
    #[tokio::test]
    async fn list_jobs_non_video_has_null_source_specs() {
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
        ).await.unwrap();

        let tok = create_session(&state.pool, "admin-probe-nv", sakka_db::users::Role::Admin).await;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let job = &val["jobs"][0];
        assert!(job["source_specs"].is_null(), "non-video job must always have null source_specs");
    }

}

/// The admin queue, proxied from a standalone hub. With a hub configured,
/// `list_jobs`/`cancel_job` act on the HUB's queue (not Sakka's in-tree DB),
/// and Sakka re-enriches the hub's rows with its byte-plane derivations.
#[cfg(all(test, feature = "serve"))]
mod hub_proxy_tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tempfile::TempDir;
    use tower::ServiceExt;

    /// Spawn a real hub with submit + admin keys on an ephemeral port.
    async fn spawn_hub() -> (String, baitai_hub::db::Pool, String, String) {
        let pool = baitai_hub::db::init_in_memory().await.unwrap();
        let st = baitai_hub::HubState::new(pool.clone());
        let submit = "sub".to_string();
        baitai_hub::db::keys::create(&pool, &baitai_hub::auth::sha256_hex(&submit), "submit", "s")
            .await
            .unwrap();
        let admin = "adm".to_string();
        baitai_hub::db::keys::create(&pool, &baitai_hub::auth::sha256_hex(&admin), "admin", "s")
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(st)).await.unwrap();
        });
        (format!("http://{addr}"), pool, submit, admin)
    }

    async fn admin_session(pool: &sakka_db::Pool) -> String {
        let hash = crate::api::auth::hash_password("pw-123456").unwrap();
        let id = sakka_db::users::create(pool, "proxy-admin", &hash, sakka_db::users::Role::Admin)
            .await
            .unwrap();
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604_800).await.unwrap();
        token
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn admin_queue_is_proxied_from_the_hub() {
        let (hub_url, hub_pool, submit_key, admin_key) = spawn_hub().await;

        // Submit a job straight to the hub (with absolute caps, as Sakka would).
        let spec = baitai_types::HubSubmit {
            kind: baitai_types::JobKind::Avif,
            media_filename: "blog/cat.png".into(),
            space: Some("blog".into()),
            backend: "local".into(),
            quality: 80,
            params: None,
            download_url: "https://sakka.example/api/media-cap/READ".into(),
            outputs: vec![baitai_types::JobOutput {
                format: "avif".into(),
                url: "https://sakka.example/api/media-cap/WRITE".into(),
            }],
        };
        let job_id = crate::api::baitai_client::submit(&hub_url, &submit_key, spec).await.unwrap();

        // A Sakka AppState configured to PROXY the hub.
        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::init_in_memory().await.unwrap();
        let token_hash = crate::api::auth::hash_password("admin-global").unwrap();
        let mut st = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
        st.api_token_hash = Some(token_hash);
        st.baitai_hub_url = Some(hub_url.clone());
        st.baitai_admin_key = Some(admin_key.clone());
        let state = std::sync::Arc::new(st);
        let session = admin_session(&pool).await;

        // GET /admin/baitai/jobs proxies the hub's queue, enriched Sakka-side.
        let resp = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/admin/baitai/jobs")
                    .header("cookie", format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let jobs = val["jobs"].as_array().expect("jobs array");
        assert_eq!(jobs.len(), 1, "the hub's job must be proxied");
        assert_eq!(jobs[0]["media_filename"], "blog/cat.png");
        // Sakka layered on the byte-plane output_path the hub never derives.
        assert!(
            jobs[0]["output_path"].as_str().unwrap().ends_with(".avif"),
            "Sakka must enrich the proxied row with the variant output_path"
        );
        // The job is NOT in Sakka's in-tree queue — it lives on the hub.
        assert!(
            sakka_db::baitai_jobs::list_recent(&pool, 10).await.unwrap().is_empty(),
            "proxy mode must not touch Sakka's in-tree queue"
        );

        // Cancel proxies to the hub: the HUB's row becomes canceled.
        let resp = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/baitai/jobs/{job_id}/cancel"))
                    .header("cookie", format!("sakka_session={session}"))
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let row = baitai_hub::db::jobs::get(&hub_pool, job_id).await.unwrap().unwrap();
        assert_eq!(row.status, "canceled", "cancel must act on the hub's row");
    }
}
