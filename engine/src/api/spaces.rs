use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize)]
pub struct SpaceInfo {
    slug: String,
    name: String,
    description: Option<String>,
    theme: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateSpace {
    name: String,
    description: Option<String>,
    theme: Option<String>,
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

        let config_path = path.join("_space.toml");
        let (name, description, theme) = if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let config: crate::content::space::SpaceConfig = toml::from_str(&content)?;
            (config.name, config.description, config.theme)
        } else {
            (slug.clone(), None, None)
        };

        spaces.push(SpaceInfo {
            slug,
            name,
            description,
            theme,
        });
    }

    Ok(Json(spaces))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
) -> Result<Json<SpaceInfo>, ApiError> {
    let dir = state.project_dir.join("content").join(&space);
    if !dir.exists() {
        return Err(anyhow::anyhow!("Space '{}' not found", space).into());
    }

    let config_path = dir.join("_space.toml");
    let (name, description, theme) = if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        let config: crate::content::space::SpaceConfig = toml::from_str(&content)?;
        (config.name, config.description, config.theme)
    } else {
        (space.clone(), None, None)
    };

    Ok(Json(SpaceInfo {
        slug: space,
        name,
        description,
        theme,
    }))
}

#[derive(Deserialize)]
pub struct UpdateSpace {
    name: Option<String>,
    description: Option<String>,
    theme: Option<String>,
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Json(payload): Json<UpdateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    let dir = state.project_dir.join("content").join(&space);
    if !dir.exists() {
        return Err(anyhow::anyhow!("Space '{}' not found", space).into());
    }

    // Load existing config
    let config_path = dir.join("_space.toml");
    let mut config: crate::content::space::SpaceConfig = if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        toml::from_str(&content)?
    } else {
        crate::content::space::SpaceConfig {
            name: space.clone(),
            description: None,
            theme: None,
        }
    };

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

    // Write back
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(&config_path, toml_str)?;

    Ok(Json(SpaceInfo {
        slug: space,
        name: config.name,
        description: config.description,
        theme: config.theme,
    }))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CreateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    let slug = slug::slugify(&payload.name);
    let dir = state.project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(anyhow::anyhow!("Space '{}' already exists", slug).into());
    }

    std::fs::create_dir_all(&dir)?;

    let mut config = format!("name = \"{}\"\n", payload.name);
    if let Some(ref desc) = payload.description {
        config.push_str(&format!("description = \"{}\"\n", desc));
    }
    if let Some(ref theme) = payload.theme {
        config.push_str(&format!("theme = \"{}\"\n", theme));
    }
    std::fs::write(dir.join("_space.toml"), config)?;

    Ok(Json(SpaceInfo {
        slug,
        name: payload.name,
        description: payload.description,
        theme: payload.theme,
    }))
}
