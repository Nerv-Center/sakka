use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_content::content::space::Section;

use super::{require_admin, validate_slug, ApiError};

#[derive(Serialize)]
pub struct SpaceInfo {
    slug: String,
    name: String,
    description: Option<String>,
    theme: Option<String>,
    space_type: String,
    layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sections: Option<Vec<Section>>,
    cover: Option<String>,
    cover_display: Option<String>,
    visibility: String,
    default_visibility: Option<String>,
    default_license: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateSpace {
    name: String,
    description: Option<String>,
    theme: Option<String>,
    space_type: Option<String>,
    layout: Option<String>,
    sections: Option<Vec<Section>>,
    cover: Option<String>,
    cover_display: Option<String>,
    visibility: Option<String>,
    default_visibility: Option<String>,
    default_license: Option<String>,
}

fn space_info_from_config(slug: String, config: sakka_content::content::space::SpaceConfig) -> SpaceInfo {
    SpaceInfo {
        slug,
        name: config.name,
        description: config.description,
        theme: config.theme,
        space_type: config.space_type,
        layout: config.layout,
        sections: config.sections,
        cover: config.cover,
        cover_display: config.cover_display,
        visibility: config.visibility,
        default_visibility: config.default_visibility,
        default_license: config.default_license,
    }
}

fn load_config(
    dir: &std::path::Path,
    fallback_name: &str,
) -> Result<sakka_content::content::space::SpaceConfig, ApiError> {
    let config_path = dir.join("_space.toml");
    if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        Ok(toml::from_str(&content)?)
    } else {
        Ok(sakka_content::content::space::SpaceConfig {
            name: fallback_name.to_string(),
            description: None,
            theme: None,
            space_type: "blog".to_string(),
            layout: None,
            sections: None,
            cover: None,
            cover_display: None,
            visibility: "public".to_string(),
            default_visibility: None,
            default_license: None,
        })
    }
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SpaceInfo>>, ApiError> {
    let content_dir = state.project_dir.join("content");
    let mut spaces = Vec::new();

    if !content_dir.exists() {
        return Ok(Json(spaces));
    }

    for entry in std::fs::read_dir(&content_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let slug = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if slug.starts_with('.') {
            continue;
        }

        let config = load_config(&path, &slug)?;
        spaces.push(space_info_from_config(slug, config));
    }

    Ok(Json(spaces))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
) -> Result<Json<SpaceInfo>, ApiError> {
    validate_slug(&space)?;

    let dir = state.project_dir.join("content").join(&space);
    if !dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let config = load_config(&dir, &space)?;
    Ok(Json(space_info_from_config(space, config)))
}

#[derive(Deserialize)]
pub struct UpdateSpace {
    name: Option<String>,
    description: Option<String>,
    theme: Option<String>,
    space_type: Option<String>,
    layout: Option<String>,
    sections: Option<Vec<Section>>,
    cover: Option<String>,
    cover_display: Option<String>,
    visibility: Option<String>,
    default_visibility: Option<String>,
    default_license: Option<String>,
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(payload): Json<UpdateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&space)?;

    let dir = state.project_dir.join("content").join(&space);
    if !dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    // Load existing config
    let config_path = dir.join("_space.toml");
    let mut config = load_config(&dir, &space)?;

    // Apply updates
    if let Some(name) = payload.name {
        config.name = name;
    }
    if let Some(desc) = payload.description {
        config.description = if desc.is_empty() { None } else { Some(desc) };
    }
    if let Some(theme) = payload.theme {
        config.theme = if theme.is_empty() { None } else { Some(theme) };
    }
    if let Some(space_type) = payload.space_type {
        config.space_type = space_type;
    }
    if let Some(layout) = payload.layout {
        config.layout = if layout.is_empty() { None } else { Some(layout) };
    }
    if let Some(sections) = payload.sections {
        config.sections = if sections.is_empty() {
            None
        } else {
            Some(sections)
        };
    }
    if let Some(cover) = payload.cover {
        config.cover = if cover.is_empty() { None } else { Some(cover) };
    }
    if let Some(cd) = payload.cover_display {
        config.cover_display = if cd.is_empty() { None } else { Some(cd) };
    }
    if let Some(vis) = payload.visibility {
        if sakka_content::content::space::SPACE_VISIBILITIES.contains(&vis.as_str()) {
            config.visibility = vis;
        }
    }
    if let Some(dv) = payload.default_visibility {
        config.default_visibility = if dv.is_empty() { None } else { Some(dv) };
    }
    if let Some(dl) = payload.default_license {
        config.default_license = if dl.is_empty() { None } else { Some(dl) };
    }

    // Write back using proper TOML serialization (prevents injection)
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(&config_path, toml_str)?;

    sakka_git::try_commit_async(state.project_dir.clone(), format!("Update space {}", space)).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let space_audit = space.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::SPACE_UPDATE,
            Some("space"), Some(&space_audit), None, None,
        ).await;
    });

    Ok(Json(space_info_from_config(space, config)))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    require_admin(&auth_user)?;
    let slug = slug::slugify(&payload.name);
    if slug.is_empty() {
        return Err(ApiError::bad_request("Name resolves to empty slug after sanitization"));
    }
    validate_slug(&slug)?;
    let dir = state.project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(ApiError::conflict(format!(
            "Space '{}' already exists",
            slug
        )));
    }

    std::fs::create_dir_all(&dir)?;

    // Use proper TOML serialization (prevents injection)
    let config = sakka_content::content::space::SpaceConfig {
        name: payload.name,
        description: payload.description,
        theme: payload.theme,
        space_type: payload.space_type.unwrap_or_else(|| "blog".to_string()),
        layout: payload.layout,
        sections: payload.sections,
        cover: payload.cover,
        cover_display: payload.cover_display,
        visibility: payload.visibility.unwrap_or_else(|| "public".to_string()),
        default_visibility: payload.default_visibility,
        default_license: payload.default_license,
    };
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(dir.join("_space.toml"), toml_str)?;

    // Auto-create default "general" category
    let general_dir = dir.join("general");
    std::fs::create_dir_all(&general_dir)?;
    let general_config = sakka_content::content::category::CategoryConfig {
        name: "General".to_string(),
        description: None,
        icon: None,
        color: None,
    };
    std::fs::write(
        general_dir.join("_category.toml"),
        toml::to_string_pretty(&general_config)?,
    )?;

    sakka_git::try_commit_async(state.project_dir.clone(), format!("Create space {}", slug)).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let slug_audit = slug.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::SPACE_CREATE,
            Some("space"), Some(&slug_audit), None, None,
        ).await;
    });

    Ok(Json(space_info_from_config(slug, config)))
}
