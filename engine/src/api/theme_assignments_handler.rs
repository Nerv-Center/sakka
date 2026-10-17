use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;

use super::ApiError;
use crate::api::responses::OkResponse;
use crate::serve::AppState;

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
    Json(body): Json<AssignBody>,
) -> Result<Json<OkResponse>, ApiError> {
    // Validate scope format
    if body.scope != "default" && body.scope != "homepage" && !body.scope.starts_with("space.") {
        return Err(ApiError::bad_request(
            "Invalid scope. Must be 'default', 'homepage', or 'space.<slug>'",
        ));
    }

    // Validate the theme slug (rejects empty, path traversal, slashes, null bytes)
    crate::api::validate_slug(&body.theme_slug)?;

    sakka_db::theme_assignments::set(&state.pool, &body.scope, &body.theme_slug).await?;
    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}

/// `DELETE /api/theme-assignments/:scope` — remove a scope assignment (reverts to default).
pub async fn delete_assignment(
    State(state): State<Arc<AppState>>,
    Path(scope): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    if scope == "default" {
        return Err(ApiError::bad_request(
            "Cannot delete the default assignment",
        ));
    }

    sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
    state.build_queue.build_background();

    Ok(Json(OkResponse { ok: true }))
}
