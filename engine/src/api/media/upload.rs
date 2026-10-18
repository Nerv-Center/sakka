//! Validated media uploads and follow-up conversion scheduling.

use crate::api::media::*;

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    require_content_creator(&auth_user)?;
    let mut uploaded = Vec::new();
    let mut space_prefix: Option<String> = None;
    let mut backend_name: Option<String> = None;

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
                    return Err(ApiError::bad_request(format!(
                        "Unknown backend: '{}'. Available: {:?}",
                        value,
                        state.media_backends.keys().collect::<Vec<_>>()
                    )));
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

        let data = field.bytes().await?;

        if data.len() > MAX_FILE_SIZE {
            return Err(ApiError::bad_request(format!(
                "File '{}' exceeds maximum size of {} MB",
                file_name,
                MAX_FILE_SIZE / 1024 / 1024
            )));
        }

        // Per-space write gate: a scoped upload requires an actual write role in
        // that space. The require_content_creator check above is only the
        // system-tier minimum; without this, any authenticated user could inject
        // media into a space they cannot write to by setting the `space` field
        // (every other content-write path — posts::create etc. — checks this).
        // Unscoped (root) uploads stay at the system-tier gate: they touch no
        // space and the local backend refuses overwrites.
        if let Some(space) = &space_prefix {
            require_space_write(&state.pool, &auth_user, space).await?;
        }

        validate_magic_bytes(&data, &file_name)?;

        // SVG files need XSS sanitization — reject if they contain dangerous content
        if file_name.to_lowercase().ends_with(".svg") {
            validate_svg_safe(&data, &file_name)?;
        }

        // Strip EXIF/XMP/IPTC metadata and re-encode images to prevent
        // polyglot file attacks. Decodes to raw pixels (discards all
        // non-pixel data) then re-encodes in the original format.
        let data = match media::convert::sanitize_image(&data, &file_name) {
            Ok(Some(clean)) => {
                tracing::debug!(
                    "sanitized image: {} ({} → {} bytes)",
                    file_name,
                    data.len(),
                    clean.len()
                );
                clean.into()
            }
            Ok(None) => data, // not an image format we sanitize (GIF, SVG, video)
            Err(e) => {
                return Err(ApiError::bad_request(format!(
                    "image sanitization failed for '{}': {e}",
                    file_name
                )));
            }
        };

        // Apply space prefix if provided
        let scoped_name = match &space_prefix {
            Some(space) => format!("{}/{}", space, file_name),
            None => file_name.clone(),
        };

        let sha256 = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();
        let size = data.len() as i64;

        let target_backend = backend_name.as_deref().unwrap_or(&state.default_backend);
        let media_backend = state
            .backend(target_backend)
            .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", target_backend)))?;

        let entry = media_backend
            .upload(&scoped_name, &data, &content_type)
            .await?;

        // Record in the media DB so ownership and metadata are queryable.
        // Default the file's privacy from the home space's visibility:
        // scoped uploads to a private space → private; otherwise → public.
        let is_private = derive_is_private_from_space(&state.pool, &scoped_name).await;
        let now = chrono::Utc::now().timestamp();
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
        if let Err(e) = insert_uploaded_media_row(&state.pool, &media_row).await {
            // The bytes were already written to the backend above. A file with no
            // media row is treated as PUBLIC by the serve gate, so a swallowed
            // row-insert failure on a private-space upload would leave a private
            // file served to anyone. Fail closed: roll back the orphaned bytes and
            // reject the upload rather than continue as success.
            eprintln!(
                "DB media upsert failed for {scoped_name}: {e} — rolling back uploaded bytes"
            );
            let _ = media_backend.delete(&scoped_name).await;
            return Err(ApiError::internal(
                "Failed to record uploaded media; the upload was rolled back",
            ));
        }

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

        // WebP stays inline (fast, libwebp, no external CLI) so every image gets
        // an immediate optimized variant. AVIF/JXL are offloaded to the
        // standalone baitai worker via the job queue — the main process
        // never spends CPU on them. No worker connected → those jobs simply wait.
        if media::convert::is_image_convertible(&scoped_name) {
            let full_config = load_convert_config(&state.pool).await;

            if full_config.webp_enabled {
                let backend = media_backend.clone();
                let name = scoped_name.clone();
                let source = data.to_vec();
                let webp_only = media::convert::ConvertConfig {
                    avif_enabled: false,
                    jxl_enabled: false,
                    ..full_config.clone()
                };
                let sem = state.conversion_semaphore.clone();
                tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire().await else {
                        return;
                    };
                    let name2 = name.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        media::convert::generate_image_variants(&source, &webp_only)
                    })
                    .await;
                    if let Ok(variants) = result
                        && let Some(webp) = variants.webp
                    {
                        let path = media::convert::image_variant_paths(&name2).webp;
                        if let Err(e) = backend.upload(&path, &webp, "image/webp").await {
                            eprintln!("webp variant for '{name2}' failed: {e}");
                        }
                    }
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
                            crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0)
                        }
                        Err(e) => eprintln!("enqueue {kind} job for '{scoped_name}' failed: {e}"),
                    }
                }
            }
        }

        // Generate video thumbnail in the background (same semaphore).
        if media::convert::is_video_convertible(&scoped_name) {
            let config = load_convert_config(&state.pool).await;
            if config.generate_video_thumbnails {
                let backend = media_backend.clone();
                let name = scoped_name.clone();
                let source = data.to_vec();
                let sem = state.conversion_semaphore.clone();
                tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire().await else {
                        return;
                    };
                    let name2 = name.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        media::convert::video::extract_thumbnail(&source, 1.0)
                    })
                    .await;
                    if let Ok(Ok(Some(thumb))) = result {
                        let thumb_path = media::convert::video::thumbnail_path(&name2);
                        if let Err(e) = backend.upload(&thumb_path, &thumb, "image/jpeg").await {
                            eprintln!("Video thumbnail for '{name2}' failed: {e}");
                        }
                    }
                });
            }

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
                            crate::api::baitai_admin_handler::emit(&state, job_id, "pending", 0)
                        }
                        Err(e) => eprintln!("enqueue video job for '{scoped_name}' failed: {e}"),
                    }
                }
            }

            // Probe video source specs and store on the media row (best-effort).
            {
                let pool2 = state.pool.clone();
                let name2 = scoped_name.clone();
                let source2 = data.to_vec();
                let sem = state.conversion_semaphore.clone();
                tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire().await else {
                        return;
                    };
                    let name3 = name2.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        sakka_media::convert::video::probe(&source2, &name3)
                    })
                    .await;
                    if let Ok(Some(p)) = result {
                        if let Ok(json) = serde_json::to_string(&p) {
                            if let Err(e) =
                                sakka_db::media::set_probe_json(&pool2, &name2, &json).await
                            {
                                eprintln!("probe_json set for '{name2}' failed: {e}");
                            }
                        }
                    }
                });
            }
        }

        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}
