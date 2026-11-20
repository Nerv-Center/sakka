//! Validated media uploads and follow-up conversion scheduling.

use crate::api::media::*;

mod store;

mod cpu;
mod followup;

mod names;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod security_tests;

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
    let mut reuse_config = None;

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
                    return Err(ApiError::bad_request(format!("Unknown backend: '{value}'")));
                }
                backend_name = Some(value);
            }
            continue;
        }

        let raw_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let file_name = sanitize_filename(&raw_name)?;

        if !has_allowed_extension(&file_name) {
            return Err(ApiError::bad_request(format!(
                "File type not allowed: '{}'. Allowed: images, PDF, audio, video, fonts, archives.",
                file_name
            )));
        }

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

        let (data, sha256, permit) =
            cpu::prepare(permit, data, file_name.clone(), state.svg_validator.clone()).await?;

        // Apply space prefix if provided
        let scoped_name = match &space_prefix {
            Some(space) => format!("{}/{}", space, file_name),
            None => file_name.clone(),
        };

        let size = data.len() as i64;

        let target_backend = backend_name.as_deref().unwrap_or(&state.default_backend);
        let media_backend = state
            .backend(target_backend)
            .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", target_backend)))?;

        // Record in the media DB so ownership and metadata are queryable.
        // Default the file's privacy from the home space's visibility:
        // scoped uploads to a private space → private; otherwise → public.
        let is_private = derive_is_private_from_space(&state.pool, &scoped_name).await;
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
        let now = sakka_content::dates::now_seconds();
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
        let (entry, media_row, data, permit, claim) = store::store_upload(
            state.clone(),
            media_row,
            data,
            permit,
            &auth_user,
            presenting_hash.clone(),
        )
        .await?;
        let scoped_name = media_row.filename.clone();

        let _ = sakka_db::audit::log(
            &state.pool,
            Some(auth_user.id).filter(|&id| id != 0),
            sakka_db::audit::actions::MEDIA_UPLOAD,
            Some("media"),
            Some(&scoped_name),
            None,
            None,
        )
        .await;

        // Attribute enqueued jobs to the uploader (id 0 = no real user → NULL,
        // never quota-limited) and check the per-user in-flight cap once for this
        // upload. When over quota we skip enqueueing encode jobs below; the
        // upload already succeeded and the original always serves.
        let creator = Some(auth_user.id).filter(|&id| id != 0);
        let over_quota = match creator {
            Some(uid) => sakka_db::baitai_jobs::count_pending_for_user(&state.pool, uid)
                .await
                .map(|n| n >= MAX_PENDING_JOBS_PER_USER)
                .unwrap_or(false),
            None => false,
        };

        let mut followup = followup::Options::default();
        // WebP runs locally in admitted blocking work. AVIF/JXL go to the
        // standalone baitai worker via the job queue — the main process
        // never spends CPU on them. No worker connected → those jobs simply wait.
        if media::convert::is_image_convertible(&scoped_name) {
            let full_config = load_convert_config(&state.pool).await;

            if full_config.webp_enabled {
                followup.webp = Some(media::convert::ConvertConfig {
                    avif_enabled: false,
                    jxl_enabled: false,
                    ..full_config.clone()
                });
            }

            let space = media::scoped_prefix(&scoped_name).map(|s| s.to_string());
            let image_jobs = jobs_to_enqueue(&full_config);
            if over_quota {
                if !image_jobs.is_empty() {
                    eprintln!(
                        "baitai: skipping {} image encode job(s) for '{scoped_name}': \
                         user {} at pending-job quota ({MAX_PENDING_JOBS_PER_USER})",
                        image_jobs.len(),
                        auth_user.id
                    );
                }
            } else {
                for (kind, quality) in image_jobs {
                    let Some(jk) = baitai_types::JobKind::parse(kind) else {
                        continue;
                    };
                    match crate::api::baitai_submit::submit(
                        &state,
                        &media_row,
                        space.as_deref(),
                        jk,
                        quality,
                        None,
                        creator,
                        None, // created_by_key: uploads are user-attributed, not key-attributed
                    )
                    .await
                    {
                        Ok(job_id) => {
                            crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0);
                        }
                        Err(e) => eprintln!("enqueue {kind} job for '{scoped_name}' failed: {e}"),
                    }
                }
            }
        }

        // Generate video thumbnail in the background (same semaphore).
        if media::convert::is_video_convertible(&scoped_name) {
            let config = load_convert_config(&state.pool).await;
            followup.thumbnail = config.generate_video_thumbnails;
            followup.probe = true;

            // Enqueue a video transcode job when any transcoding flag is on.
            // The sanitized `scoped_name` (same as the image enqueue uses) is
            // the canonical filename; params are snapshotted at enqueue time so
            // the worker has a stable spec even if settings change mid-flight.
            let v = load_video_params(&state.pool).await;
            if v.normalize || v.optimize || v.av1 {
                if over_quota {
                    eprintln!(
                        "baitai: skipping video encode job for '{scoped_name}': \
                         user {} at pending-job quota ({MAX_PENDING_JOBS_PER_USER})",
                        auth_user.id
                    );
                } else {
                    let space = media::scoped_prefix(&scoped_name).map(|s| s.to_string());
                    let params = serde_json::to_string(&v).ok();
                    match crate::api::baitai_submit::submit(
                        &state,
                        &media_row,
                        space.as_deref(),
                        baitai_types::JobKind::Video,
                        0,
                        params.as_deref(),
                        creator,
                        None, // created_by_key: uploads are user-attributed, not key-attributed
                    )
                    .await
                    {
                        Ok(job_id) => {
                            crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0);
                        }
                        Err(e) => eprintln!("enqueue video job for '{scoped_name}' failed: {e}"),
                    }
                }
            }
        }

        followup::schedule(
            permit,
            data,
            media_backend.clone(),
            scoped_name,
            followup,
            claim,
        )
        .await?;
        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}
