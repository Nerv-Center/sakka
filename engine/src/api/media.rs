use std::io::{Cursor, Write};
use std::path::Path as StdPath;
use std::sync::Arc;

use axum::extract::{Multipart, Path, Query, State};
use axum::Extension;
use axum::Json;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::auth::AuthUser;
use sakka_content::config::SiteConfig;
use sakka_media::MediaEntry;
use crate::serve::AppState;

use super::{require_admin, require_owner_or_editor, ApiError};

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

/// Reject SVG files that contain potentially dangerous content (XSS vectors).
/// Rather than trying to sanitize (which is error-prone with XML), we reject
/// uploads that contain any scripting constructs.
fn validate_svg_safe(data: &[u8], filename: &str) -> Result<(), ApiError> {
    let content = std::str::from_utf8(data).map_err(|_| {
        ApiError::bad_request(format!("SVG file '{}' contains invalid UTF-8", filename))
    })?;

    let lower = content.to_lowercase();

    // Reject <script> elements
    if lower.contains("<script") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains <script> elements which are not allowed",
            filename
        )));
    }

    // Reject event handler attributes (on*)
    // Match patterns like: onload=, onerror=, onclick=, onmouseover=, etc.
    // Look for 'on' followed by a word followed by '=' inside a tag context
    for attr in &[
        "onload", "onerror", "onclick", "onmouseover", "onmouseout",
        "onmouseenter", "onmouseleave", "onmousedown", "onmouseup",
        "onfocus", "onblur", "onresize", "onscroll", "onsubmit",
        "onkeydown", "onkeyup", "onkeypress", "onchange", "oninput",
        "onanimationend", "onanimationstart", "ontouchstart", "ontouchend",
    ] {
        // Check for attr= or attr = (with optional spaces)
        if lower.contains(&format!("{}=", attr))
            || lower.contains(&format!("{} =", attr))
        {
            return Err(ApiError::bad_request(format!(
                "SVG file '{}' contains '{}' event handler which is not allowed",
                filename, attr
            )));
        }
    }

    // Reject <foreignObject> — can embed arbitrary HTML
    if lower.contains("<foreignobject") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains <foreignObject> elements which are not allowed",
            filename
        )));
    }

    // Reject javascript: URLs in href/xlink:href attributes
    if lower.contains("javascript:") {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains javascript: URLs which are not allowed",
            filename
        )));
    }

    // Reject <use> with external references (data exfiltration)
    if lower.contains("<use") && (lower.contains("href=\"http") || lower.contains("href='http")) {
        return Err(ApiError::bad_request(format!(
            "SVG file '{}' contains <use> with external references which are not allowed",
            filename
        )));
    }

    Ok(())
}

/// Sanitize a media filename: strip path components, reject dangerous patterns,
/// enforce length limit.
fn sanitize_filename(filename: &str) -> Result<String, ApiError> {
    // Take only the basename (strip any directory components)
    let name = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename);

    if name.is_empty() {
        return Err(ApiError::bad_request("Filename must not be empty"));
    }

    // Reject path traversal and null bytes
    if name.contains("..") || name.contains('\0') {
        return Err(ApiError::bad_request(format!(
            "Filename '{}' contains invalid characters",
            name
        )));
    }

    // Reject dot-prefixed files (hidden files)
    if name.starts_with('.') {
        return Err(ApiError::bad_request(format!(
            "Filename '{}' must not start with a dot",
            name
        )));
    }

    // Reject control characters
    if name.chars().any(|c| c.is_control()) {
        return Err(ApiError::bad_request(format!(
            "Filename '{}' contains control characters",
            name
        )));
    }

    // Enforce maximum length (255 bytes)
    if name.len() > 255 {
        return Err(ApiError::bad_request(
            "Filename exceeds 255 character limit",
        ));
    }

    Ok(name.to_string())
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let entries = state.media_backend.list().await?;
    Ok(Json(entries))
}

#[derive(Serialize)]
pub struct AdminMediaEntry {
    pub filename:         String,
    pub content_type:     String,
    pub size:             i64,
    pub sha256:           String,
    pub uploaded_at:      i64,
    pub uploaded_by:      Option<i64>,
    pub uploaded_by_name: Option<String>,
    pub url:              String,
}

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

#[derive(Deserialize)]
pub struct AdminMediaQuery {
    pub uploader: Option<i64>,
    pub space:    Option<String>,
    pub limit:    Option<i64>,
    pub offset:   Option<i64>,
}

/// `GET /api/admin/media[?uploader=<user_id>&limit=100&offset=0]`
///
/// Returns media metadata from the DB index, optionally filtered by uploader.
/// Unlike the public `GET /api/media` endpoint (which reads from the filesystem),
/// this returns richer metadata including uploader, sha256, url, and uploader name.
pub async fn list_admin(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<AdminMediaQuery>,
) -> Result<Json<Vec<AdminMediaEntry>>, ApiError> {
    require_admin(&auth_user)?;

    let limit = query.limit.unwrap_or(DEFAULT_PAGE_SIZE).min(500);
    let offset = query.offset.unwrap_or(0);

    let config = SiteConfig::load(&state.project_dir)?;
    let base_url = config.media.base_url();

    let entries: Vec<AdminMediaEntry> = match query.uploader {
        Some(uid) => {
            // Filtered by uploader — use the simple query, no username join needed.
            let rows = sakka_db::media::list_by_uploader(&state.pool, uid, limit, offset).await?;
            rows.into_iter()
                .map(|r| AdminMediaEntry {
                    url: format!("{}/{}", base_url, r.filename),
                    filename:         r.filename,
                    content_type:     r.content_type,
                    size:             r.size,
                    sha256:           r.sha256,
                    uploaded_at:      r.uploaded_at,
                    uploaded_by:      r.uploaded_by,
                    uploaded_by_name: None,
                })
                .collect()
        }
        None => {
            let rows = sakka_db::media::list_with_usernames(&state.pool, limit, offset).await?;
            rows.into_iter()
                .map(|r| AdminMediaEntry {
                    url: format!("{}/{}", base_url, r.row.filename),
                    filename:         r.row.filename,
                    content_type:     r.row.content_type,
                    size:             r.row.size,
                    sha256:           r.row.sha256,
                    uploaded_at:      r.row.uploaded_at,
                    uploaded_by:      r.row.uploaded_by,
                    uploaded_by_name: r.uploaded_by_name,
                })
                .collect()
        }
    };

    // Apply space filter if requested
    let entries = if let Some(ref space) = query.space {
        let prefix = format!("{}/", space);
        if space == "shared" {
            // "shared" = files without any space prefix (root-level, non-system)
            entries.into_iter()
                .filter(|e| !e.filename.contains('/'))
                .collect()
        } else {
            entries.into_iter()
                .filter(|e| e.filename.starts_with(&prefix))
                .collect()
        }
    } else {
        entries
    };

    Ok(Json(entries))
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let mut uploaded = Vec::new();
    let mut space_prefix: Option<String> = None;

    while let Some(field) = multipart.next_field().await? {
        // Check for the optional "space" text field
        if field.name() == Some("space") {
            let value = field.text().await.unwrap_or_default();
            if !value.is_empty() {
                // Validate the space slug
                if !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    || value.starts_with('_')
                    || value.contains("..")
                {
                    return Err(ApiError::bad_request(format!("Invalid space slug: '{}'", value)));
                }
                space_prefix = Some(value);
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

        // SVG files need XSS sanitization — reject if they contain dangerous content
        if file_name.to_lowercase().ends_with(".svg") {
            validate_svg_safe(&data, &file_name)?;
        }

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

        let entry = state
            .media_backend
            .upload(&scoped_name, &data, &content_type)
            .await?;

        // Record in the media DB so ownership and metadata are queryable.
        let now = chrono::Utc::now().timestamp();
        if let Err(e) = sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     scoped_name.clone(),
            content_type: content_type.clone(),
            size,
            sha256,
            uploaded_at:  now,
            uploaded_by:  if auth_user.id != 0 { Some(auth_user.id) } else { None },
        }).await {
            eprintln!("DB media upsert failed: {}", e);
        }

        let _ = sakka_db::audit::log(
            &state.pool, Some(auth_user.id).filter(|&id| id != 0),
            sakka_db::audit::actions::MEDIA_UPLOAD,
            Some("media"), Some(&scoped_name), None, None,
        ).await;

        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // RBAC: admin or editor can delete anything; authors can only delete their
    // own uploads. Files not in the DB (legacy) have uploaded_by = None, which
    // require_owner_or_editor treats as admin/editor-only.
    let uploaded_by = sakka_db::media::find(&state.pool, &filename)
        .await?
        .and_then(|row| row.uploaded_by);
    require_owner_or_editor(&auth_user, uploaded_by)?;

    state.media_backend.delete(&filename).await?;

    if let Err(e) = sakka_db::media::delete(&state.pool, &filename).await {
        eprintln!("DB media delete failed: {}", e);
    }

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::MEDIA_DELETE,
        Some("media"), Some(&filename), None, None,
    ).await;

    Ok(Json(serde_json::json!({ "deleted": filename })))
}

/// `POST /api/admin/media/bulk-delete`
///
/// Deletes multiple media files at once. Requires admin role.
/// Returns the list of successfully deleted filenames and any failures.
pub async fn bulk_delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<BulkDeleteRequest>,
) -> Result<Json<BulkDeleteResponse>, ApiError> {
    require_admin(&auth_user)?;

    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > 100 {
        return Err(ApiError::bad_request("Cannot delete more than 100 files at once".to_string()));
    }

    let mut deleted = Vec::new();
    let mut failed = Vec::new();

    for filename in &body.filenames {
        match state.media_backend.delete(filename).await {
            Ok(_) => {
                if let Err(e) = sakka_db::media::delete(&state.pool, filename).await {
                    eprintln!("DB media delete failed for {}: {}", filename, e);
                }
                let _ = sakka_db::audit::log(
                    &state.pool, Some(auth_user.id).filter(|&id| id != 0),
                    sakka_db::audit::actions::MEDIA_DELETE,
                    Some("media"), Some(filename), None, None,
                ).await;
                deleted.push(filename.clone());
            }
            Err(e) => {
                failed.push(BulkDeleteFailure {
                    filename: filename.clone(),
                    error: e.to_string(),
                });
            }
        }
    }

    Ok(Json(BulkDeleteResponse { deleted, failed }))
}

/// `POST /api/admin/media/download-zip`
///
/// Creates a ZIP archive of the requested files and returns it as a download.
/// Requires admin role. Maximum 100 files per request.
pub async fn download_zip(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<BulkDownloadRequest>,
) -> Result<impl IntoResponse, ApiError> {
    require_admin(&auth_user)?;

    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > 100 {
        return Err(ApiError::bad_request("Cannot download more than 100 files at once".to_string()));
    }

    let buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);

    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    for filename in &body.filenames {
        let data = state.media_backend.get(filename).await.map_err(|e| {
            ApiError::bad_request(format!("Failed to read '{}': {}", filename, e))
        })?;

        // Use just the filename (strip _meta/ path for cleaner archive)
        let archive_name = filename.rsplit('/').next().unwrap_or(filename);
        zip.start_file(archive_name, options).map_err(|e| {
            ApiError::internal(format!("ZIP error: {}", e))
        })?;
        zip.write_all(&data).map_err(|e| {
            ApiError::internal(format!("ZIP write error: {}", e))
        })?;
    }

    let cursor = zip.finish().map_err(|e| {
        ApiError::internal(format!("ZIP finalize error: {}", e))
    })?;
    let bytes = cursor.into_inner();

    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/zip"),
            (axum::http::header::CONTENT_DISPOSITION, "attachment; filename=\"media.zip\""),
        ],
        bytes,
    ))
}

#[derive(Deserialize)]
pub struct BulkDownloadRequest {
    pub filenames: Vec<String>,
}

#[derive(Deserialize)]
pub struct BulkDeleteRequest {
    pub filenames: Vec<String>,
}

#[derive(Serialize)]
pub struct BulkDeleteResponse {
    pub deleted: Vec<String>,
    pub failed: Vec<BulkDeleteFailure>,
}

#[derive(Serialize)]
pub struct BulkDeleteFailure {
    pub filename: String,
    pub error: String,
}

#[derive(Deserialize)]
pub struct MoveMediaRequest {
    pub from: String,
    pub to: String,
}

#[derive(Serialize)]
pub struct MoveMediaResponse {
    pub entry: MediaEntry,
}

/// Update all content references when a media file is moved/renamed.
///
/// Scans the content directory for references to `old_name` and replaces them
/// with `new_name` in:
/// - `_space.toml` cover fields
/// - `_category.toml` icon fields
/// - `.typ` post files (frontmatter cover + inline Typst helper references)
///
/// This is best-effort: failures on individual files are logged but don't
/// prevent the move from succeeding.
fn update_media_references(project_dir: &StdPath, old_name: &str, new_name: &str) {
    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return;
    }

    let old_quoted = format!("\"{}\"", old_name);
    let new_quoted = format!("\"{}\"", new_name);

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };

        match filename {
            "_space.toml" => {
                if let Ok(content) = std::fs::read_to_string(path) {
                    if content.contains(&old_quoted) {
                        let updated = content.replace(&old_quoted, &new_quoted);
                        if let Err(e) = std::fs::write(path, &updated) {
                            tracing::warn!("Failed to update {}: {}", path.display(), e);
                        }
                    }
                }
            }
            "_category.toml" => {
                if let Ok(content) = std::fs::read_to_string(path) {
                    if content.contains(&old_quoted) {
                        let updated = content.replace(&old_quoted, &new_quoted);
                        if let Err(e) = std::fs::write(path, &updated) {
                            tracing::warn!("Failed to update {}: {}", path.display(), e);
                        }
                    }
                }
            }
            _ if filename.ends_with(".typ") => {
                if let Ok(content) = std::fs::read_to_string(path) {
                    if content.contains(&old_quoted) {
                        let updated = content.replace(&old_quoted, &new_quoted);
                        if let Err(e) = std::fs::write(path, &updated) {
                            tracing::warn!("Failed to update {}: {}", path.display(), e);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Batch version of [`update_media_references`] — applies multiple renames in a
/// single walk of the content directory.
fn bulk_update_media_references(project_dir: &StdPath, renames: &[BulkMoveEntry]) {
    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return;
    }

    // Build the list of (old_quoted, new_quoted) pairs, skipping no-ops
    let pairs: Vec<(String, String)> = renames
        .iter()
        .filter(|m| m.from != m.to)
        .map(|m| (format!("\"{}\"", m.from), format!("\"{}\"", m.to)))
        .collect();
    if pairs.is_empty() {
        return;
    }

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };

        let dominated = matches!(filename, "_space.toml" | "_category.toml")
            || filename.ends_with(".typ");
        if !dominated {
            continue;
        }

        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let mut updated = content.clone();
        let mut changed = false;
        for (old_q, new_q) in &pairs {
            if updated.contains(old_q.as_str()) {
                updated = updated.replace(old_q.as_str(), new_q.as_str());
                changed = true;
            }
        }
        if changed {
            if let Err(e) = std::fs::write(path, &updated) {
                tracing::warn!("Failed to update {}: {}", path.display(), e);
            }
        }
    }
}

/// `POST /api/admin/media/move`
///
/// Renames/moves a media file. Used for organizing files into space directories.
/// Requires admin role. Updates both the storage backend and the DB index.
pub async fn move_file(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<MoveMediaRequest>,
) -> Result<Json<MoveMediaResponse>, ApiError> {
    require_admin(&auth_user)?;

    if body.from == body.to {
        return Err(ApiError::bad_request("Source and destination are the same".to_string()));
    }

    let entry = state.media_backend.rename(&body.from, &body.to).await?;

    // Update the DB: delete old row, insert new one with same metadata
    if let Some(old_row) = sakka_db::media::find(&state.pool, &body.from).await? {
        sakka_db::media::delete(&state.pool, &body.from).await?;
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     body.to.clone(),
            content_type: old_row.content_type,
            size:         old_row.size,
            sha256:       old_row.sha256,
            uploaded_at:  old_row.uploaded_at,
            uploaded_by:  old_row.uploaded_by,
        }).await?;
    }

    // Update references in content files (covers, inline helpers, etc.)
    // Runs in spawn_blocking because it walks the entire content tree.
    let proj = state.project_dir.clone();
    let from = body.from.clone();
    let to = body.to.clone();
    tokio::task::spawn_blocking(move || update_media_references(&proj, &from, &to))
        .await
        .ok();

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::MEDIA_DELETE, // reuse closest action
        Some("media"), Some(&body.to),
        Some(&format!("moved from {}", body.from)), None,
    ).await;

    Ok(Json(MoveMediaResponse { entry }))
}

/// `POST /api/admin/media/bulk-move`
///
/// Moves multiple files to a target space prefix. Requires admin role.
pub async fn bulk_move(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<BulkMoveRequest>,
) -> Result<Json<BulkMoveResponse>, ApiError> {
    require_admin(&auth_user)?;

    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > 100 {
        return Err(ApiError::bad_request("Cannot move more than 100 files at once".to_string()));
    }

    // Validate target space
    if !body.target_space.is_empty()
        && (body.target_space.starts_with('_')
            || !body.target_space.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    {
        return Err(ApiError::bad_request(format!("Invalid target space: '{}'", body.target_space)));
    }

    let mut moved = Vec::new();
    let mut failed = Vec::new();

    for filename in &body.filenames {
        // Extract just the base filename (strip any existing space prefix)
        let base_name = filename.rsplit('/').next().unwrap_or(filename);
        let new_name = if body.target_space.is_empty() {
            // Moving to root (shared)
            base_name.to_string()
        } else {
            format!("{}/{}", body.target_space, base_name)
        };

        if new_name == *filename {
            // Already in the right place
            moved.push(BulkMoveEntry { from: filename.clone(), to: new_name });
            continue;
        }

        match state.media_backend.rename(filename, &new_name).await {
            Ok(_entry) => {
                // Update DB
                if let Ok(Some(old_row)) = sakka_db::media::find(&state.pool, filename).await {
                    if let Err(e) = sakka_db::media::delete(&state.pool, filename).await {
                        eprintln!("DB delete failed during bulk move for {}: {}", filename, e);
                    }
                    if let Err(e) = sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
                        filename:     new_name.clone(),
                        content_type: old_row.content_type,
                        size:         old_row.size,
                        sha256:       old_row.sha256,
                        uploaded_at:  old_row.uploaded_at,
                        uploaded_by:  old_row.uploaded_by,
                    }).await {
                        eprintln!("DB upsert failed during bulk move for {}: {}", new_name, e);
                    }
                }
                moved.push(BulkMoveEntry { from: filename.clone(), to: new_name });
            }
            Err(e) => {
                failed.push(BulkDeleteFailure {
                    filename: filename.clone(),
                    error: e.to_string(),
                });
            }
        }
    }

    // Update content references for all successfully moved files in one pass
    if !moved.iter().all(|m| m.from == m.to) {
        let proj = state.project_dir.clone();
        let moved_clone = moved.clone();
        tokio::task::spawn_blocking(move || bulk_update_media_references(&proj, &moved_clone))
            .await
            .ok();
    }

    Ok(Json(BulkMoveResponse { moved, failed }))
}

#[derive(Deserialize)]
pub struct BulkMoveRequest {
    pub filenames: Vec<String>,
    pub target_space: String,
}

#[derive(Serialize)]
pub struct BulkMoveResponse {
    pub moved: Vec<BulkMoveEntry>,
    pub failed: Vec<BulkDeleteFailure>,
}

#[derive(Serialize, Clone)]
pub struct BulkMoveEntry {
    pub from: String,
    pub to: String,
}

#[derive(Serialize)]
pub struct MediaUsageEntry {
    pub space:    String,
    pub category: String,
    pub slug:     String,
    pub title:    String,
}

/// `GET /api/media/{filename}/usage`
///
/// Scans all `.typ` content files for references to the given filename.
/// Returns a list of posts that contain the quoted filename string, which
/// catches all Typst helpers (`#media`, `#web-img`, `#carousel`, `#compare`).
pub async fn usage(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<Vec<MediaUsageEntry>>, ApiError> {
    require_admin(&auth_user)?;

    let content_dir = state.project_dir.join("content");
    if !content_dir.exists() {
        return Ok(Json(vec![]));
    }

    let needle = format!("\"{}\"", filename);

    let results = tokio::task::spawn_blocking(move || {
        let mut results = Vec::new();
        for entry in walkdir::WalkDir::new(&content_dir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("typ") {
                continue;
            }

            let content = match std::fs::read_to_string(path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            if !content.contains(&needle) {
                continue;
            }

            let rel = match path.strip_prefix(&content_dir) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let components: Vec<_> = rel.components().collect();
            if components.len() != 3 {
                continue;
            }

            let space = components[0].as_os_str().to_string_lossy().to_string();
            let category = components[1].as_os_str().to_string_lossy().to_string();
            let slug = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();

            let title = content
                .lines()
                .find(|l| l.starts_with("// title:"))
                .map(|l| l.trim_start_matches("// title:").trim().to_string())
                .unwrap_or_else(|| slug.clone());

            results.push(MediaUsageEntry { space, category, slug, title });
        }
        results
    })
    .await
    .map_err(|e| ApiError::internal(format!("usage scan failed: {}", e)))?;

    Ok(Json(results))
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Extension validation ---

    #[test]
    fn allowed_extensions_accepted() {
        let allowed = &[
            "photo.jpg", "photo.jpeg", "photo.png", "photo.gif",
            "photo.webp", "icon.svg", "icon.ico", "photo.avif",
            "doc.pdf", "song.mp3", "song.ogg", "song.wav",
            "video.mp4", "video.webm", "font.woff2", "font.ttf",
            "archive.zip", "archive.tar", "archive.gz",
        ];
        for name in allowed {
            assert!(has_allowed_extension(name), "'{}' should be allowed", name);
        }
    }

    #[test]
    fn disallowed_extensions_rejected() {
        let disallowed = &[
            "script.exe", "script.sh", "script.bat", "script.cmd",
            "script.js", "script.py", "page.html", "style.css",
            "config.toml", "data.json", "readme.md", "file.dll",
            "program.msi", "script.ps1", "binary.so",
        ];
        for name in disallowed {
            assert!(!has_allowed_extension(name), "'{}' should be rejected", name);
        }
    }

    #[test]
    fn case_insensitive_extension() {
        assert!(has_allowed_extension("PHOTO.JPG"));
        assert!(has_allowed_extension("Photo.Png"));
        assert!(has_allowed_extension("VIDEO.MP4"));
        assert!(!has_allowed_extension("SCRIPT.EXE"));
    }

    #[test]
    fn no_extension_rejected() {
        assert!(!has_allowed_extension("noextension"));
        assert!(!has_allowed_extension(""));
        assert!(!has_allowed_extension("."));
    }

    // --- Magic byte validation ---

    #[test]
    fn valid_png_magic_bytes() {
        let data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        assert!(validate_magic_bytes(data, "test.png").is_ok());
    }

    #[test]
    fn invalid_png_magic_bytes() {
        let data = b"MZ\x90\x00"; // PE executable header
        assert!(validate_magic_bytes(data, "fake.png").is_err());
    }

    #[test]
    fn valid_jpeg_magic_bytes() {
        let data = b"\xff\xd8\xff\xe0\x00\x10JFIF";
        assert!(validate_magic_bytes(data, "photo.jpg").is_ok());
    }

    #[test]
    fn exe_disguised_as_jpeg() {
        let data = b"MZ\x90\x00\x03\x00\x00\x00"; // PE header
        assert!(validate_magic_bytes(data, "totally-not-malware.jpg").is_err());
    }

    #[test]
    fn valid_gif_magic_bytes() {
        let data = b"GIF89a\x01\x00\x01\x00";
        assert!(validate_magic_bytes(data, "anim.gif").is_ok());
    }

    #[test]
    fn valid_pdf_magic_bytes() {
        let data = b"%PDF-1.4\n";
        assert!(validate_magic_bytes(data, "doc.pdf").is_ok());
    }

    #[test]
    fn empty_file_rejected() {
        let data: &[u8] = b"";
        let result = validate_magic_bytes(data, "empty.png");
        assert!(result.is_err());
    }

    #[test]
    fn svg_skips_magic_validation() {
        // SVG is text/XML — no standard magic bytes, validation is skipped
        let data = b"<svg xmlns='http://www.w3.org/2000/svg'></svg>";
        assert!(validate_magic_bytes(data, "icon.svg").is_ok());

        // Even garbage data passes for SVG (validation is skipped)
        let data = b"definitely not svg";
        assert!(validate_magic_bytes(data, "icon.svg").is_ok());
    }

    #[test]
    fn valid_mp4_ftyp() {
        // MP4 files have "ftyp" at bytes 4-7
        let data = b"\x00\x00\x00\x1cftypisom\x00\x00\x02\x00";
        assert!(validate_magic_bytes(data, "video.mp4").is_ok());
    }

    #[test]
    fn mp4_wrong_magic() {
        let data = b"\x00\x00\x00\x1cXXXXisom";
        assert!(validate_magic_bytes(data, "video.mp4").is_err());
    }

    // --- Path traversal (validate_slug from parent mod) ---

    #[test]
    fn path_traversal_rejected() {
        use super::super::validate_slug;

        assert!(validate_slug("..").is_err(), ".. should be rejected");
        assert!(validate_slug(".").is_err(), ". should be rejected");
        assert!(validate_slug("../etc/passwd").is_err());
        assert!(validate_slug("..\\windows\\system32").is_err());
        assert!(validate_slug("foo/bar").is_err(), "slash should be rejected");
        assert!(validate_slug("foo\\bar").is_err(), "backslash should be rejected");
        assert!(validate_slug("").is_err(), "empty slug should be rejected");
        assert!(validate_slug("foo\0bar").is_err(), "null byte should be rejected");
    }

    #[test]
    fn valid_slugs_accepted() {
        use super::super::validate_slug;

        assert!(validate_slug("hello-world").is_ok());
        assert!(validate_slug("post-123").is_ok());
        assert!(validate_slug("a").is_ok());
        assert!(validate_slug("my_post").is_ok());
    }

    // --- Usage scanning (filesystem-based) ---

    /// Helper: create a .typ file inside content/<space>/<category>/<slug>.typ
    fn write_typ(content_dir: &std::path::Path, space: &str, cat: &str, slug: &str, body: &str) {
        let dir = content_dir.join(space).join(cat);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{slug}.typ")), body).unwrap();
    }

    /// Scan a temp content dir for references to `needle`.
    fn scan_usage(content_dir: &std::path::Path, filename: &str) -> Vec<MediaUsageEntry> {
        let needle = format!("\"{}\"", filename);
        let mut results = Vec::new();

        for entry in walkdir::WalkDir::new(content_dir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("typ") {
                continue;
            }
            let content = std::fs::read_to_string(path).unwrap();
            if !content.contains(&needle) { continue; }

            let rel = path.strip_prefix(content_dir).unwrap();
            let components: Vec<_> = rel.components().collect();
            if components.len() != 3 { continue; }

            let space = components[0].as_os_str().to_string_lossy().to_string();
            let category = components[1].as_os_str().to_string_lossy().to_string();
            let slug = path.file_stem().unwrap().to_string_lossy().to_string();

            let title = content.lines()
                .find(|l| l.starts_with("// title:"))
                .map(|l| l.trim_start_matches("// title:").trim().to_string())
                .unwrap_or_else(|| slug.clone());

            results.push(MediaUsageEntry { space, category, slug, title });
        }
        results
    }

    #[test]
    fn usage_finds_matching_posts() {
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        write_typ(content, "blog", "tutorials", "getting-started",
            "// title: Getting Started Guide\n#media(\"photo.jpg\")");
        write_typ(content, "blog", "general", "about",
            "// title: About Us\nSome text with #web-img(\"photo.jpg\") embedded.");
        write_typ(content, "wiki", "guides", "overview",
            "// title: Overview\nNo reference to the file here.");

        let results = scan_usage(content, "photo.jpg");
        assert_eq!(results.len(), 2);
        assert!(results.iter().any(|r| r.slug == "getting-started" && r.title == "Getting Started Guide"));
        assert!(results.iter().any(|r| r.slug == "about" && r.title == "About Us"));
    }

    #[test]
    fn usage_returns_empty_when_no_matches() {
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        write_typ(content, "blog", "posts", "hello",
            "// title: Hello World\nNo media here.");

        let results = scan_usage(content, "nonexistent.png");
        assert!(results.is_empty());
    }

    #[test]
    fn usage_title_falls_back_to_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let content = tmp.path();

        write_typ(content, "blog", "posts", "untitled",
            "No title frontmatter.\n#carousel(\"banner.png\")");

        let results = scan_usage(content, "banner.png");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "untitled");
    }

    // --- Media reference updating on move ---

    /// Helper: write a _space.toml in content/<space>/
    fn write_space_toml(project_dir: &std::path::Path, space: &str, content: &str) {
        let dir = project_dir.join("content").join(space);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_space.toml"), content).unwrap();
    }

    /// Helper: write a _category.toml in content/<space>/<cat>/
    fn write_category_toml(project_dir: &std::path::Path, space: &str, cat: &str, content: &str) {
        let dir = project_dir.join("content").join(space).join(cat);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_category.toml"), content).unwrap();
    }

    /// Helper: write a .typ file under content/<space>/<cat>/<slug>.typ
    fn write_typ_in_project(project_dir: &std::path::Path, space: &str, cat: &str, slug: &str, body: &str) {
        let dir = project_dir.join("content").join(space).join(cat);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{slug}.typ")), body).unwrap();
    }

    #[test]
    fn move_updates_space_cover() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(tmp.path(), "wiki", "name = \"Wiki\"\ncover = \"banner.jpg\"\n");

        update_media_references(tmp.path(), "banner.jpg", "wiki/banner.jpg");

        let result = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
        assert!(result.contains("cover = \"wiki/banner.jpg\""), "cover should be updated: {}", result);
        assert!(!result.contains("\"banner.jpg\""), "old reference should be gone");
    }

    #[test]
    fn move_updates_category_icon() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_category_toml(tmp.path(), "blog", "general",
            "name = \"General\"\nicon = \"_meta/categories/general.svg\"\n");

        update_media_references(tmp.path(), "_meta/categories/general.svg", "_meta/categories/general.png");

        let result = std::fs::read_to_string(
            tmp.path().join("content/blog/general/_category.toml")
        ).unwrap();
        assert!(result.contains("\"_meta/categories/general.png\""));
    }

    #[test]
    fn move_updates_typ_frontmatter_cover() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_typ_in_project(tmp.path(), "blog", "posts", "hello",
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ncover = \"hero.jpg\"\n---\n\nContent here.");

        update_media_references(tmp.path(), "hero.jpg", "blog/hero.jpg");

        let result = std::fs::read_to_string(
            tmp.path().join("content/blog/posts/hello.typ")
        ).unwrap();
        assert!(result.contains("cover = \"blog/hero.jpg\""));
    }

    #[test]
    fn move_updates_inline_typst_helpers() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_typ_in_project(tmp.path(), "blog", "posts", "gallery",
            "---\ntitle = \"Gallery\"\ndate = \"2026-01-01\"\n---\n\n#media(\"photo.jpg\")\n#web-img(\"photo.jpg\")");

        update_media_references(tmp.path(), "photo.jpg", "blog/photo.jpg");

        let result = std::fs::read_to_string(
            tmp.path().join("content/blog/posts/gallery.typ")
        ).unwrap();
        assert!(result.contains("#media(\"blog/photo.jpg\")"));
        assert!(result.contains("#web-img(\"blog/photo.jpg\")"));
        assert!(!result.contains("\"photo.jpg\""));
    }

    #[test]
    fn move_leaves_unrelated_files_unchanged() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(tmp.path(), "wiki", "name = \"Wiki\"\ncover = \"other.jpg\"\n");
        write_typ_in_project(tmp.path(), "wiki", "guides", "intro",
            "---\ntitle = \"Intro\"\ndate = \"2026-01-01\"\n---\n\nNo reference here.");

        update_media_references(tmp.path(), "banner.jpg", "wiki/banner.jpg");

        // Space cover should be untouched
        let space = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
        assert!(space.contains("cover = \"other.jpg\""));

        // Typ file should be untouched
        let post = std::fs::read_to_string(tmp.path().join("content/wiki/guides/intro.typ")).unwrap();
        assert!(post.contains("No reference here."));
    }

    #[test]
    fn bulk_move_updates_multiple_references() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(tmp.path(), "blog", "name = \"Blog\"\ncover = \"hero.jpg\"\n");
        write_typ_in_project(tmp.path(), "blog", "posts", "gallery",
            "---\ntitle = \"Gallery\"\ndate = \"2026-01-01\"\n---\n\n#media(\"photo.png\")");

        let renames = vec![
            BulkMoveEntry { from: "hero.jpg".into(), to: "blog/hero.jpg".into() },
            BulkMoveEntry { from: "photo.png".into(), to: "blog/photo.png".into() },
        ];
        bulk_update_media_references(tmp.path(), &renames);

        let space = std::fs::read_to_string(tmp.path().join("content/blog/_space.toml")).unwrap();
        assert!(space.contains("cover = \"blog/hero.jpg\""));

        let post = std::fs::read_to_string(tmp.path().join("content/blog/posts/gallery.typ")).unwrap();
        assert!(post.contains("#media(\"blog/photo.png\")"));
    }

    #[test]
    fn bulk_move_skips_no_ops() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(tmp.path(), "wiki", "name = \"Wiki\"\ncover = \"banner.jpg\"\n");

        let renames = vec![
            BulkMoveEntry { from: "banner.jpg".into(), to: "banner.jpg".into() }, // no-op
        ];
        bulk_update_media_references(tmp.path(), &renames);

        let space = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
        assert!(space.contains("cover = \"banner.jpg\""), "no-op should leave file unchanged");
    }

    // --- SVG safety validation ---

    #[test]
    fn svg_clean_accepted() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><rect fill='red'/></svg>";
        assert!(validate_svg_safe(svg, "icon.svg").is_ok());
    }

    #[test]
    fn svg_script_rejected() {
        let svg = b"<svg><script>alert('xss')</script></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_onload_rejected() {
        let svg = b"<svg onload=\"alert('xss')\"></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_onerror_rejected() {
        let svg = b"<svg><image onerror=\"alert(1)\"/></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_foreignobject_rejected() {
        let svg = b"<svg><foreignObject><body>html here</body></foreignObject></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_javascript_url_rejected() {
        let svg = b"<svg><a href=\"javascript:alert(1)\"><rect/></a></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_external_use_rejected() {
        let svg = b"<svg><use href=\"https://evil.com/payload.svg#icon\"/></svg>";
        assert!(validate_svg_safe(svg, "evil.svg").is_err());
    }

    #[test]
    fn svg_invalid_utf8_rejected() {
        let svg = b"\xff\xfe<svg></svg>";
        assert!(validate_svg_safe(svg, "bad.svg").is_err());
    }

    // --- Filename sanitization ---

    #[test]
    fn sanitize_strips_path_components() {
        // Path traversal components are stripped — only the basename is kept
        assert_eq!(sanitize_filename("../../etc/passwd").unwrap(), "passwd");
        assert_eq!(sanitize_filename("photo.jpg").unwrap(), "photo.jpg");
    }

    #[test]
    fn sanitize_strips_directory_prefix() {
        assert_eq!(sanitize_filename("C:\\Users\\admin\\photo.jpg").unwrap(), "photo.jpg");
        assert_eq!(sanitize_filename("/tmp/uploads/photo.jpg").unwrap(), "photo.jpg");
    }

    #[test]
    fn sanitize_rejects_empty() {
        assert!(sanitize_filename("").is_err());
    }

    #[test]
    fn sanitize_rejects_dot_prefix() {
        assert!(sanitize_filename(".htaccess").is_err());
        assert!(sanitize_filename(".env").is_err());
    }

    #[test]
    fn sanitize_rejects_null_bytes() {
        assert!(sanitize_filename("file\0.jpg").is_err());
    }

    #[test]
    fn sanitize_rejects_control_chars() {
        assert!(sanitize_filename("file\x01.jpg").is_err());
    }

    #[test]
    fn sanitize_rejects_long_names() {
        let long = "a".repeat(256) + ".jpg";
        assert!(sanitize_filename(&long).is_err());
    }

    #[test]
    fn sanitize_accepts_normal_names() {
        assert_eq!(sanitize_filename("my-photo_2024.jpg").unwrap(), "my-photo_2024.jpg");
        assert_eq!(sanitize_filename("日本語.png").unwrap(), "日本語.png");
    }
}
