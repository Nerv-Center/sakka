use std::path::Path as StdPath;
use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::http::HeaderMap;
use axum::{Extension, Json};
use serde::Serialize;

use crate::api::auth::AuthUser;
use crate::api::responses::DeletedName;
use crate::serve::AppState;

use super::super::{ApiError, validate_slug};

// ── Types ────────────────────────────────────────────────────────────────

/// Allowed font extensions (WOFF2 only — smallest format, no server-side parsing needed).
const FONT_EXTENSIONS: &[&str] = &["woff2"];

/// Maximum font file size: 10 MB
const MAX_FONT_SIZE: usize = 10 * 1024 * 1024;

use crate::font_metadata::font_meta_from_filename;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct FontFile {
    pub filename: String,
    pub format: String,
    pub weight: String,
    pub style: String,
    pub size: u64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct FontFamily {
    pub family: String,
    pub files: Vec<FontFile>,
}

// ── Scanning ─────────────────────────────────────────────────────────────

/// Scan a theme's `static/fonts/` directory and return grouped font families.
pub fn scan_theme_fonts(theme_dir: &StdPath) -> Vec<FontFamily> {
    let fonts_dir = theme_dir.join("static").join("fonts");
    if !fonts_dir.exists() {
        return Vec::new();
    }

    let mut families: std::collections::HashMap<String, Vec<FontFile>> =
        std::collections::HashMap::new();

    if let Ok(entries) = std::fs::read_dir(&fonts_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let filename = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
            if !FONT_EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }

            let meta = font_meta_from_filename(&filename);
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);

            families
                .entry(meta.family.clone())
                .or_default()
                .push(FontFile {
                    filename,
                    format: meta.format,
                    weight: meta.weight,
                    style: meta.style,
                    size,
                });
        }
    }

    let mut result: Vec<FontFamily> = families
        .into_iter()
        .map(|(family, mut files)| {
            files.sort_by(|a, b| a.filename.cmp(&b.filename));
            FontFamily { family, files }
        })
        .collect();
    result.sort_by(|a, b| a.family.cmp(&b.family));
    result
}

// ── Validation ───────────────────────────────────────────────────────────

/// Validate WOFF2 file structure.
///
/// Checks the 48-byte header per the WOFF2 spec without parsing any font
/// table data (where exploits typically live). This catches corrupt,
/// truncated, and tampered files at upload time.
fn validate_woff2(data: &[u8]) -> Result<(), &'static str> {
    if data.len() < 48 {
        return Err("File too small to be a valid WOFF2 font");
    }

    if &data[0..4] != b"wOF2" {
        return Err("Invalid WOFF2 signature");
    }

    let flavor = &data[4..8];
    if flavor != b"\x00\x01\x00\x00" && flavor != b"OTTO" {
        return Err("Invalid WOFF2 flavor (expected TrueType or CFF)");
    }

    let declared_len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if declared_len != data.len() {
        return Err("WOFF2 declared length does not match file size");
    }

    let num_tables = u16::from_be_bytes([data[12], data[13]]);
    if num_tables == 0 || num_tables > 100 {
        return Err("WOFF2 table count out of range (expected 1–100)");
    }

    if data[14] != 0 || data[15] != 0 {
        return Err("WOFF2 reserved field is non-zero");
    }

    let compressed_size = u32::from_be_bytes([data[20], data[21], data[22], data[23]]) as usize;
    if compressed_size > data.len() {
        return Err("WOFF2 compressed size exceeds file length");
    }

    Ok(())
}

// ── Handlers ─────────────────────────────────────────────────────────────

pub async fn list_fonts(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<Vec<FontFamily>>, ApiError> {
    validate_slug(&name)?;
    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", name)));
    }

    Ok(Json(
        tokio::task::spawn_blocking(move || scan_theme_fonts(&theme_dir)).await?,
    ))
}

pub async fn upload_font(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(name): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<Vec<FontFamily>>, ApiError> {
    validate_slug(&name)?;

    if name == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ApiError::forbidden("The built-in theme is read-only"));
    }

    let theme_dir = state.project_dir.join("themes").join(&name);
    // The route limits the complete multipart body to 15 MB. Read and
    // validate it before acquiring authority, then write every file while
    // that authority remains current.
    let mut pending = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("Multipart error: {}", e)))?
    {
        let filename = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
        if !FONT_EXTENSIONS.contains(&ext.as_str()) {
            return Err(ApiError::bad_request(format!(
                "Unsupported font format: .{}. Allowed: {}",
                ext,
                FONT_EXTENSIONS.join(", ")
            )));
        }

        let safe_name = filename
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
            .collect::<String>();
        if safe_name.is_empty() || safe_name.starts_with('.') {
            return Err(ApiError::bad_request("Invalid filename"));
        }

        let data = field
            .bytes()
            .await
            .map_err(|e| ApiError::bad_request(format!("Failed to read file: {}", e)))?;

        if data.len() > MAX_FONT_SIZE {
            return Err(ApiError::bad_request(format!(
                "Font file too large ({}). Maximum: {} MB",
                safe_name,
                MAX_FONT_SIZE / 1024 / 1024
            )));
        }

        if data.is_empty() {
            return Err(ApiError::bad_request("Empty font file"));
        }

        if let Err(reason) = validate_woff2(&data) {
            return Err(ApiError::bad_request(format!(
                "File '{}': {}",
                safe_name, reason
            )));
        }

        pending.push((safe_name, data));
    }

    if pending.is_empty() {
        return Err(ApiError::bad_request("No font files in upload"));
    }

    crate::api::mutation::run(state.clone(), move |operation| async move {
        if !theme_dir.exists() {
            return Err(ApiError::not_found(format!("Theme '{}' not found", name)));
        }
        let mut writer = super::super::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;
        let fonts_dir = theme_dir.join("static").join("fonts");
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        let mut uploaded = Vec::with_capacity(pending.len());
        for (safe_name, data) in pending {
            operation.write(&fonts_dir.join(&safe_name), &data).await?;
            uploaded.push(safe_name);
        }
        operation.finish(writer.commit().await).await?;

        let msg = if uploaded.len() == 1 {
            format!("Add font {} to theme {}", uploaded[0], name)
        } else {
            format!("Add {} fonts to theme {}", uploaded.len(), name)
        };
        state.commit_queue.commit(msg).await;

        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "font-response-capture",
            &state.project_dir.to_string_lossy(),
        )
        .await;

        let sources =
            crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;

        Ok(Json(
            tokio::task::spawn_blocking(move || {
                let _sources = sources;
                scan_theme_fonts(&theme_dir)
            })
            .await?,
        ))
    })
    .await
}

pub async fn delete_font(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((name, filename)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "font-delete-admission",
            &state.project_dir.to_string_lossy(),
        )
        .await;
        validate_slug(&name)?;

        if name == sakka_db::theme_assignments::BUILTIN_THEME {
            return Err(ApiError::forbidden("The built-in theme is read-only"));
        }

        if filename.contains('/')
            || filename.contains('\\')
            || filename.contains("..")
            || filename.contains('\0')
        {
            return Err(ApiError::bad_request("Invalid filename"));
        }

        let theme_dir = state.project_dir.join("themes").join(&name);
        let font_path = theme_dir.join("static").join("fonts").join(&filename);

        if !font_path.exists() {
            return Err(ApiError::not_found(format!(
                "Font '{}' not found",
                filename
            )));
        }

        let mut authority = super::super::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;
        operation
            .enlist(authority.record_filesystem_mutation(operation.id()).await?)
            .await?;
        operation.remove(&font_path).await?;
        operation.finish(authority.commit().await).await?;

        state
            .commit_queue
            .commit(format!("Remove font {} from theme {}", filename, name))
            .await;

        Ok(Json(DeletedName { deleted: filename }))
    })
    .await
}

// ── Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal valid WOFF2 header for testing.
    fn make_woff2_header(
        len: u32,
        flavor: &[u8; 4],
        num_tables: u16,
        reserved: u16,
        compressed_size: u32,
    ) -> Vec<u8> {
        let mut h = Vec::with_capacity(48);
        h.extend_from_slice(b"wOF2");
        h.extend_from_slice(flavor);
        h.extend_from_slice(&len.to_be_bytes());
        h.extend_from_slice(&num_tables.to_be_bytes());
        h.extend_from_slice(&reserved.to_be_bytes());
        h.extend_from_slice(&0u32.to_be_bytes());
        h.extend_from_slice(&compressed_size.to_be_bytes());
        h.resize(48, 0);
        h.resize(len as usize, 0);
        h
    }

    #[test]
    fn test_woff2_valid() {
        let data = make_woff2_header(48, b"\x00\x01\x00\x00", 10, 0, 20);
        assert!(validate_woff2(&data).is_ok());
    }

    #[test]
    fn test_woff2_valid_cff() {
        let data = make_woff2_header(48, b"OTTO", 5, 0, 10);
        assert!(validate_woff2(&data).is_ok());
    }

    #[test]
    fn test_woff2_too_small() {
        assert!(validate_woff2(&[0u8; 20]).is_err());
    }

    #[test]
    fn test_woff2_bad_signature() {
        let mut data = make_woff2_header(48, b"\x00\x01\x00\x00", 10, 0, 20);
        data[0] = b'X';
        assert!(validate_woff2(&data).is_err());
    }

    #[test]
    fn test_woff2_bad_flavor() {
        let data = make_woff2_header(48, b"BAAD", 10, 0, 20);
        assert!(validate_woff2(&data).is_err());
    }

    #[test]
    fn test_woff2_length_mismatch() {
        let mut data = make_woff2_header(48, b"\x00\x01\x00\x00", 10, 0, 20);
        data.resize(64, 0);
        assert!(validate_woff2(&data).is_err());
    }

    #[test]
    fn test_woff2_zero_tables() {
        let data = make_woff2_header(48, b"\x00\x01\x00\x00", 0, 0, 20);
        assert!(validate_woff2(&data).is_err());
    }

    #[test]
    fn test_woff2_too_many_tables() {
        let data = make_woff2_header(48, b"\x00\x01\x00\x00", 200, 0, 20);
        assert!(validate_woff2(&data).is_err());
    }

    #[test]
    fn test_woff2_nonzero_reserved() {
        let data = make_woff2_header(48, b"\x00\x01\x00\x00", 10, 1, 20);
        assert!(validate_woff2(&data).is_err());
    }

    #[test]
    fn test_woff2_compressed_exceeds_length() {
        let data = make_woff2_header(48, b"\x00\x01\x00\x00", 10, 0, 9999);
        assert!(validate_woff2(&data).is_err());
    }
}
