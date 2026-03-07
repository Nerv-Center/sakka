use std::sync::Arc;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::Deserialize;

use crate::api::auth::AuthUser;
use sakka_content::compiler::typst_compiler::{
    compile_typst, load_lib_files, DEFAULT_SPOILER_REVEAL_LABEL,
};
use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::{require_editor_or_admin, ApiError};

pub async fn trigger_build(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_editor_or_admin(&auth_user)?;
    crate::builder::build_async(
        state.project_dir.clone(),
        state.output_dir.clone(),
        false,
        state.pool.clone(),
    ).await?;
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
    let reveal_label = sakka_db::settings::get(&state.pool, sakka_db::settings::SP_REVEAL_LABEL)
        .await
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_SPOILER_REVEAL_LABEL.to_string());
    let media_base = SiteConfig::load(&state.project_dir)
        .map(|c| c.media.base_url())
        .unwrap_or_else(|_| "/media".to_string());
    match compile_typst(&payload.body, &lib_sources, &reveal_label, &media_base) {
        Ok(html) => Ok(Json(serde_json::json!({ "html": html }))),
        Err(e) => Err(ApiError::bad_request(format!("{}", e))),
    }
}
