use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};

use super::ApiError;
use super::components::ThemeQuery;
use crate::api::responses::OkResponse;
use crate::serve::AppState;

/// `GET /api/theme-configs/:scope/:key?theme=<slug>` — read a single config blob.
pub async fn get_config(
    State(state): State<Arc<AppState>>,
    Path((scope, key)): Path<(String, String)>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let theme = resolve_theme(&state, query.theme.as_deref()).await;
    let config = sakka_db::theme_configs::get(&state.pool, &theme, &scope, &key)
        .await?
        .unwrap_or(serde_json::Value::Null);
    Ok(Json(config))
}

/// `PUT /api/theme-configs/:scope/:key?theme=<slug>` — write a single config blob.
pub async fn set_config(
    State(state): State<Arc<AppState>>,
    Path((scope, key)): Path<(String, String)>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<OkResponse>, ApiError> {
    let theme = resolve_theme(&state, query.theme.as_deref()).await;
    sakka_db::theme_configs::set(&state.pool, &theme, &scope, &key, &body).await?;
    state.build_queue.build_background();
    Ok(Json(OkResponse { ok: true }))
}

/// Resolve the theme slug: explicit param, else the site default theme.
async fn resolve_theme(state: &AppState, query_theme: Option<&str>) -> String {
    if let Some(t) = query_theme
        && !t.is_empty()
    {
        return t.to_string();
    }
    crate::site_themes::default_theme(&state.pool, &state.project_dir)
        .await
        .unwrap_or_else(|_| sakka_db::theme_assignments::BUILTIN_THEME.to_string())
}
