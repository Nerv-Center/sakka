use std::sync::Arc;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::config::{SiteConfig, SiteConfigPublic};
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Serialize)]
pub struct SettingsResponse {
    pub config: SiteConfigPublic,
    pub themes: Vec<String>,
    /// Absolute `file://` URI for the project root, formatted correctly for
    /// the host OS (drive letter on Windows). Used by the LSP client to
    /// construct valid `documentUri` values for tinymist.
    pub project_root_uri: String,
    /// Runtime settings stored in the DB (e.g. `registration_open`, `default_role`).
    pub runtime_settings: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
pub struct UpdateSettings {
    pub title: Option<String>,
    pub base_url: Option<String>,
    pub description: Option<String>,
    pub default_theme: Option<String>,
    pub posts_per_page: Option<usize>,
    pub locale: Option<String>,
    pub date_format: Option<String>,
    pub editor_tinymist_lsp: Option<bool>,
    pub editor_tinymist_path: Option<String>,
    // Runtime settings (stored in DB)
    pub registration_open: Option<bool>,
    pub default_role: Option<String>,
    pub invite_ttl_hours: Option<u64>,
}

pub async fn get_settings(
    State(state): State<Arc<AppState>>,
) -> Result<Json<SettingsResponse>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)?;
    let themes = list_themes(&state.project_dir);
    let runtime_settings = crate::db::settings::get_all(&state.pool).await
        .unwrap_or_default();

    Ok(Json(SettingsResponse {
        config: SiteConfigPublic::from(&config),
        themes,
        project_root_uri: path_to_file_uri(&state.project_dir),
        runtime_settings,
    }))
}

pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<UpdateSettings>,
) -> Result<Json<SettingsResponse>, ApiError> {
    require_admin(&auth_user)?;
    let mut config = SiteConfig::load(&state.project_dir)?;

    if let Some(title) = payload.title {
        config.title = title;
    }
    if let Some(base_url) = payload.base_url {
        config.base_url = base_url;
    }
    if let Some(description) = payload.description {
        config.description = Some(description);
    }
    if let Some(theme) = payload.default_theme {
        config.default_theme = Some(theme);
    }
    if let Some(per_page) = payload.posts_per_page {
        config.posts_per_page = Some(per_page);
    }
    if let Some(locale) = payload.locale {
        config.locale = if locale.is_empty() { None } else { Some(locale) };
    }
    if let Some(date_format) = payload.date_format {
        config.date_format = if date_format.is_empty() { None } else { Some(date_format) };
    }
    if let Some(v) = payload.editor_tinymist_lsp {
        config.editor.tinymist_lsp = v;
    }
    if let Some(path) = payload.editor_tinymist_path {
        config.editor.tinymist_path = if path.is_empty() { None } else { Some(path) };
    }

    // Runtime settings (stored in DB, not sakka.toml)
    if let Some(open) = payload.registration_open {
        let _ = crate::db::settings::set(
            &state.pool,
            crate::db::settings::REGISTRATION_OPEN,
            if open { "true" } else { "false" },
        ).await;
    }
    if let Some(role) = payload.default_role {
        if matches!(role.as_str(), "admin" | "editor" | "author") {
            let _ = crate::db::settings::set(
                &state.pool,
                crate::db::settings::DEFAULT_ROLE,
                &role,
            ).await;
        }
    }
    if let Some(ttl) = payload.invite_ttl_hours {
        let _ = crate::db::settings::set(
            &state.pool,
            crate::db::settings::INVITE_TTL_HOURS,
            &ttl.to_string(),
        ).await;
    }

    config.save(&state.project_dir)?;

    let _ = crate::db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        crate::db::audit::actions::SETTINGS_UPDATE,
        None, None, None, None,
    ).await;

    let themes = list_themes(&state.project_dir);
    let runtime_settings = crate::db::settings::get_all(&state.pool).await
        .unwrap_or_default();

    Ok(Json(SettingsResponse {
        config: SiteConfigPublic::from(&config),
        themes,
        project_root_uri: path_to_file_uri(&state.project_dir),
        runtime_settings,
    }))
}

/// Convert a filesystem path to a `file://` URI, handling Windows drive letters.
fn path_to_file_uri(path: &std::path::Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let s = canonical.to_string_lossy();
    #[cfg(windows)]
    {
        // canonicalize() on Windows prepends `\\?\` (extended-length path prefix).
        // Strip it before building the URI — it is not valid in a file:// URL.
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        return format!("file:///{}", s.replace('\\', "/"));
    }
    #[cfg(not(windows))]
    return format!("file://{}", s);
}

fn list_themes(project_dir: &std::path::Path) -> Vec<String> {
    let themes_dir = project_dir.join("themes");
    let mut themes = Vec::new();

    if let Ok(entries) = std::fs::read_dir(&themes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') {
                        themes.push(name.to_string());
                    }
                }
            }
        }
    }

    themes.sort();
    themes
}
