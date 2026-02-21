use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::commands::copy_dir_recursive;
use crate::config::SiteConfig;
use crate::serve::AppState;

use super::{validate_slug, ApiError};

#[derive(Serialize)]
pub struct ThemeInfo {
    slug: String,
    templates: Vec<String>,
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
    Json(payload): Json<CreateTheme>,
) -> Result<Json<ThemeInfo>, ApiError> {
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
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_slug(&name)?;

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
                let space_config: crate::content::space::SpaceConfig =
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
