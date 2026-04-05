use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};
use super::components::ThemeQuery;

/// `GET /api/theme-configs/:scope/:key?theme=<slug>` — read a single config blob.
pub async fn get_config(
    State(state): State<Arc<AppState>>,
    Path((scope, key)): Path<(String, String)>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;
    let config = sakka_db::theme_configs::get(&state.pool, &theme, &scope, &key)
        .await?
        .unwrap_or(serde_json::Value::Null);
    Ok(Json(config))
}

/// `PUT /api/theme-configs/:scope/:key?theme=<slug>` — write a single config blob.
pub async fn set_config(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((scope, key)): Path<(String, String)>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&user)?;
    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;
    sakka_db::theme_configs::set(&state.pool, &theme, &scope, &key, &body).await?;
    state.build_queue.build_background();
    Ok(Json(serde_json::json!({"ok": true})))
}

async fn resolve_theme(pool: &sakka_db::Pool, query_theme: Option<&str>) -> String {
    if let Some(t) = query_theme {
        if !t.is_empty() {
            return t.to_string();
        }
    }
    sakka_db::theme_assignments::get_default(pool)
        .await
        .unwrap_or_else(|_| "vanilla-base".to_string())
}
