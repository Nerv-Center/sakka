//! Admin-gated access to encoded output files.
use super::*;

/// Inspect an encoded output through the existing admin gate. Direct public
/// access to `.variants/` stays blocked, including for private originals.
pub async fn get_output(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((id, format)): Path<(i64, String)>,
    req: axum::extract::Request,
) -> Result<axum::response::Response, ApiError> {
    use axum::{
        http::{HeaderValue, header},
        response::IntoResponse,
    };
    use sakka_media::OutputAccess;
    use tower::ServiceExt;
    use tower_http::services::ServeFile;
    let (filename, backend_name, kind, status, params, created_at) = {
        #[cfg(feature = "serve")]
        if let (Some(url), Some(key)) = (
            state.baitai_hub_url.as_deref(),
            state.baitai_admin_key.as_deref(),
        ) {
            let job = crate::api::baitai_client::get_job(url, key, id)
                .await?
                .ok_or_else(|| ApiError::not_found("No such encoding job"))?;
            (
                job.media_filename,
                job.backend,
                job.kind,
                job.status,
                job.params.map(|p| p.to_string()),
                job.created_at,
            )
        } else {
            let job = sakka_db::baitai_jobs::get(&state.pool, id)
                .await?
                .ok_or_else(|| ApiError::not_found("No such encoding job"))?;
            (
                job.media_filename,
                job.backend,
                job.kind,
                job.status,
                job.params_json,
                job.created_at,
            )
        }
        #[cfg(not(feature = "serve"))]
        {
            let job = sakka_db::baitai_jobs::get(&state.pool, id)
                .await?
                .ok_or_else(|| ApiError::not_found("No such encoding job"))?;
            (
                job.media_filename,
                job.backend,
                job.kind,
                job.status,
                job.params_json,
                job.created_at,
            )
        }
    };
    if status != "done" {
        return Err(ApiError::not_found("This encoding has not completed"));
    }
    let row = sakka_db::media::find(&state.pool, &filename)
        .await?
        .ok_or_else(|| ApiError::not_found("Source media no longer exists"))?;
    crate::api::access::require_media_source_read(&state, &auth_user, &row).await?;
    let expected_sha256 = if let Some(raw) = params
        .as_deref()
        .and_then(|p| serde_json::from_str::<serde_json::Value>(p).ok())
        .and_then(|p| {
            p.get(baitai_types::encoding::ENCODING_METADATA_KEY)
                .cloned()
        }) {
        let metadata: baitai_types::encoding::EncodingMetadata = serde_json::from_value(raw)
            .map_err(|_| ApiError::not_found("Invalid output identity"))?;
        metadata.source_sha256
    } else {
        None
    };
    if !source_is_current(
        &row,
        &backend_name,
        &filename,
        created_at,
        expected_sha256.as_deref(),
    ) {
        return Err(ApiError::not_found(
            "The source changed after this encoding was queued",
        ));
    }
    let kind = baitai_types::JobKind::parse(&kind)
        .ok_or_else(|| ApiError::not_found("Unknown output format"))?;
    let path = crate::api::baitai_submit::derive_outputs(kind, &filename, params.as_deref())
        .into_iter()
        .find(|(fmt, _)| fmt == &format)
        .map(|(_, path)| path)
        .ok_or_else(|| ApiError::not_found("No such output"))?;
    let backend = state
        .backend(&backend_name)
        .ok_or_else(|| ApiError::not_found("Storage backend unavailable"))?;
    let access = backend
        .output_access(&path, 60)
        .await
        .map_err(|_| ApiError::not_found("Output is unavailable. Image outputs may be skipped when they are not smaller than the source"))?;
    let mut response = match access {
        OutputAccess::LocalFile(path) => ServeFile::new(path)
            .oneshot(req)
            .await
            .map_err(|_| ApiError::internal("Could not stream encoding output"))?
            .into_response(),
        OutputAccess::SignedUrl(url) => axum::response::Redirect::temporary(&url).into_response(),
    };
    let content_type = match format.as_str() {
        "avif" => "image/avif",
        "jxl" => "image/jxl",
        "png" => "image/png",
        "jpeg" => "image/jpeg",
        _ => "video/mp4",
    };
    if response.status().is_success() {
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}
