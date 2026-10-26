//! Admin queue endpoint for the baitai media-encoding subsystem.
//!
//! `GET  /api/admin/baitai/jobs`          — list recent jobs + encoder-online flag.
//! `POST /api/admin/baitai/jobs/{id}/retry` — reset a terminal `failed` job.
//!
//! Both endpoints are instance-admin–gated by the `enforce_policy` middleware.

use std::sync::Arc;

use axum::Extension;
use axum::extract::{Path, Query, State};
use axum::response::Json;
use serde::{Deserialize, Serialize};

use axum::response::sse::{Event, KeepAlive, Sse};
use tokio_stream::{Stream, StreamExt as _, wrappers::BroadcastStream};

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_limit;
use crate::serve::AppState;

/// A live baitai worker touches its token on every poll / progress post, so a
/// recent `last_used_at` means an encoder is connected. Heuristic window
/// (covers slow poll intervals with slack); not an exact liveness signal.
const ENCODER_ONLINE_WINDOW_SECS: i64 = 120;

// The admin read + push contract now lives in the shared `baitai-types` crate so
// any client (Sakka's Vue admin, a future standalone baitai-ui) uses one source
// of truth. Construction stays here; the types are the wire shape.
use baitai_types::{
    AttemptFailure, BaitaiEvent, BaitaiJobView, BaitaiJobsResponse, JobStatus, VideoSourceSpecs,
};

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
    let kind = baitai_types::JobKind::parse(kind)?;
    let json = params.map(|p| p.to_string());
    super::baitai_submit::derive_outputs(kind, media_filename, json.as_deref())
        .pop()
        .map(|(_, path)| path)
}

fn output_views(
    id: i64,
    kind: &str,
    params: Option<&serde_json::Value>,
    filename: &str,
) -> Vec<baitai_types::BaitaiJobOutputView> {
    let Some(kind) = baitai_types::JobKind::parse(kind) else {
        return Vec::new();
    };
    let json = params.map(|p| p.to_string());
    super::baitai_submit::derive_outputs(kind, filename, json.as_deref())
        .into_iter()
        .map(|(format, path)| baitai_types::BaitaiJobOutputView {
            url: format!("/api/admin/baitai/jobs/{id}/output/{format}"),
            format,
            path,
        })
        .collect()
}

fn source_is_current(
    row: &sakka_db::media::MediaRow,
    backend: &str,
    filename: &str,
    job_created_at: i64,
    expected_sha256: Option<&str>,
) -> bool {
    row.backend == backend
        && !super::baitai_handler::is_unsafe_media_filename(filename)
        && expected_sha256
            .map(|hash| hash == row.sha256)
            .unwrap_or(row.uploaded_at <= job_created_at)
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
    if let (Some(hub_url), Some(admin_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_admin_key.as_deref(),
    ) {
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

            let outputs = if r.status == "done" {
                output_views(r.id, &r.kind, params.as_ref(), &r.media_filename)
            } else {
                Vec::new()
            };
            BaitaiJobView {
                outputs,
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
    let encoder_online = sakka_db::api_tokens::latest_used_at_for_scope(&state.pool, "baitai")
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
            let outputs = if j.status == "done" {
                output_views(j.id, &j.kind, j.params.as_ref(), &j.media_filename)
            } else {
                Vec::new()
            };
            BaitaiJobView {
                outputs,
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
    Ok(Json(BaitaiJobsResponse {
        jobs,
        encoder_online: hub.encoder_online,
    }))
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
    const BLENDER_ENGINES: &[&str] = &[
        "CYCLES",
        "BLENDER_EEVEE",
        "BLENDER_EEVEE_NEXT",
        "BLENDER_WORKBENCH",
    ];
    if let Some(engine) = req.engine.as_deref()
        && !BLENDER_ENGINES.contains(&engine)
    {
        return Err(ApiError::bad_request(
            "engine must be one of CYCLES, BLENDER_EEVEE, BLENDER_EEVEE_NEXT, BLENDER_WORKBENCH",
        ));
    }

    // ── 3. Existence check — 404 if the .blend isn't in the media DB ─────────
    let db_row = sakka_db::media::find(&state.pool, &req.media_filename)
        .await?
        .ok_or_else(|| ApiError::not_found("no such media file"))?;
    super::access::require_media_source_read(&state, &auth_user, &db_row).await?;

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
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<RetryResponse>, ApiError> {
    // Proxy to the hub when configured. The hub emits its own state change,
    // which the SSE relay carries to admins, so we don't emit locally here.
    #[cfg(feature = "serve")]
    if let (Some(hub_url), Some(admin_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_admin_key.as_deref(),
    ) {
        let job = super::baitai_client::get_job(hub_url, admin_key, id)
            .await?
            .filter(|job| job.status == "failed")
            .ok_or_else(|| ApiError::not_found("No failed recent encoding job with this id"))?;
        let expected_sha256 = if let Some(raw) = job
            .params
            .as_ref()
            .and_then(|p| p.get(baitai_types::encoding::ENCODING_METADATA_KEY))
        {
            serde_json::from_value::<baitai_types::encoding::EncodingMetadata>(raw.clone())?
                .source_sha256
        } else {
            None
        };
        let row = sakka_db::media::find(&state.pool, &job.media_filename)
            .await?
            .ok_or_else(|| ApiError::not_found("Source media no longer exists"))?;
        super::access::require_media_source_read(&state, &auth_user, &row).await?;
        if !source_is_current(
            &row,
            &job.backend,
            &job.media_filename,
            job.created_at,
            expected_sha256.as_deref(),
        ) {
            return Err(ApiError::conflict(
                "The source media changed after this job was queued",
            ));
        }
        let kind = baitai_types::JobKind::parse(&job.kind)
            .ok_or_else(|| ApiError::bad_request("Unknown encoding kind"))?;
        let params = job.params.as_ref().map(|p| p.to_string());
        let base = format!("{}/api", state.public_base_url.trim_end_matches('/'));
        let source_version = super::baitai_submit::current_source_version(&state, &row).await?;
        let (download_url, outputs) = super::baitai_submit::mint_job_refs(
            state.share_secret.as_bytes(),
            &base,
            &row,
            &source_version,
            kind,
            params.as_deref(),
            super::baitai_submit::SUBMIT_CAP_TTL_SECS,
        );
        if outputs.is_empty() {
            return Err(ApiError::bad_request("Invalid job output specification"));
        }
        let retried = crate::api::baitai_client::retry_with_refs(
            hub_url,
            admin_key,
            id,
            baitai_types::RetryJobRefs {
                download_url,
                outputs,
            },
        )
        .await
        .map_err(|e| {
            tracing::error!("baitai-hub retry failed: {e:#}");
            ApiError::internal("baitai-hub request failed")
        })?;
        return if retried {
            Ok(Json(RetryResponse { retried: true }))
        } else {
            Err(ApiError::not_found(format!(
                "no failed baitai job with id {id}"
            )))
        };
    }

    let job = sakka_db::baitai_jobs::get(&state.pool, id)
        .await?
        .filter(|job| job.status == "failed")
        .ok_or_else(|| ApiError::not_found(format!("no failed baitai job with id {id}")))?;
    let expected_sha256 = if let Some(raw) = job
        .params_json
        .as_deref()
        .and_then(|p| serde_json::from_str::<serde_json::Value>(p).ok())
        .and_then(|p| {
            p.get(baitai_types::encoding::ENCODING_METADATA_KEY)
                .cloned()
        }) {
        serde_json::from_value::<baitai_types::encoding::EncodingMetadata>(raw)?.source_sha256
    } else {
        None
    };
    let row = sakka_db::media::find(&state.pool, &job.media_filename)
        .await?
        .ok_or_else(|| ApiError::not_found("Source media no longer exists"))?;
    super::access::require_media_source_read(&state, &auth_user, &row).await?;
    if !source_is_current(
        &row,
        &job.backend,
        &job.media_filename,
        job.created_at,
        expected_sha256.as_deref(),
    ) {
        return Err(ApiError::conflict(
            "The source media changed. Start a new encode instead",
        ));
    }
    let kind = baitai_types::JobKind::parse(&job.kind)
        .ok_or_else(|| ApiError::bad_request("Unknown encoding kind"))?;
    let source_version = super::baitai_submit::current_source_version(&state, &row).await?;
    let (download_url, outputs) = super::baitai_submit::mint_job_refs(
        state.share_secret.as_bytes(),
        "",
        &row,
        &source_version,
        kind,
        job.params_json.as_deref(),
        super::baitai_submit::SUBMIT_CAP_TTL_SECS,
    );
    if outputs.is_empty() {
        return Err(ApiError::bad_request("Invalid job output specification"));
    }
    let outputs_json = serde_json::to_string(&outputs)?;
    if sakka_db::baitai_jobs::retry_with_refs(&state.pool, id, &download_url, &outputs_json).await?
    {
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
    if let (Some(hub_url), Some(admin_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_admin_key.as_deref(),
    ) {
        let hashes = crate::api::baitai_client::capability_hashes(hub_url, admin_key, id)
            .await
            .map_err(|error| {
                tracing::error!(%error, "baitai-hub capability lookup failed");
                ApiError::internal("baitai-hub capability lookup failed")
            })?
            .ok_or_else(|| ApiError::not_found("no pending/processing baitai job with that id"))?;
        if hashes.is_empty() {
            return Err(ApiError::internal(
                "baitai-hub job has no media capabilities",
            ));
        }
        sakka_db::media_cap_revocations::insert_many(
            &state.pool,
            &hashes,
            chrono::Utc::now().timestamp() + super::baitai_submit::SUBMIT_CAP_TTL_SECS,
        )
        .await?;
        let canceled = crate::api::baitai_client::cancel(hub_url, admin_key, id)
            .await
            .map_err(|e| {
                tracing::error!("baitai-hub cancel failed: {e:#}");
                ApiError::internal("baitai-hub request failed")
            })?;
        return if canceled {
            Ok(Json(CancelResponse { canceled: true }))
        } else {
            Err(ApiError::not_found(
                "no pending/processing baitai job with that id",
            ))
        };
    }

    let job = sakka_db::baitai_jobs::get(&state.pool, id)
        .await?
        .filter(|job| matches!(job.status.as_str(), "pending" | "processing"))
        .ok_or_else(|| ApiError::not_found("no pending/processing baitai job with that id"))?;
    let hashes = capability_hashes(job.download_url.as_deref(), job.outputs_json.as_deref())?;
    sakka_db::media_cap_revocations::insert_many(
        &state.pool,
        &hashes,
        chrono::Utc::now().timestamp() + super::baitai_submit::SUBMIT_CAP_TTL_SECS,
    )
    .await?;
    if sakka_db::baitai_jobs::cancel(&state.pool, id).await? {
        emit(&state, id, "canceled", 0);
        Ok(Json(CancelResponse { canceled: true }))
    } else {
        Err(ApiError::not_found(
            "no pending/processing baitai job with that id",
        ))
    }
}

fn capability_hashes(
    download_url: Option<&str>,
    outputs_json: Option<&str>,
) -> Result<Vec<String>, ApiError> {
    let mut urls = Vec::new();
    if let Some(url) = download_url {
        urls.push(url.to_string());
    }
    if let Some(raw) = outputs_json {
        let outputs: Vec<baitai_types::JobOutput> = serde_json::from_str(raw)?;
        urls.extend(outputs.into_iter().map(|output| output.url));
    }
    urls.into_iter()
        .map(|url| {
            let token = url
                .rsplit_once("/media-cap/")
                .map(|(_, token)| token)
                .filter(|token| !token.is_empty() && !token.contains('/'))
                .ok_or_else(|| ApiError::internal("job has an invalid media capability"))?;
            Ok(super::auth::sha256_hex(token))
        })
        .collect()
}

/// `GET /api/admin/baitai/events` — Server-Sent Events stream of baitai job-state
/// changes for the live admin queue (instance-admin–gated). Each message is a
/// JSON `BaitaiEvent`; the client patches a row's `progress` in place, or
/// refetches the enriched list when a job's status changes or a new job appears.
/// Lagged events (a very slow client) are skipped — the next reconcile fills the
/// gap.
pub async fn events(
    State(state): State<Arc<AppState>>,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {
    let stream = BroadcastStream::new(state.baitai_events.subscribe()).filter_map(|res| {
        res.ok()
            .map(|ev| Ok(Event::default().json_data(ev).unwrap_or_default()))
    });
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
mod tests;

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
        sakka_db::sessions::create(pool, &token, id, 604_800)
            .await
            .unwrap();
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
        let job_id = crate::api::baitai_client::submit(&hub_url, &submit_key, spec)
            .await
            .unwrap();

        // A Sakka AppState configured to PROXY the hub.
        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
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
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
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
            sakka_db::baitai_jobs::list_recent(&pool, 10)
                .await
                .unwrap()
                .is_empty(),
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
        let row = baitai_hub::db::jobs::get(&hub_pool, job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.status, "canceled", "cancel must act on the hub's row");
        for token in ["READ", "WRITE"] {
            assert!(
                sakka_db::media_cap_revocations::contains(
                    &pool,
                    &crate::api::auth::sha256_hex(token),
                )
                .await
                .unwrap(),
                "hub cancellation must revoke {token} in Sakka"
            );
        }
        let repeated = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/baitai/jobs/{job_id}/cancel"))
                    .header("cookie", format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(repeated.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn retry_failed_job_targets_hub_not_sakka() {
        let (hub_url, hub_pool, submit_key, admin_key) = spawn_hub().await;
        let source_sha = "a".repeat(64);
        let params = serde_json::json!({
            "_encoding": {
                "version": 1,
                "variant_id": "0123456789abcdef0123456789abcdef",
                "source_sha256": source_sha,
                "preset": null
            }
        });
        let old_download_url = "https://expired.example/source";
        let old_output_url = "https://expired.example/output";
        let job_id = crate::api::baitai_client::submit(
            &hub_url,
            &submit_key,
            baitai_types::HubSubmit {
                kind: baitai_types::JobKind::Avif,
                media_filename: "blog/cat.png".into(),
                space: Some("blog".into()),
                backend: "local".into(),
                quality: 73,
                params: Some(params.clone()),
                download_url: old_download_url.into(),
                outputs: vec![baitai_types::JobOutput {
                    format: "avif".into(),
                    url: old_output_url.into(),
                }],
            },
        )
        .await
        .unwrap();
        let worker_id = baitai_hub::db::keys::create(
            &hub_pool,
            &baitai_hub::auth::sha256_hex("worker"),
            "worker",
            "test worker",
        )
        .await
        .unwrap();
        baitai_hub::db::jobs::claim_next(&hub_pool, worker_id, 600, &[])
            .await
            .unwrap()
            .expect("submitted hub job is claimable");
        baitai_hub::db::jobs::mark_failed(&hub_pool, job_id, "expired caps", 1)
            .await
            .unwrap();
        for i in 0..101 {
            baitai_hub::db::jobs::enqueue(
                &hub_pool,
                &format!("blog/new-{i}.png"),
                Some("blog"),
                "local",
                "avif",
                80,
                None,
                None,
                Some("https://sakka.example/api/media-cap/READ"),
                Some(r#"[{"format":"avif","url":"https://sakka.example/api/media-cap/WRITE"}]"#),
            )
            .await
            .unwrap();
        }

        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "blog", "public").await;
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: "blog/cat.png".into(),
                content_type: "image/png".into(),
                size: 42,
                sha256: source_sha,
                uploaded_at: chrono::Utc::now().timestamp(),
                uploaded_by: None,
                backend: "local".into(),
                is_private: false,
                probe_json: None,
            },
        )
        .await
        .unwrap();
        let token_hash = crate::api::auth::hash_password("admin-global").unwrap();
        let mut st = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
        st.api_token_hash = Some(token_hash);
        st.baitai_hub_url = Some(hub_url);
        st.baitai_admin_key = Some(admin_key);
        st.public_base_url = "https://sakka.example".into();
        let state = std::sync::Arc::new(st);
        let session = admin_session(&pool).await;

        let resp = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/baitai/jobs/{job_id}/retry"))
                    .header("cookie", format!("sakka_session={session}"))
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let row = baitai_hub::db::jobs::get(&hub_pool, job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.status, "pending");
        assert_eq!(row.quality, 73, "retry must preserve the job specification");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(row.params_json.as_deref().unwrap()).unwrap(),
            params,
            "retry must preserve the original parameters"
        );
        let refreshed_download = row.download_url.as_deref().unwrap();
        assert_ne!(refreshed_download, old_download_url);
        assert!(refreshed_download.starts_with("https://sakka.example/api/media-cap/"));
        let outputs: Vec<baitai_types::JobOutput> =
            serde_json::from_str(row.outputs_json.as_deref().unwrap()).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(
            outputs[0].format, "avif",
            "retry must preserve output identity"
        );
        assert_ne!(outputs[0].url, old_output_url);
        assert!(
            outputs[0]
                .url
                .starts_with("https://sakka.example/api/media-cap/")
        );
        assert!(
            sakka_db::baitai_jobs::list_recent(&pool, 10)
                .await
                .unwrap()
                .is_empty(),
            "proxy retry must not touch Sakka's in-tree queue"
        );
    }
}

mod output;
pub use output::get_output;
