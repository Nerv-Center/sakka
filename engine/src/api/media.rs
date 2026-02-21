use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::Json;
use serde::Serialize;

use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize)]
pub struct MediaEntry {
    pub name: String,
    pub subblog: String,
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

    for sb_entry in std::fs::read_dir(&content_dir)? {
        let sb_entry = sb_entry?;
        let sb_path = sb_entry.path();
        if !sb_path.is_dir() {
            continue;
        }
        let subblog = sb_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if subblog.starts_with('.') {
            continue;
        }

        for cat_entry in std::fs::read_dir(&sb_path)? {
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
                    path: format!("{}/{}/{}", subblog, category, name),
                    name,
                    subblog: subblog.clone(),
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
    Path((subblog, category)): Path<(String, String)>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let cat_dir = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category);

    if !cat_dir.exists() {
        return Err(anyhow::anyhow!("Category '{}/{}' not found", subblog, category).into());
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
            path: format!("{}/{}/{}", subblog, category, safe_name),
            name: safe_name,
            subblog: subblog.clone(),
            category: category.clone(),
            size: data.len() as u64,
        });
    }

    // Rebuild so media files are copied to output
    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("Upload saved but rebuild failed: {}", e))?;

    Ok(Json(uploaded))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path((subblog, category, filename)): Path<(String, String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let path = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category)
        .join(&filename);

    if !path.exists() || !path.is_file() {
        return Err(anyhow::anyhow!("File not found: {}/{}/{}", subblog, category, filename).into());
    }

    // Don't allow deleting .typ files or config files through this endpoint
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext == "typ" || filename.starts_with('_') {
        return Err(anyhow::anyhow!("Cannot delete this file type via media API").into());
    }

    std::fs::remove_file(&path)?;

    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("File deleted but rebuild failed: {}", e))?;

    Ok(Json(serde_json::json!({ "deleted": filename })))
}
