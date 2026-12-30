//! Listing and enrichment for the admin encoding queue.
//! Access decisions are enforced before job details are returned.
use super::*;

pub(crate) type VisibleCache = std::collections::HashMap<(String, bool), bool>;

/// Cache the source gate per space and privacy class while walking a bounded
/// queue page. A private unscoped upload remains file-specific.
pub(crate) async fn source_visible<E>(
    filename: &str,
    row: Option<&sakka_db::media::MediaRow>,
    scoped: &mut VisibleCache,
    check: impl std::future::Future<Output = Result<bool, E>>,
) -> Result<bool, E> {
    let key = sakka_media::scoped_prefix(filename)
        .map(|space| (space.to_owned(), row.is_some_and(|row| row.is_private)));
    if let Some(key) = &key
        && let Some(visible) = scoped.get(key)
    {
        return Ok(*visible);
    }
    let visible = check.await?;
    if let Some(key) = key {
        scoped.insert(key, visible);
    }
    Ok(visible)
}

async fn pool_source_visible(
    state: &Arc<AppState>,
    user: &AuthUser,
    filename: &str,
    row: Option<&sakka_db::media::MediaRow>,
    scoped: &mut VisibleCache,
) -> Result<bool, ApiError> {
    source_visible(filename, row, scoped, async {
        match crate::api::access::require_media_filename_read(state, user, filename, row).await {
            Ok(()) => Ok(true),
            Err(error) if error.0 == axum::http::StatusCode::NOT_FOUND => Ok(false),
            Err(error) => Err(error),
        }
    })
    .await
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
    let limit = clamp_limit(query.limit, 100, 500);

    // Proxy the standalone hub when configured (hub URL + admin key). Sakka
    // still owns the byte plane, so it enriches the hub's job-plane rows with
    // output_path + source_specs before rendering.
    #[cfg(feature = "serve")]
    if let (Some(hub_url), Some(admin_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_admin_key.as_deref(),
    ) {
        return list_jobs_proxied(&state, &auth_user, hub_url, admin_key, limit).await;
    }

    // In-tree queue (default).
    let rows = sakka_db::baitai_jobs::list_recent(&state.pool, 500).await?;

    // The same batched media rows drive source authorization and video specs.
    let filenames: Vec<String> = rows.iter().map(|r| r.media_filename.clone()).collect();
    let media_map = if filenames.is_empty() {
        std::collections::HashMap::new()
    } else {
        sakka_db::media::find_many(&state.pool, &filenames).await?
    };

    let mut scoped = std::collections::HashMap::new();
    let mut visible_rows = Vec::new();
    for row in rows {
        if pool_source_visible(
            &state,
            &auth_user,
            &row.media_filename,
            media_map.get(&row.media_filename),
            &mut scoped,
        )
        .await?
        {
            visible_rows.push(row);
            if visible_rows.len() == limit as usize {
                break;
            }
        }
    }

    let jobs = visible_rows
        .into_iter()
        .map(|row| job_view(row, &media_map))
        .collect();
    let now = sakka_content::dates::now_seconds();
    let encoder_online = sakka_db::api_tokens::latest_used_at_for_scope(&state.pool, "baitai")
        .await?
        .is_some_and(|ts| now - ts <= ENCODER_ONLINE_WINDOW_SECS);
    Ok(Json(BaitaiJobsResponse {
        jobs,
        encoder_online,
    }))
}

pub(crate) fn job_view(
    r: sakka_db::baitai_jobs::JobRow,
    media_map: &std::collections::HashMap<String, sakka_db::media::MediaRow>,
) -> BaitaiJobView {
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
    // same typed shape `baitai_media::video::VideoProbe` wrote it in.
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
    user: &AuthUser,
    hub_url: &str,
    admin_key: &str,
    limit: i64,
) -> Result<Json<BaitaiJobsResponse>, ApiError> {
    let (jobs, encoder_online) = proxied_views(
        state,
        user,
        hub_url,
        admin_key,
        HubView::Queue {
            limit: limit as usize,
        },
    )
    .await?;
    Ok(Json(BaitaiJobsResponse {
        jobs,
        encoder_online,
    }))
}

/// Only the queue reconciles job status. Reading logs must not complete
/// local jobs or trigger retention of older records.
pub(crate) enum HubView {
    Queue { limit: usize },
    Logs,
}

/// Read the hub queue and enrich the jobs visible to this caller.
#[cfg(feature = "serve")]
pub(crate) async fn proxied_views(
    state: &Arc<AppState>,
    user: &AuthUser,
    hub_url: &str,
    admin_key: &str,
    view: HubView,
) -> Result<(Vec<BaitaiJobView>, bool), ApiError> {
    let (limit, hub) = match view {
        HubView::Queue { limit } => (
            limit,
            crate::api::baitai_client::list_jobs(hub_url, admin_key).await,
        ),
        HubView::Logs => (100, state.hub_log_jobs.read(hub_url, admin_key).await),
    };
    let hub = hub.map_err(|e| {
        // Log the detail server-side; a remote service's error text must not
        // be forwarded into the admin response (topology / hub-controlled content).
        tracing::error!("baitai-hub list failed: {e:#}");
        ApiError::internal("baitai-hub request failed")
    })?;
    // Media rows are Sakka-owned even when the queue lives in the hub.
    let filenames: Vec<String> = hub.jobs.iter().map(|j| j.media_filename.clone()).collect();
    let media_map = if filenames.is_empty() {
        std::collections::HashMap::new()
    } else {
        sakka_db::media::find_many(&state.pool, &filenames).await?
    };

    let mut scoped = std::collections::HashMap::new();
    let mut visible_jobs = Vec::new();
    for mut job in hub.jobs {
        // Sakka names a hub job by its own record, and lists only the hub
        // jobs it admitted. A record ends when the hub reports its job ended.
        let Some(record) = sakka_db::baitai_jobs::find_by_hub_job_id(&state.pool, job.id).await?
        else {
            continue;
        };
        if matches!(view, HubView::Queue { .. }) {
            crate::api::hub_jobs::follow_hub_status(
                state,
                record.id,
                &job.status,
                job.last_error.as_deref(),
            )
            .await?;
        }
        job.id = record.id;
        if pool_source_visible(
            state,
            user,
            &job.media_filename,
            media_map.get(&job.media_filename),
            &mut scoped,
        )
        .await?
        {
            visible_jobs.push(job);
            if visible_jobs.len() == limit {
                break;
            }
        }
    }

    let jobs = visible_jobs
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
    Ok((jobs, hub.encoder_online))
}
