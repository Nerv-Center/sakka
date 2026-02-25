use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::Json;

use crate::media::MediaEntry;
use crate::serve::AppState;

use super::ApiError;

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let entries = state.media_backend.list().await?;
    Ok(Json(entries))
}

pub async fn upload(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<Json<Vec<MediaEntry>>, ApiError> {
    let mut uploaded = Vec::new();

    while let Some(field) = multipart.next_field().await? {
        let file_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let content_type = field
            .content_type()
            .map(|ct| ct.to_string())
            .unwrap_or_else(|| "application/octet-stream".to_string());

        let data = field.bytes().await?;

        let entry = state
            .media_backend
            .upload(&file_name, &data, &content_type)
            .await?;

        uploaded.push(entry);
    }

    Ok(Json(uploaded))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state.media_backend.delete(&filename).await?;

    Ok(Json(serde_json::json!({ "deleted": filename })))
}
