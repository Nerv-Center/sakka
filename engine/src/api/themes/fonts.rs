use std::path::Path as StdPath;
use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::Extension;
use axum::Json;
use serde::Serialize;

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::super::{require_admin, validate_slug, ApiError};

// ── Types ────────────────────────────────────────────────────────────────

/// Allowed font extensions (WOFF2 only — smallest format, no server-side parsing needed).
const FONT_EXTENSIONS: &[&str] = &["woff2"];

/// Maximum font file size: 10 MB
const MAX_FONT_SIZE: usize = 10 * 1024 * 1024;

/// Font format for CSS `format()` hint.
fn css_format(ext: &str) -> &'static str {
    match ext {
        "woff2" => "woff2",
        _ => "woff2",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FontMeta {
    pub family: String,
    pub weight: String,
    pub style: String,
    pub format: String,
}

#[derive(Debug, Serialize)]
pub struct FontFile {
    pub filename: String,
    pub format: String,
    pub weight: String,
    pub style: String,
    pub size: u64,
}

#[derive(Debug, Serialize)]
pub struct FontFamily {
    pub family: String,
    pub files: Vec<FontFile>,
}

// ── Metadata extraction ──────────────────────────────────────────────────

/// Known weight/style suffixes stripped from filenames to derive the family name.
const WEIGHT_SUFFIXES: &[(&str, &str)] = &[
    ("ExtraLight", "200"),
    ("UltraLight", "200"),
    ("ExtraBold", "800"),
    ("UltraBold", "800"),
    ("SemiBold", "600"),
    ("DemiBold", "600"),
    ("BoldItalic", "700"),
    ("Bold", "700"),
    ("Light", "300"),
    ("Medium", "500"),
    ("Regular", "400"),
    ("Thin", "100"),
    ("Black", "900"),
    ("Heavy", "900"),
    ("Variable", "100 900"),
    ("VF", "100 900"),
];

/// Extract font metadata from a filename.
///
/// Examples:
/// - `"inter-variable.woff2"` → family "Inter", weight "100 900"
/// - `"Lora-BoldItalic.ttf"` → family "Lora", weight "700", style "italic"
/// - `"SourceSansPro-Regular.otf"` → family "Source Sans Pro", weight "400"
pub fn font_meta_from_filename(filename: &str) -> FontMeta {
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
    let stem = filename.strip_suffix(&format!(".{}", ext)).unwrap_or(filename);

    let (family_raw, suffix) = match stem.rsplit_once('-') {
        Some((fam, suf)) => (fam, suf),
        None => (stem, ""),
    };

    let suffix_lower = suffix.to_lowercase();
    let mut weight = "400".to_string();
    let mut style = "normal".to_string();
    let mut suffix_recognized = false;

    for &(pattern, w) in WEIGHT_SUFFIXES {
        if suffix_lower == pattern.to_lowercase() {
            weight = w.to_string();
            suffix_recognized = true;
            break;
        }
    }

    if suffix_lower.contains("italic") || suffix_lower == "it" {
        style = "italic".to_string();
    }

    let family_stem = if suffix_recognized || suffix.is_empty() {
        family_raw.to_string()
    } else {
        format!("{}-{}", family_raw, suffix)
    };

    let family = humanize_family(&family_stem);

    FontMeta {
        family,
        weight,
        style,
        format: css_format(&ext).to_string(),
    }
}

/// Convert a raw family stem into a human-readable font family name.
///
/// - Splits on hyphens/underscores
/// - Splits CamelCase ("SourceSansPro" → "Source Sans Pro")
/// - Preserves consecutive uppercase runs ("IBMPlexMono" → "IBM Plex Mono")
/// - Title-cases each word
fn humanize_family(stem: &str) -> String {
    let parts: Vec<&str> = stem.split(|c: char| c == '-' || c == '_').collect();
    let mut words = Vec::new();

    for part in parts {
        let chars: Vec<char> = part.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let split = chars[i].is_uppercase()
                && (i + 1 < chars.len() && chars[i + 1].is_lowercase()
                    && chars[i - 1].is_uppercase()
                    || !chars[i - 1].is_uppercase());
            if split {
                let word: String = chars[start..i].iter().collect();
                if !word.is_empty() {
                    words.push(word);
                }
                start = i;
            }
        }
        let last: String = chars[start..].iter().collect();
        if !last.is_empty() {
            words.push(last);
        }
    }

    if words.is_empty() {
        stem.to_string()
    } else {
        words.iter().map(|w| {
            let all_upper = w.len() > 1 && w.chars().all(|c| c.is_uppercase());
            if all_upper { w.clone() } else { title_case(w) }
        }).collect::<Vec<_>>().join(" ")
    }
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => {
            let upper: String = c.to_uppercase().collect();
            upper + &chars.as_str().to_lowercase()
        }
    }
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

            families.entry(meta.family.clone()).or_default().push(FontFile {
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

    Ok(Json(scan_theme_fonts(&theme_dir)))
}

pub async fn upload_font(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(name): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<Vec<FontFamily>>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&name)?;

    if name == "default" {
        return Err(ApiError::forbidden("The default theme is read-only"));
    }

    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", name)));
    }

    let fonts_dir = theme_dir.join("static").join("fonts");
    std::fs::create_dir_all(&fonts_dir)?;

    let mut uploaded = Vec::new();

    while let Some(field) = multipart.next_field().await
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

        let data = field.bytes().await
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

        let dest = fonts_dir.join(&safe_name);
        std::fs::write(&dest, &data)?;
        uploaded.push(safe_name);
    }

    if uploaded.is_empty() {
        return Err(ApiError::bad_request("No font files in upload"));
    }

    let msg = if uploaded.len() == 1 {
        format!("Add font {} to theme {}", uploaded[0], name)
    } else {
        format!("Add {} fonts to theme {}", uploaded.len(), name)
    };
    sakka_git::try_commit_async(state.project_dir.clone(), msg).await;

    Ok(Json(scan_theme_fonts(&theme_dir)))
}

pub async fn delete_font(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((name, filename)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&name)?;

    if name == "default" {
        return Err(ApiError::forbidden("The default theme is read-only"));
    }

    if filename.contains('/') || filename.contains('\\') || filename.contains("..") || filename.contains('\0') {
        return Err(ApiError::bad_request("Invalid filename"));
    }

    let theme_dir = state.project_dir.join("themes").join(&name);
    let font_path = theme_dir.join("static").join("fonts").join(&filename);

    if !font_path.exists() {
        return Err(ApiError::not_found(format!("Font '{}' not found", filename)));
    }

    std::fs::remove_file(&font_path)?;

    sakka_git::try_commit_async(
        state.project_dir.clone(),
        format!("Remove font {} from theme {}", filename, name),
    ).await;

    Ok(Json(serde_json::json!({ "deleted": filename })))
}

// ── Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inter_variable() {
        let m = font_meta_from_filename("inter-variable.woff2");
        assert_eq!(m.family, "Inter");
        assert_eq!(m.weight, "100 900");
        assert_eq!(m.style, "normal");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_lora_bold_italic() {
        let m = font_meta_from_filename("Lora-BoldItalic.woff2");
        assert_eq!(m.family, "Lora");
        assert_eq!(m.weight, "700");
        assert_eq!(m.style, "italic");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_source_sans_pro_regular() {
        let m = font_meta_from_filename("SourceSansPro-Regular.woff2");
        assert_eq!(m.family, "Source Sans Pro");
        assert_eq!(m.weight, "400");
        assert_eq!(m.style, "normal");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_roboto_thin() {
        let m = font_meta_from_filename("Roboto-Thin.woff2");
        assert_eq!(m.family, "Roboto");
        assert_eq!(m.weight, "100");
        assert_eq!(m.style, "normal");
    }

    #[test]
    fn test_simple_name_no_suffix() {
        let m = font_meta_from_filename("Merriweather.woff2");
        assert_eq!(m.family, "Merriweather");
        assert_eq!(m.weight, "400");
        assert_eq!(m.style, "normal");
    }

    #[test]
    fn test_hyphenated_family() {
        let m = font_meta_from_filename("fira-code-VF.woff2");
        assert_eq!(m.family, "Fira Code");
        assert_eq!(m.weight, "100 900");
    }

    #[test]
    fn test_semibold() {
        let m = font_meta_from_filename("OpenSans-SemiBold.woff2");
        assert_eq!(m.family, "Open Sans");
        assert_eq!(m.weight, "600");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_extrabold() {
        let m = font_meta_from_filename("Nunito-ExtraBold.ttf");
        assert_eq!(m.family, "Nunito");
        assert_eq!(m.weight, "800");
    }

    #[test]
    fn test_black_weight() {
        let m = font_meta_from_filename("Montserrat-Black.woff2");
        assert_eq!(m.family, "Montserrat");
        assert_eq!(m.weight, "900");
    }

    #[test]
    fn test_unknown_suffix_kept_in_family() {
        let m = font_meta_from_filename("CustomFont-Display.woff2");
        assert_eq!(m.family, "Custom Font Display");
        assert_eq!(m.weight, "400");
    }

    #[test]
    fn test_css_format() {
        assert_eq!(css_format("woff2"), "woff2");
    }

    #[test]
    fn test_humanize_camel_case() {
        assert_eq!(humanize_family("SourceSansPro"), "Source Sans Pro");
        assert_eq!(humanize_family("inter"), "Inter");
        assert_eq!(humanize_family("IBMPlexMono"), "IBM Plex Mono");
    }

    /// Build a minimal valid WOFF2 header for testing.
    fn make_woff2_header(len: u32, flavor: &[u8; 4], num_tables: u16, reserved: u16, compressed_size: u32) -> Vec<u8> {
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
