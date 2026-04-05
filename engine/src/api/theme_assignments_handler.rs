use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use serde::Deserialize;

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

#[derive(Deserialize)]
pub struct AssignBody {
    pub scope: String,
    pub theme_slug: String,
}

/// `GET /api/theme-assignments` — list all scope→theme assignments.
pub async fn list_assignments(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<(String, String)>>, ApiError> {
    let all = sakka_db::theme_assignments::get_all(&state.pool).await?;
    Ok(Json(all))
}

/// `PUT /api/theme-assignments` — set a scope→theme assignment.
pub async fn set_assignment(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<AssignBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&user)?;

    // Validate scope format
    if body.scope != "default"
        && body.scope != "homepage"
        && !body.scope.starts_with("space.")
    {
        return Err(ApiError::bad_request("Invalid scope. Must be 'default', 'homepage', or 'space.<slug>'"));
    }

    // Validate the theme slug is non-empty
    if body.theme_slug.is_empty() {
        return Err(ApiError::bad_request("theme_slug must not be empty"));
    }

    sakka_db::theme_assignments::set(&state.pool, &body.scope, &body.theme_slug).await?;
    state.build_queue.build_background();

    Ok(Json(serde_json::json!({"ok": true})))
}

/// `DELETE /api/theme-assignments/:scope` — remove a scope assignment (reverts to default).
pub async fn delete_assignment(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(scope): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&user)?;

    if scope == "default" {
        return Err(ApiError::bad_request("Cannot delete the default assignment"));
    }

    sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
    state.build_queue.build_background();

    Ok(Json(serde_json::json!({"ok": true})))
}
