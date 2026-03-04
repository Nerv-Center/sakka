use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Serialize)]
pub struct PermissionEntry {
    pub user_id:    i64,
    pub space_slug: String,
    pub role:       String,
}

impl From<crate::db::permissions::SpacePermission> for PermissionEntry {
    fn from(p: crate::db::permissions::SpacePermission) -> Self {
        PermissionEntry {
            user_id:    p.user_id,
            space_slug: p.space_slug,
            role:       p.role,
        }
    }
}

#[derive(Deserialize)]
pub struct SetPermission {
    pub role: String,
}

/// `GET /api/admin/spaces/:space/permissions`
///
/// List all users who have an explicit permission entry for this space.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    require_admin(&auth_user)?;
    let rows = crate::db::permissions::list_for_space(&state.pool, &space).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
}

/// `PUT /api/admin/spaces/:space/permissions/:user_id`
///
/// Set (or replace) a user's role in a space. Role must be "editor" or "author".
pub async fn set(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, user_id)): Path<(String, i64)>,
    Json(payload): Json<SetPermission>,
) -> Result<Json<PermissionEntry>, ApiError> {
    require_admin(&auth_user)?;

    if !matches!(payload.role.as_str(), "editor" | "author") {
        return Err(ApiError::bad_request(
            "space permission role must be 'editor' or 'author'",
        ));
    }

    crate::db::permissions::set(&state.pool, user_id, &space, &payload.role).await?;

    let perm = crate::db::permissions::get(&state.pool, user_id, &space)
        .await?
        .ok_or_else(|| ApiError::not_found("permission not found after set"))?;

    Ok(Json(PermissionEntry::from(perm)))
}

/// `DELETE /api/admin/spaces/:space/permissions/:user_id`
///
/// Remove a user's explicit permission for a space.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, user_id)): Path<(String, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    crate::db::permissions::delete(&state.pool, user_id, &space).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

/// `GET /api/admin/users/:id/permissions`
///
/// List all space permissions for a user.
pub async fn list_for_user(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(user_id): Path<i64>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    require_admin(&auth_user)?;
    let rows = crate::db::permissions::list_for_user(&state.pool, user_id).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
}
