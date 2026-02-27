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

/// Validates that file content matches expected magic bytes for its extension.
/// Prevents disguised files (e.g., an .exe renamed to .png).
fn validate_magic_bytes(data: &[u8], filename: &str) -> Result<(), ApiError> {
    let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();

    if data.is_empty() {
        return Err(ApiError::bad_request(format!("File '{}' is empty", filename)));
    }

    let valid = match ext.as_str() {
        "png" => data.starts_with(b"\x89PNG"),
        "jpg" | "jpeg" => data.starts_with(b"\xff\xd8\xff"),
        "gif" => data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"),
        "bmp" => data.starts_with(b"BM"),
        "webp" => data.starts_with(b"RIFF"),
        "tiff" | "tif" => data.starts_with(b"II\x2a\x00") || data.starts_with(b"MM\x00\x2a"),
        "ico" => data.starts_with(b"\x00\x00\x01\x00"),
        "pdf" => data.starts_with(b"%PDF"),
        "zip" => data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06"),
        "gz" => data.starts_with(b"\x1f\x8b"),
        "mp3" => {
            data.starts_with(b"\xff\xfb")
                || data.starts_with(b"\xff\xf3")
                || data.starts_with(b"\xff\xf2")
                || data.starts_with(b"ID3")
        }
        "ogg" | "ogv" => data.starts_with(b"OggS"),
        "flac" => data.starts_with(b"fLaC"),
        "wav" => data.starts_with(b"RIFF"),
        "webm" => data.starts_with(b"\x1a\x45\xdf\xa3"),
        "woff" => data.starts_with(b"wOFF"),
        "woff2" => data.starts_with(b"wOF2"),
        "ttf" => data.starts_with(b"\x00\x01\x00\x00"),
        "otf" => data.starts_with(b"OTTO"),
        "mp4" | "mov" | "m4a" | "avif" => data.len() >= 8 && &data[4..8] == b"ftyp",
        // SVG (text/XML), AAC (variable sync word), TAR (no standard magic),
        // EOT (complex header) — skip validation for these
        _ => return Ok(()),
    };

    if !valid {
        return Err(ApiError::bad_request(format!(
            "File '{}' content does not match its .{} extension",
            filename, ext
        )));
    }

    Ok(())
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

        validate_magic_bytes(&data, &file_name)?;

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
