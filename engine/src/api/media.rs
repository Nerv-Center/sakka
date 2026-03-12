use std::sync::Arc;

use axum::extract::{Multipart, Path, Query, State};
use axum::Extension;
use axum::Json;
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

    let entries = match query.uploader {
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

    Ok(Json(entries))
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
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

        let sha256 = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();
        let size = data.len() as i64;

        let entry = state
            .media_backend
            .upload(&file_name, &data, &content_type)
            .await?;

        // Record in the media DB so ownership and metadata are queryable.
        let now = chrono::Utc::now().timestamp();
        if let Err(e) = sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     file_name.clone(),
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
            Some("media"), Some(&file_name), None, None,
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

        // Extract space/category/slug from path: content/<space>/<category>/<slug>.typ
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

        // Extract title from the frontmatter comment header.
        let title = content
            .lines()
            .find(|l| l.starts_with("// title:"))
            .map(|l| l.trim_start_matches("// title:").trim().to_string())
            .unwrap_or_else(|| slug.clone());

        results.push(MediaUsageEntry { space, category, slug, title });
    }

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
}
