use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::Json;

use crate::media::MediaEntry;
use crate::serve::AppState;

use super::ApiError;

/// Maximum upload size per file: 50 MB
const MAX_FILE_SIZE: usize = 50 * 1024 * 1024;

/// Allowed file extensions for media uploads.
const ALLOWED_EXTENSIONS: &[&str] = &[
    // Images
    "jpg", "jpeg", "png", "gif", "webp", "svg", "ico", "avif", "bmp", "tiff", "tif",
    // Documents
    "pdf",
    // Audio
    "mp3", "ogg", "wav", "flac", "aac", "m4a",
    // Video
    "mp4", "webm", "ogv", "mov",
    // Fonts
    "woff", "woff2", "ttf", "otf", "eot",
    // Archives (for downloads)
    "zip", "tar", "gz",
];

fn has_allowed_extension(filename: &str) -> bool {
    let lower = filename.to_lowercase();
    ALLOWED_EXTENSIONS.iter().any(|ext| lower.ends_with(&format!(".{}", ext)))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let entries = state.media_backend.list().await?;
    Ok(Json(entries))
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let mut uploaded = Vec::new();

    while let Some(field) = multipart.next_field().await? {
        let file_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        if !has_allowed_extension(&file_name) {
            return Err(ApiError::bad_request(format!(
                "File type not allowed: '{}'. Allowed: images, PDF, audio, video, fonts, archives.",
                file_name
            )));
        }

        let content_type = field
            .content_type()
            .map(|ct| ct.to_string())
            .unwrap_or_else(|| "application/octet-stream".to_string());

        let data = field.bytes().await?;

        if data.len() > MAX_FILE_SIZE {
            return Err(ApiError::bad_request(format!(
                "File '{}' exceeds maximum size of {} MB",
                file_name,
                MAX_FILE_SIZE / 1024 / 1024
            )));
        }

        let entry = state
            .media_backend
            .upload(&file_name, &data, &content_type)
            .await?;

        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state.media_backend.delete(&filename).await?;

    Ok(Json(serde_json::json!({ "deleted": filename })))
}
