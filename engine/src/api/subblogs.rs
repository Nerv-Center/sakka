use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize)]
pub struct SubblogInfo {
    slug: String,
    name: String,
    description: Option<String>,
    theme: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateSubblog {
    name: String,
    description: Option<String>,
    theme: Option<String>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SubblogInfo>>, ApiError> {
    let content_dir = state.project_dir.join("content");
    let mut subblogs = Vec::new();

    if !content_dir.exists() {
        return Ok(Json(subblogs));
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

        let config_path = path.join("_subblog.toml");
        let (name, description, theme) = if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let config: crate::content::subblog::SubblogConfig = toml::from_str(&content)?;
            (config.name, config.description, config.theme)
        } else {
            (slug.clone(), None, None)
        };

        subblogs.push(SubblogInfo {
            slug,
            name,
            description,
            theme,
        });
    }

    Ok(Json(subblogs))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(subblog): Path<String>,
) -> Result<Json<SubblogInfo>, ApiError> {
    let dir = state.project_dir.join("content").join(&subblog);
    if !dir.exists() {
        return Err(anyhow::anyhow!("Subblog '{}' not found", subblog).into());
    }

    let config_path = dir.join("_subblog.toml");
    let (name, description, theme) = if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        let config: crate::content::subblog::SubblogConfig = toml::from_str(&content)?;
        (config.name, config.description, config.theme)
    } else {
        (subblog.clone(), None, None)
    };

    Ok(Json(SubblogInfo {
        slug: subblog,
        name,
        description,
        theme,
    }))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CreateSubblog>,
) -> Result<Json<SubblogInfo>, ApiError> {
    let slug = slug::slugify(&payload.name);
    let dir = state.project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(anyhow::anyhow!("Subblog '{}' already exists", slug).into());
    }

    std::fs::create_dir_all(&dir)?;

    let mut config = format!("name = \"{}\"\n", payload.name);
    if let Some(ref desc) = payload.description {
        config.push_str(&format!("description = \"{}\"\n", desc));
    }
    if let Some(ref theme) = payload.theme {
        config.push_str(&format!("theme = \"{}\"\n", theme));
    }
    std::fs::write(dir.join("_subblog.toml"), config)?;

    Ok(Json(SubblogInfo {
        slug,
        name: payload.name,
        description: payload.description,
        theme: payload.theme,
    }))
}
