use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::serve::AppState;

use super::ApiError;
use super::responses::DeletedId;

#[derive(Serialize, schemars::JsonSchema)]
pub struct UserEntry {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// OIDC provider names linked to this user (empty = local-only).
    pub providers: Vec<String>,
}

impl UserEntry {
    fn from_row(r: sakka_db::users::UserRow, providers: Vec<String>) -> Self {
        UserEntry {
            id: r.id,
            username: r.username,
            role: r.role,
            display_name: r.display_name,
            email: r.email,
            created_at: r.created_at,
            updated_at: r.updated_at,
            providers,
        }
    }
}

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct UserListResponse {
    pub users: Vec<UserEntry>,
    pub total: i64,
}

/// `GET /api/admin/users[?limit=100&offset=0]`
pub async fn list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<UserListResponse>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 100, 500);
    let rows = sakka_db::users::list_paginated(&state.pool, limit, offset).await?;
    let total = sakka_db::users::count(&state.pool).await?;
    let user_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let mut providers_map = sakka_db::oidc::providers_for_users(&state.pool, &user_ids).await?;
    Ok(Json(UserListResponse {
        users: rows
            .into_iter()
            .map(|r| {
                let providers = providers_map.remove(&r.id).unwrap_or_default();
                UserEntry::from_row(r, providers)
            })
            .collect(),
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
    let role = match payload.role.as_str() {
        "admin" => sakka_db::users::Role::Admin,
        "user" => sakka_db::users::Role::User,
        other => {
            return Err(ApiError::bad_request(format!(
                "Invalid role: '{other}' (valid: admin, user)"
            )));
        }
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
        &state.pool,
        Some(auth_user.id),
        sakka_db::audit::actions::ROLE_CHANGE,
        Some("user"),
        Some(&id.to_string()),
        Some(&detail),
        None,
    )
    .await;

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
) -> Result<Json<DeletedId>, ApiError> {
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
        &state.pool,
        Some(auth_user.id).filter(|&i| i != 0),
        sakka_db::audit::actions::USER_DELETE,
        Some("user"),
        Some(&id.to_string()),
        None,
        None,
    )
    .await;

    Ok(Json(DeletedId { deleted: id }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn admin_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            role: "admin".into(),
            username: "admin".into(),
        }
    }

    #[tokio::test]
    async fn test_update_role_changes_user_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool,
            "testuser",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();

        let Json(resp) = update_role(
            State(state.clone()),
            Extension(admin_user(1)),
            Path(user_id),
            Json(UpdateRole {
                role: "user".into(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(resp.role, "user");

        // Verify persisted
        let user = sakka_db::users::find_by_id(&state.pool, user_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(user.role, "user");
    }

    #[tokio::test]
    async fn test_update_role_rejects_invalid_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = update_role(
            State(state),
            Extension(admin_user(1)),
            Path(1),
            Json(UpdateRole {
                role: "superuser".into(),
            }),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_update_role_prevents_demoting_last_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool,
            "sole_admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();

        let err = update_role(
            State(state),
            Extension(admin_user(admin_id)),
            Path(admin_id),
            Json(UpdateRole {
                role: "user".into(),
            }),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_delete_user_removes_from_db() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool,
            "admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        let user_id = sakka_db::users::create(
            &state.pool,
            "doomed",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();

        let Json(resp) = delete(
            State(state.clone()),
            Extension(admin_user(admin_id)),
            Path(user_id),
        )
        .await
        .unwrap();

        assert_eq!(resp.deleted, user_id);
        assert!(
            sakka_db::users::find_by_id(&state.pool, user_id)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_delete_prevents_self_deletion() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool,
            "admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();

        let err = delete(
            State(state),
            Extension(admin_user(admin_id)),
            Path(admin_id),
        )
        .await
        .err()
        .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_delete_prevents_deleting_last_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool,
            "admin1",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();

        // Use a different admin id as the caller so self-delete check passes
        let err = delete(State(state), Extension(admin_user(999)), Path(admin_id))
            .await
            .err()
            .expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_list_returns_users_with_providers() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        sakka_db::users::create(
            &state.pool,
            "bob",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();

        let Json(resp) = list(
            State(state),
            Query(PaginationQuery {
                limit: None,
                offset: None,
            }),
        )
        .await
        .unwrap();

        assert_eq!(resp.users.len(), 2);
        assert_eq!(resp.total, 2);
    }

    /// `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
    /// negative-LIMIT-means-unbounded behavior.
    #[tokio::test]
    async fn test_list_clamps_negative_limit() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        for i in 0..5u8 {
            sakka_db::users::create(
                &state.pool,
                &format!("user{i}"),
                "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
                sakka_db::users::Role::User,
            )
            .await
            .unwrap();
        }

        let Json(resp) = list(
            State(state),
            Query(PaginationQuery {
                limit: Some(-1),
                offset: Some(-1),
            }),
        )
        .await
        .unwrap();

        assert_eq!(
            resp.users.len(),
            1,
            "negative limit must clamp to the floor (1), not disable the cap"
        );
        assert_eq!(resp.total, 5, "total must still report the true count");
    }
}
