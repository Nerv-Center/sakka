use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Serialize)]
pub struct UserEntry {
    pub id:           i64,
    pub username:     String,
    pub role:         String,
    pub display_name: Option<String>,
    pub email:        Option<String>,
    pub created_at:   i64,
    pub updated_at:   i64,
    /// OIDC provider names linked to this user (empty = local-only).
    pub providers:    Vec<String>,
}

impl UserEntry {
    fn from_row(r: sakka_db::users::UserRow, providers: Vec<String>) -> Self {
        UserEntry {
            id:           r.id,
            username:     r.username,
            role:         r.role,
            display_name: r.display_name,
            email:        r.email,
            created_at:   r.created_at,
            updated_at:   r.updated_at,
            providers,
        }
    }
}

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub limit:  Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize)]
pub struct UserListResponse {
    pub users: Vec<UserEntry>,
    pub total: i64,
}

/// `GET /api/admin/users[?limit=100&offset=0]`
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<UserListResponse>, ApiError> {
    require_admin(&auth_user)?;
    let limit = query.limit.unwrap_or(100).min(500);
    let offset = query.offset.unwrap_or(0);
    let rows = sakka_db::users::list_paginated(&state.pool, limit, offset).await?;
    let total = sakka_db::users::count(&state.pool).await?;
    let user_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let mut providers_map = sakka_db::oidc::providers_for_users(&state.pool, &user_ids).await?;
    Ok(Json(UserListResponse {
        users: rows.into_iter().map(|r| {
            let providers = providers_map.remove(&r.id).unwrap_or_default();
            UserEntry::from_row(r, providers)
        }).collect(),
        total,
    }))
}

#[derive(Deserialize)]
pub struct UpdateRole {
    pub role: String,
}

/// `PATCH /api/admin/users/:id/role`
pub async fn update_role(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateRole>,
) -> Result<Json<UserEntry>, ApiError> {
    require_admin(&auth_user)?;

    let role = match payload.role.as_str() {
        "admin"     => sakka_db::users::Role::Admin,
        "moderator" => sakka_db::users::Role::Moderator,
        "editor"    => sakka_db::users::Role::Editor,
        "author"    => sakka_db::users::Role::Author,
        "viewer"    => sakka_db::users::Role::Viewer,
        other       => return Err(ApiError::bad_request(format!("Invalid role: '{}'", other))),
    };

    // Prevent demoting the last admin
    if role != sakka_db::users::Role::Admin {
        let target = sakka_db::users::find_by_id(&state.pool, id)
            .await?
            .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;
        if target.role == "admin" {
            let admin_count = sakka_db::users::count_admins(&state.pool).await?;
            if admin_count <= 1 {
                return Err(ApiError::bad_request("Cannot demote the last admin"));
            }
        }
    }

    sakka_db::users::update_role(&state.pool, id, role).await?;
    // Invalidate all cached sessions for this user so the stale role
    // doesn't persist until TTL expiry.
    state.session_cache.invalidate_user(id).await;

    let detail = format!("role changed to {}", payload.role);
    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id),
        sakka_db::audit::actions::ROLE_CHANGE,
        Some("user"), Some(&id.to_string()), Some(&detail), None,
    ).await;

    let user = sakka_db::users::find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;
    let providers = sakka_db::oidc::list_for_user(&state.pool, id)
        .await?
        .into_iter()
        .map(|r| r.provider)
        .collect();

    Ok(Json(UserEntry::from_row(user, providers)))
}

/// `DELETE /api/admin/users/:id`
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    if id == auth_user.id {
        return Err(ApiError::bad_request("Cannot delete your own account"));
    }

    let target = sakka_db::users::find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;

    // Prevent deleting the last admin
    if target.role == "admin" {
        let admin_count = sakka_db::users::count_admins(&state.pool).await?;
        if admin_count <= 1 {
            return Err(ApiError::bad_request("Cannot delete the last admin"));
        }
    }

    sakka_db::users::delete(&state.pool, id).await?;
    // Cascade: remove any space-level permissions for the deleted user.
    let _ = sakka_db::permissions::delete_all_for_user(&state.pool, id).await;

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&i| i != 0),
        sakka_db::audit::actions::USER_DELETE,
        Some("user"), Some(&id.to_string()), None, None,
    ).await;

    Ok(Json(serde_json::json!({ "deleted": id })))
}
