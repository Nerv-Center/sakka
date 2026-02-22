use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::{validate_slug, ApiError};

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
    Path(space): Path<String>,
) -> Result<Json<Vec<CategoryInfo>>, ApiError> {
    validate_slug(&space)?;

    let space_dir = state.project_dir.join("content").join(&space);
    if !space_dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let mut categories = Vec::new();
    for entry in std::fs::read_dir(&space_dir)? {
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
    Path(space): Path<String>,
    Json(payload): Json<CreateCategory>,
) -> Result<Json<CategoryInfo>, ApiError> {
    validate_slug(&space)?;

    let slug = slug::slugify(&payload.name);
    let space_dir = state.project_dir.join("content").join(&space);
    if !space_dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let cat_dir = space_dir.join(&slug);
    if cat_dir.exists() {
        return Err(ApiError::conflict(format!(
            "Category '{}' already exists",
            slug
        )));
    }

    std::fs::create_dir_all(&cat_dir)?;

    // Use proper TOML serialization (prevents injection)
    let config = crate::content::category::CategoryConfig {
        name: payload.name.clone(),
        description: payload.description.clone(),
    };
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(cat_dir.join("_category.toml"), toml_str)?;

    crate::git::try_commit(&state.project_dir, &format!("Create category {}/{}", space, slug));

    Ok(Json(CategoryInfo {
        slug,
        name: payload.name,
        description: payload.description,
    }))
}
