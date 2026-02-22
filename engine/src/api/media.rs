use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::Json;
use serde::Serialize;

use crate::serve::AppState;

use super::{validate_slug, ApiError};

#[derive(Serialize)]
pub struct MediaEntry {
    pub name: String,
    pub space: String,
    pub category: String,
    pub size: u64,
    pub path: String,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let content_dir = state.project_dir.join("content");
    let mut entries = Vec::new();

    if !content_dir.exists() {
        return Ok(Json(entries));
    }

    for sp_entry in std::fs::read_dir(&content_dir)? {
        let sp_entry = sp_entry?;
        let sp_path = sp_entry.path();
        if !sp_path.is_dir() {
            continue;
        }
        let space = sp_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if space.starts_with('.') {
            continue;
        }

        for cat_entry in std::fs::read_dir(&sp_path)? {
            let cat_entry = cat_entry?;
            let cat_path = cat_entry.path();
            if !cat_path.is_dir() {
                continue;
            }
            let category = cat_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if category.starts_with('.') || category.starts_with('_') {
                continue;
            }

            for file_entry in std::fs::read_dir(&cat_path)? {
                let file_entry = file_entry?;
                let path = file_entry.path();
                if !path.is_file() {
                    continue;
                }

                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();

                // Skip .typ files and underscore-prefixed config files
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext == "typ" || name.starts_with('_') {
                    continue;
                }

                let size = path.metadata().map(|m| m.len()).unwrap_or(0);

                entries.push(MediaEntry {
                    path: format!("{}/{}/{}", space, category, name),
                    name,
                    space: space.clone(),
                    category: category.clone(),
                    size,
                });
            }
        }
    }

    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(entries))
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    Path((space, category)): Path<(String, String)>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;

    let cat_dir = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category);

    if !cat_dir.exists() {
        return Err(ApiError::not_found(format!(
            "Category '{}/{}' not found",
            space, category
        )));
    }

    let mut uploaded = Vec::new();

    while let Some(field) = multipart.next_field().await? {
        let file_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        // Sanitize filename — no path separators
        let safe_name = file_name.replace(['/', '\\'], "_");
        if safe_name.is_empty() || safe_name.starts_with('.') {
            continue;
        }

        let data = field.bytes().await?;
        let dest = cat_dir.join(&safe_name);
        std::fs::write(&dest, &data)?;

        uploaded.push(MediaEntry {
            path: format!("{}/{}/{}", space, category, safe_name),
            name: safe_name,
            space: space.clone(),
            category: category.clone(),
            size: data.len() as u64,
        });
    }

    crate::git::try_commit(&state.project_dir, &format!("Upload media to {}/{}", space, category));

    // Rebuild so media files are copied to output
    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("Upload saved but rebuild failed: {}", e))?;

    Ok(Json(uploaded))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path((space, category, filename)): Path<(String, String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;

    // Sanitize filename the same way as upload
    if filename.is_empty()
        || filename.starts_with('.')
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
        || filename == ".."
    {
        return Err(ApiError::bad_request(format!(
            "Invalid filename: '{}'",
            filename
        )));
    }

    let path = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category)
        .join(&filename);

    if !path.exists() || !path.is_file() {
        return Err(ApiError::not_found(format!(
            "File not found: {}/{}/{}",
            space, category, filename
        )));
    }

    // Don't allow deleting .typ files or config files through this endpoint
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext == "typ" || filename.starts_with('_') {
        return Err(ApiError::bad_request(
            "Cannot delete this file type via media API",
        ));
    }

    std::fs::remove_file(&path)?;

    crate::git::try_commit(&state.project_dir, &format!("Delete media {}/{}/{}", space, category, filename));

    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("File deleted but rebuild failed: {}", e))?;

    Ok(Json(serde_json::json!({ "deleted": filename })))
}
