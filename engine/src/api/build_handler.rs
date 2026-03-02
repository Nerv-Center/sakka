use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Deserialize;

use crate::compiler::typst_compiler::{compile_typst, load_lib_files};
use crate::serve::AppState;

use super::ApiError;

pub async fn trigger_build(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false).await?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

#[derive(Deserialize)]
pub struct PreviewRequest {
    body: String,
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<PreviewRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let lib_sources = load_lib_files(&state.project_dir);
    match compile_typst(&payload.body, &lib_sources) {
        Ok(html) => Ok(Json(serde_json::json!({ "html": html }))),
        Err(e) => Err(ApiError::bad_request(format!("{}", e))),
    }
}
