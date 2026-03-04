use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, State};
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

    // Ensure resolved path is still inside theme_dir
    let canonical_theme = theme_dir.canonicalize().unwrap_or(theme_dir);
    let canonical_file = resolved
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .map(|p| p.join(resolved.file_name().unwrap_or_default()))
        .unwrap_or(resolved.clone());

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
