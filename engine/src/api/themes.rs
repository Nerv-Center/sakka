use std::path::{Path as StdPath, PathBuf};
use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::commands::copy_dir_recursive;
use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::{require_admin, validate_slug, ApiError};

#[derive(Serialize)]
pub struct ThemeInfo {
    slug: String,
    templates: Vec<String>,
}

#[derive(Serialize)]
pub struct ThemeFile {
    path: String,
    kind: String, // "template" or "static"
}

#[derive(Serialize)]
pub struct ThemeFileContent {
    path: String,
    content: String,
}

#[derive(Deserialize)]
pub struct UpdateFilePayload {
    content: String,
}

#[derive(Deserialize)]
pub struct CreateTheme {
    name: String,
    from: Option<String>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ThemeInfo>>, ApiError> {
    let themes_dir = state.project_dir.join("themes");
    let themes = collect_themes(&themes_dir);
    Ok(Json(themes))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateTheme>,
) -> Result<Json<ThemeInfo>, ApiError> {
    require_admin(&auth_user)?;
    let slug = slug::slugify(&payload.name);
    validate_slug(&slug)?;

    let themes_dir = state.project_dir.join("themes");
    let target = themes_dir.join(&slug);

    if target.exists() {
        return Err(ApiError::conflict(format!(
            "Theme '{}' already exists",
            slug
        )));
    }

    let base = payload.from.as_deref().unwrap_or("default");
    validate_slug(base)?;
    let source = themes_dir.join(base);
    if !source.exists() {
        return Err(ApiError::not_found(format!(
            "Base theme '{}' not found",
            base
        )));
    }

    copy_dir_recursive(&source, &target)
        .map_err(|e| ApiError::from(e))?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let slug_audit = slug.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::THEME_CREATE,
            Some("theme"), Some(&slug_audit), None, None,
        ).await;
    });

    let templates = list_templates(&target);
    Ok(Json(ThemeInfo { slug, templates }))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&name)?;

    if name == "default" {
        return Err(ApiError::forbidden("Cannot delete the default theme"));
    }

    let themes_dir = state.project_dir.join("themes");
    let target = themes_dir.join(&name);

    if !target.exists() {
        return Err(ApiError::not_found(format!(
            "Theme '{}' not found",
            name
        )));
    }

    // Guard: cannot delete a theme that's in use
    let config = SiteConfig::load(&state.project_dir)?;
    let site_theme = config.default_theme.as_deref().unwrap_or("default");
    if site_theme == name {
        return Err(ApiError::conflict(
            "Cannot delete the active site theme",
        ));
    }

    // Check if any space uses this theme
    let content_dir = state.project_dir.join("content");
    if content_dir.exists() {
        for entry in std::fs::read_dir(&content_dir)? {
            let entry = entry?;
            let config_path = entry.path().join("_space.toml");
            if config_path.exists() {
                let content = std::fs::read_to_string(&config_path)?;
                let space_config: sakka_content::content::space::SpaceConfig =
                    toml::from_str(&content)?;
                if space_config.theme.as_deref() == Some(&name) {
                    return Err(ApiError::conflict(format!(
                        "Theme '{}' is in use by space '{}'",
                        name,
                        space_config.name
                    )));
                }
            }
        }
    }

    std::fs::remove_dir_all(&target)?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let name_audit = name.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::THEME_DELETE,
            Some("theme"), Some(&name_audit), None, None,
        ).await;
    });

    Ok(Json(serde_json::json!({ "deleted": name })))
}

// --- Theme file management ---

pub async fn list_files(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<Vec<ThemeFile>>, ApiError> {
    validate_slug(&name)?;
    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", name)));
    }

    let mut files = Vec::new();
    collect_files_recursive(&theme_dir, &theme_dir, &mut files);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Json(files))
}

pub async fn get_file(
    State(state): State<Arc<AppState>>,
    Path((name, file_path)): Path<(String, String)>,
) -> Result<Json<ThemeFileContent>, ApiError> {
    validate_slug(&name)?;
    let resolved = resolve_theme_file(&state.project_dir, &name, &file_path)?;

    let content = std::fs::read_to_string(&resolved)
        .map_err(|_| ApiError::not_found(format!("File not found: {}", file_path)))?;

    Ok(Json(ThemeFileContent {
        path: file_path,
        content,
    }))
}

pub async fn update_file(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((name, file_path)): Path<(String, String)>,
    Json(payload): Json<UpdateFilePayload>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&name)?;

    if name == "default" {
        return Err(ApiError::forbidden("The default theme is read-only"));
    }

    let resolved = resolve_theme_file(&state.project_dir, &name, &file_path)?;

    // Create parent dirs if needed (e.g. static/)
    if let Some(parent) = resolved.parent() {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(&resolved, &payload.content)?;

    sakka_git::try_commit_async(
        state.project_dir.clone(),
        format!("Update theme {}: {}", name, file_path),
    ).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let detail = format!("{}/{}", name, file_path);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::THEME_UPDATE,
            Some("theme"), Some(&detail), None, None,
        ).await;
    });

    Ok(Json(serde_json::json!({ "saved": file_path })))
}

/// Resolve a theme file path safely, preventing directory traversal.
fn resolve_theme_file(
    project_dir: &std::path::Path,
    theme: &str,
    file_path: &str,
) -> Result<PathBuf, ApiError> {
    if file_path.contains("..")
        || file_path.contains('\0')
        || file_path.starts_with('/')
        || file_path.starts_with('\\')
    {
        return Err(ApiError::bad_request(format!(
            "Invalid file path: '{}'",
            file_path
        )));
    }

    let theme_dir = project_dir.join("themes").join(theme);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", theme)));
    }

    let resolved = theme_dir.join(file_path);

    // Ensure resolved path is still inside theme_dir.
    // Fail closed: if canonicalization fails (symlink loop, missing parent),
    // reject the request rather than falling back to an unchecked path.
    let canonical_theme = theme_dir.canonicalize().map_err(|_| {
        ApiError::bad_request("Cannot resolve theme directory")
    })?;

    // For new files the full path may not exist yet — canonicalize the
    // parent directory (which must exist) and re-append the filename.
    let file_name = resolved
        .file_name()
        .ok_or_else(|| ApiError::bad_request("Missing filename"))?;
    let parent = resolved
        .parent()
        .ok_or_else(|| ApiError::bad_request("Invalid path"))?;
    let canonical_parent = parent.canonicalize().map_err(|_| {
        ApiError::bad_request("Cannot resolve parent directory")
    })?;
    let canonical_file = canonical_parent.join(file_name);

    if !canonical_file.starts_with(&canonical_theme) {
        return Err(ApiError::bad_request("Path escapes theme directory"));
    }

    Ok(resolved)
}

fn collect_files_recursive(
    base: &std::path::Path,
    dir: &std::path::Path,
    files: &mut Vec<ThemeFile>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('.') {
                continue;
            }
        }

        if path.is_dir() {
            collect_files_recursive(base, &path, files);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                let kind = if rel_str.starts_with("static/") {
                    "static"
                } else {
                    "template"
                };
                files.push(ThemeFile {
                    path: rel_str,
                    kind: kind.to_string(),
                });
            }
        }
    }
}

fn collect_themes(themes_dir: &std::path::Path) -> Vec<ThemeInfo> {
    let mut themes = Vec::new();

    if let Ok(entries) = std::fs::read_dir(themes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') {
                        themes.push(ThemeInfo {
                            slug: name.to_string(),
                            templates: list_templates(&path),
                        });
                    }
                }
            }
        }
    }

    themes.sort_by(|a, b| a.slug.cmp(&b.slug));
    themes
}

fn list_templates(theme_dir: &std::path::Path) -> Vec<String> {
    let mut templates = Vec::new();

    if let Ok(entries) = std::fs::read_dir(theme_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.ends_with(".html") {
                        templates.push(name.to_string());
                    }
                }
            }
        }
    }

    templates.sort();
    templates
}

// ── Font management ─────────────────────────────────────────────────────

/// Allowed font extensions (WOFF2 only — smallest format, no server-side parsing needed).
const FONT_EXTENSIONS: &[&str] = &["woff2"];

/// Font format for CSS `format()` hint.
fn css_format(ext: &str) -> &'static str {
    match ext {
        "woff2" => "woff2",
        _ => "woff2",
    }
}

/// Validate WOFF2 file structure.
///
/// Checks the 48-byte header per the WOFF2 spec without parsing any font
/// table data (where exploits typically live). This catches corrupt,
/// truncated, and tampered files at upload time.
fn validate_woff2(data: &[u8]) -> Result<(), &'static str> {
    if data.len() < 48 {
        return Err("File too small to be a valid WOFF2 font");
    }

    // Signature (bytes 0–3)
    if &data[0..4] != b"wOF2" {
        return Err("Invalid WOFF2 signature");
    }

    // Flavor (bytes 4–7): must be TrueType or CFF
    let flavor = &data[4..8];
    if flavor != b"\x00\x01\x00\x00" && flavor != b"OTTO" {
        return Err("Invalid WOFF2 flavor (expected TrueType or CFF)");
    }

    // Length (bytes 8–11): must match actual file size
    let declared_len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if declared_len != data.len() {
        return Err("WOFF2 declared length does not match file size");
    }

    // numTables (bytes 12–13): sanity check
    let num_tables = u16::from_be_bytes([data[12], data[13]]);
    if num_tables == 0 || num_tables > 100 {
        return Err("WOFF2 table count out of range (expected 1–100)");
    }

    // Reserved (bytes 14–15): must be zero per spec
    if data[14] != 0 || data[15] != 0 {
        return Err("WOFF2 reserved field is non-zero");
    }

    // totalCompressedSize (bytes 20–23): must fit within file
    let compressed_size = u32::from_be_bytes([data[20], data[21], data[22], data[23]]) as usize;
    if compressed_size > data.len() {
        return Err("WOFF2 compressed size exceeds file length");
    }

    Ok(())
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

    // Split on '-' to separate family from weight/style suffix
    // The last segment (after the last '-') is checked for known suffixes
    let (family_raw, suffix) = match stem.rsplit_once('-') {
        Some((fam, suf)) => (fam, suf),
        None => (stem, ""),
    };

    // Detect weight and italic from suffix (case-insensitive comparison)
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

    // Check for italic in suffix
    if suffix_lower.contains("italic") || suffix_lower == "it" {
        style = "italic".to_string();
    }

    // If suffix wasn't a known weight, it's part of the family name
    let family_stem = if suffix_recognized || suffix.is_empty() {
        family_raw.to_string()
    } else {
        format!("{}-{}", family_raw, suffix)
    };

    // Convert family stem to a readable family name:
    // "SourceSansPro" → "Source Sans Pro" (split CamelCase)
    // "inter" → "Inter" (title case)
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
            // Split before an uppercase letter that starts a new word:
            // - uppercase followed by lowercase ("Plex" in "IBMPlex")
            //   → split before 'P', keeping "IBM" together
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
        // Title-case words that are all-lowercase; preserve all-uppercase (acronyms)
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

// ── Font API handlers ───────────────────────────────────────────────────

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

/// Maximum font file size: 10 MB
const MAX_FONT_SIZE: usize = 10 * 1024 * 1024;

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

        // Validate extension
        let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
        if !FONT_EXTENSIONS.contains(&ext.as_str()) {
            return Err(ApiError::bad_request(format!(
                "Unsupported font format: .{}. Allowed: {}",
                ext,
                FONT_EXTENSIONS.join(", ")
            )));
        }

        // Sanitize filename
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

        // Validate WOFF2 header structure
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

    // Git commit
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

    // Validate filename (no path traversal)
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

// ── Tests ───────────────────────────────────────────────────────────────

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
        assert_eq!(m.weight, "400"); // "Display" is not a known suffix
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
        h.extend_from_slice(b"wOF2");           // 0–3: signature
        h.extend_from_slice(flavor);             // 4–7: flavor
        h.extend_from_slice(&len.to_be_bytes()); // 8–11: length
        h.extend_from_slice(&num_tables.to_be_bytes()); // 12–13
        h.extend_from_slice(&reserved.to_be_bytes());   // 14–15
        h.extend_from_slice(&0u32.to_be_bytes()); // 16–19: totalSfntSize
        h.extend_from_slice(&compressed_size.to_be_bytes()); // 20–23
        // Pad to 48 bytes (remaining header fields)
        h.resize(48, 0);
        // Pad to declared length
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
        // Declared 48 bytes but actual data is 64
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

    // ── resolve_theme_file: path traversal prevention ─────────────────

    #[test]
    fn theme_file_rejects_dot_dot() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes").join("default");
        std::fs::create_dir_all(&themes_dir).unwrap();
        std::fs::write(themes_dir.join("style.css"), "body{}").unwrap();

        assert!(resolve_theme_file(tmp.path(), "default", "../secret.txt").is_err());
        assert!(resolve_theme_file(tmp.path(), "default", "sub/../../etc").is_err());
    }

    #[test]
    fn theme_file_rejects_null_bytes() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

        assert!(resolve_theme_file(tmp.path(), "default", "style\0.css").is_err());
    }

    #[test]
    fn theme_file_rejects_absolute_paths() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("themes/default")).unwrap();

        assert!(resolve_theme_file(tmp.path(), "default", "/etc/passwd").is_err());
        assert!(resolve_theme_file(tmp.path(), "default", "\\Windows\\system32").is_err());
    }

    #[test]
    fn theme_file_allows_valid_subpath() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes_dir = tmp.path().join("themes").join("default");
        let sub = themes_dir.join("partials");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("header.html"), "<h1>").unwrap();

        let result = resolve_theme_file(tmp.path(), "default", "partials/header.html");
        assert!(result.is_ok());
    }
}
