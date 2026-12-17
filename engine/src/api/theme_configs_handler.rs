use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;

use super::ApiError;
use super::components::ThemeQuery;
use crate::api::responses::OkResponse;
use crate::serve::AppState;

#[cfg(test)]
mod inflight_tests;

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
    Extension(actor): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Path((scope, key)): Path<(String, String)>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<OkResponse>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let theme = resolve_theme(&state, query.theme.as_deref()).await;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
            .await?;
    writer.set_theme_config(&theme, &scope, &key, &body).await?;
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    rebuild.changed();
    writer.commit().await?;
    drop(rebuild);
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
