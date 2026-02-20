use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize)]
pub struct CategoryInfo {
    slug: String,
    name: String,
    description: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateCategory {
    name: String,
    description: Option<String>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path(subblog): Path<String>,
) -> Result<Json<Vec<CategoryInfo>>, ApiError> {
    let subblog_dir = state.project_dir.join("content").join(&subblog);
    if !subblog_dir.exists() {
        return Err(anyhow::anyhow!("Subblog '{}' not found", subblog).into());
    }

    let mut categories = Vec::new();
    for entry in std::fs::read_dir(&subblog_dir)? {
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
        if slug.starts_with('.') || slug.starts_with('_') {
            continue;
        }

        let config_path = path.join("_category.toml");
        let (name, description) = if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let config: crate::content::category::CategoryConfig = toml::from_str(&content)?;
            (config.name, config.description)
        } else {
            (slug.clone(), None)
        };

        categories.push(CategoryInfo {
            slug,
            name,
            description,
        });
    }

    Ok(Json(categories))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Path(subblog): Path<String>,
    Json(payload): Json<CreateCategory>,
) -> Result<Json<CategoryInfo>, ApiError> {
    let slug = slug::slugify(&payload.name);
    let subblog_dir = state.project_dir.join("content").join(&subblog);
    if !subblog_dir.exists() {
        return Err(anyhow::anyhow!("Subblog '{}' not found", subblog).into());
    }

    let cat_dir = subblog_dir.join(&slug);
    if cat_dir.exists() {
        return Err(anyhow::anyhow!("Category '{}' already exists", slug).into());
    }

    std::fs::create_dir_all(&cat_dir)?;

    let mut config = format!("name = \"{}\"\n", payload.name);
    if let Some(ref desc) = payload.description {
        config.push_str(&format!("description = \"{}\"\n", desc));
    }
    std::fs::write(cat_dir.join("_category.toml"), config)?;

    Ok(Json(CategoryInfo {
        slug,
        name: payload.name,
        description: payload.description,
    }))
}
