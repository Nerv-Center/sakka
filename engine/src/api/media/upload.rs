//! Validated media uploads and follow-up conversion scheduling.

use crate::api::media::destination::UploadSelection;
use crate::api::media::destination::lease::DestinationLease;
use crate::api::media::*;
use sakka_db::media::upload_limits::UploadLimits;
use std::collections::HashMap;
use tokio::sync::OwnedSemaphorePermit;

pub(crate) mod limits;
#[cfg(test)]
mod limits_tests;
#[cfg(test)]
mod limits_upload_tests;
mod store;

mod cpu;
mod followup;

mod names;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod security_tests;

struct UploadAdmission {
    destination: DestinationLease,
    permit: OwnedSemaphorePermit,
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: axum::http::HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let presenting_hash = crate::api::presented_credential_hash(&headers, state.is_https);
    // An unscoped upload is published from the shared media root. A signed-in
    // account with no editorial grant must not be able to plant public files.
    // Scoped uploads are checked again against their specific space below.
    crate::api::require_any_space_writer(&state.pool, &auth_user).await?;
    // Multer prefetches ready body chunks in next_field, before field.bytes.
    // Keep the entire parser lifetime admitted independently of CPU workers.
    let _upload_permit = state
        .upload_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::service_unavailable("Media uploads are busy; retry the upload"))?;
    let mut uploaded = Vec::new();
    let mut space_prefix: Option<String> = None;
    let mut backend_name: Option<String> = None;
    let mut expected_default: Option<String> = None;
    // Keyed by the file's privacy: one request can name several spaces.
    let mut implicit_backends: HashMap<bool, String> = HashMap::new();
    let mut destination_leases = HashMap::new();
    let mut reuse_config = None;
    let mut upload_limits: Option<(UploadLimits, u64)> = None;

    while let Some(field) = multipart.next_field().await? {
        // Check for the optional "space" text field
        if field.name() == Some("space") {
            let value = field.text().await.unwrap_or_default();
            if !value.is_empty() {
                // Validate the space slug
                if !value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    || value.starts_with('_')
                    || value.contains("..")
                {
                    return Err(ApiError::bad_request(format!(
                        "Invalid space slug: '{}'",
                        value
                    )));
                }
                space_prefix = Some(value);
            }
            continue;
        }

        // Check for the optional "backend" text field
        if field.name() == Some("backend") {
            let value = field.text().await.unwrap_or_default();
            if !value.is_empty() {
                if state.backend(&value).is_none() {
                    // Saved definitions that lack a running client are unavailable.
                    let _guard =
                        crate::mutation_store::recovery::read(&state.project_dir, &state.pool)
                            .await?;
                    let config = crate::site_config::load(&state.project_dir).await?;
                    return Err(refuse_explicit_backend(&state, &config.media, &value));
                }
                backend_name = Some(value);
            }
            continue;
        }

        if field.name() == Some("expected_default") && field.file_name().is_none() {
            if !uploaded.is_empty() || expected_default.is_some() {
                return Err(ApiError::bad_request(
                    "Send expected_default once, before the files",
                ));
            }
            expected_default = Some(field.text().await?);
            continue;
        }

        let raw_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let file_name = sanitize_filename(&raw_name)?;

        require_allowed_extension(&file_name)?;

        // Derive the Content-Type from the (extension-allow-listed, magic-checked
        // below) filename rather than the client-supplied multipart field. The
        // local serve path already ignores the stored value and uses the
        // extension, but the S3 backend re-emits whatever is stored — so a
        // client-chosen type (e.g. text/html on a %PDF-prefixed file) would be
        // served back verbatim on an S3 origin. Trust the extension, not the client.
        let content_type = mime_guess::from_path(&file_name)
            .first_or_octet_stream()
            .to_string();

        // At most two admitted parsers can wait for file processing. Wait
        // without copying file bytes; retain the slot through follow-up work.
        let permit = state
            .conversion_semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| {
                ApiError::service_unavailable("Media processing is busy; retry the upload")
            })?;
        let data = field.bytes().await?;

        if data.len() > MAX_FILE_SIZE {
            return Err(ApiError::bad_request(format!(
                "File '{}' exceeds maximum size of {} MB",
                file_name,
                MAX_FILE_SIZE / 1024 / 1024
            )));
        }

        // Per-space write gate: a scoped upload requires an actual write role in
        // that space. The editorial-grant check above is only the
        // site-wide minimum; without this, a writer in another space could inject
        // media into a space they cannot write to by setting the `space` field
        // (every other content-write path — posts::create etc. — checks this).
        // Unscoped (root) uploads require an editorial grant from the gate
        // above; they touch no particular space and cannot overwrite files.
        if let Some(space) = &space_prefix {
            require_space_write(&state.pool, &auth_user, space).await?;
        }

        // Apply space prefix if provided
        let scoped_name = match &space_prefix {
            Some(space) => format!("{}/{}", space, file_name),
            None => file_name.clone(),
        };

        // Default the file's privacy from the home space's visibility:
        // scoped uploads to a private space → private; otherwise → public.
        let is_private = derive_is_private_from_space(&state.pool, &scoped_name)
            .await
            .map_err(|error| {
                ApiError::internal_fault(format!("space lookup for an upload failed: {error}"))
            })?;

        let target_backend = backend_name
            .as_ref()
            .or_else(|| implicit_backends.get(&is_private));
        if target_backend.is_none_or(|name| !destination_leases.contains_key(name)) {
            let guard =
                crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
            let config = crate::site_config::load(guard.project()).await?;
            let selection = UploadSelection::resolve(&state, &config.media);
            let implicit = selection.implicit(is_private);
            let needs_local =
                backend_name.is_none() && is_private && selection.lacks_private_storage();
            if let Some(expected) = expected_default.take()
                && !needs_local
                && implicit.as_ref().ok() != Some(&expected.as_str())
            {
                return Err(ApiError::conflict(
                    "The upload default changed. Refresh the upload destinations and select the files again.",
                ));
            }
            let name = if let Some(name) = &backend_name {
                if !selection.available.contains(name) {
                    return Err(refuse_explicit_backend(&state, &config.media, name));
                }
                name.clone()
            } else {
                let name = implicit?.to_owned();
                implicit_backends.insert(is_private, name.clone());
                name
            };
            let lease = DestinationLease::shared(guard.project(), &name).await?;
            destination_leases.insert(name, lease);
        }

        let (data, sha256, permit) = cpu::prepare(
            permit,
            data,
            file_name.clone(),
            state.svg_validator.clone(),
            state.raster_uploads.clone(),
        )
        .await?;

        let size = data.len() as i64;

        let target_backend = backend_name
            .as_deref()
            .or_else(|| implicit_backends.get(&is_private).map(String::as_str))
            .expect("file destination resolved before processing");
        let media_backend = state
            .backend(target_backend)
            .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", target_backend)))?;

        let folder = scoped_name
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        if let Some(existing) = sakka_db::media::uploads::find_by_checksum(
            &state.pool,
            &sha256,
            folder,
            is_private,
            target_backend,
        )
        .await?
        {
            let config = match &reuse_config {
                Some(config) => config,
                None => reuse_config.insert(crate::site_config::load(&state.project_dir).await?),
            };
            let url = format!(
                "{}/{}",
                config.media.backend_base_url(&existing.backend),
                existing.filename
            );
            uploaded.push(MediaEntry {
                name: existing.filename,
                size: existing.size as u64,
                url,
            });
            drop(permit);
            continue;
        }
        let (limits, floor) = match upload_limits {
            Some(pair) => pair,
            None => {
                let limits = limits::load_limits(&state.pool)
                    .await
                    .map_err(limits::upload_limits_error)?;
                let floor = limits::load_floor(&state.pool)
                    .await
                    .map_err(limits::upload_limits_error)?;
                *upload_limits.insert((limits, floor))
            }
        };
        limits::check_floor(
            media_backend.as_ref(),
            &file_name,
            data.len() as u64,
            floor,
            "upload",
        )
        .await?;
        let now = sakka_content::dates::now_seconds();
        // Record in the media DB so ownership and metadata are queryable.
        // Keep the row around: it is the mint authority's source of truth for the
        // job's backend, so the encode-job enqueues below pass it to `submit`.
        let media_row = sakka_db::media::MediaRow {
            filename: scoped_name.clone(),
            content_type: content_type.clone(),
            size,
            sha256,
            uploaded_at: now,
            uploaded_by: if auth_user.id != 0 {
                Some(auth_user.id)
            } else {
                None
            },
            backend: target_backend.to_string(),
            is_private,
            probe_json: None,
        };
        let admission = UploadAdmission {
            permit,
            destination: destination_leases[target_backend].clone(),
        };
        let (entry, media_row, data, admission, claim) = store::store_upload(
            state.clone(),
            media_row,
            data,
            admission,
            &auth_user,
            presenting_hash.clone(),
            limits,
        )
        .await?;
        let scoped_name = media_row.filename.clone();

        // Follow-up encodes act under the uploader's authority, rechecked when
        // they are queued and whenever they act. The global token has no
        // account, so its uploads queue as system work.
        let authority = match auth_user.id {
            0 => sakka_db::baitai_jobs::JobAuthority::System,
            id => sakka_db::baitai_jobs::JobAuthority::Uploader(id),
        };

        let mut followup = followup::Options::default();
        // WebP runs locally in admitted blocking work. AVIF/JXL go to the
        // standalone baitai worker via the job queue — the main process
        // never spends CPU on them. No worker connected → those jobs simply wait.
        if baitai_media::is_image_convertible(&scoped_name) {
            let full_config = load_convert_config(&state.pool).await;

            if full_config.webp_enabled {
                followup.webp = Some(baitai_media::ConvertConfig {
                    avif_enabled: false,
                    jxl_enabled: false,
                    ..full_config.clone()
                });
            }

            for (kind, quality) in jobs_to_enqueue(&full_config) {
                let Some(jk) = baitai_types::JobKind::parse(kind) else {
                    continue;
                };
                queue_followup(
                    &state,
                    &media_row,
                    authority,
                    presenting_hash.as_deref(),
                    jk,
                    quality,
                    None,
                )
                .await;
            }
        }

        // Generate video thumbnail in the background (same semaphore).
        if baitai_media::is_video_convertible(&scoped_name) {
            let config = load_convert_config(&state.pool).await;
            followup.thumbnail = config.generate_video_thumbnails;
            followup.probe = true;

            queue_video_encode(&state, &media_row, authority, presenting_hash.as_deref()).await;
        }

        followup::schedule(
            admission,
            data,
            media_backend.clone(),
            scoped_name,
            followup,
            claim,
            state.raster_uploads.clone(),
        )
        .await?;
        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}

fn refuse_explicit_backend(
    state: &AppState,
    config: &sakka_content::config::MediaConfig,
    name: &str,
) -> ApiError {
    if state.backend(name).is_some() || config.resolved_backends().contains_key(name) {
        ApiError::conflict(format!(
            "Upload backend '{name}' is unavailable. Select another backend."
        ))
    } else {
        ApiError::bad_request(format!("Unknown backend: '{name}'"))
    }
}

/// Queue the automatic encode of a stored video when any transcoding flag is
/// on. The params are snapshotted here so the worker has a stable spec even if
/// settings change mid-flight.
pub(super) async fn queue_video_encode(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    authority: sakka_db::baitai_jobs::JobAuthority,
    presented: Option<&str>,
) {
    let v = load_video_params(&state.pool).await;
    if v.normalize || v.optimize || v.av1 {
        let params = serde_json::to_string(&v).ok();
        queue_followup(
            state,
            media_row,
            authority,
            presented,
            baitai_types::JobKind::Video,
            0,
            params.as_deref(),
        )
        .await;
    }
}

/// Queue one follow-up encode of an upload or a move. That already succeeded
/// and the original always serves, so a refused encode is logged, not returned.
async fn queue_followup(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    authority: sakka_db::baitai_jobs::JobAuthority,
    presented: Option<&str>,
    kind: baitai_types::JobKind,
    quality: i64,
    params_json: Option<&str>,
) {
    use sakka_db::baitai_jobs::Admit;
    let request = crate::api::baitai_submit::JobRequest {
        authority,
        presented,
        kind,
        quality,
        params_json,
        retry_of: None,
    };
    let name = &media_row.filename;
    match crate::api::baitai_submit::submit(state, media_row, request).await {
        Ok(Admit::Admitted(job_id)) => {
            crate::api::baitai_admin_handler::emit(state, job_id, "pending", 0);
        }
        Ok(Admit::OverQuota) => eprintln!(
            "baitai: skipping {} encode job for '{name}': uploader at pending-job quota ({})",
            kind.as_str(),
            sakka_db::baitai_jobs::UPLOADER_IN_FLIGHT_LIMIT
        ),
        Ok(refused) => eprintln!(
            "baitai: {} encode job for '{name}' refused: {refused:?}",
            kind.as_str()
        ),
        Err(e) => eprintln!("enqueue {} job for '{name}' failed: {e}", kind.as_str()),
    }
}
