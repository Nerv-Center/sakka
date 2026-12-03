use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::api::upload_allowance_handler::UploadAllowance;
use crate::serve::AppState;
use sakka_db::media::upload_limits::Allowance;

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
    pub upload_used_bytes: u64,
    pub upload_allowance: UploadAllowance,
}

impl UserEntry {
    fn from_row(
        r: sakka_db::users::UserRow,
        providers: Vec<String>,
        upload_used_bytes: u64,
        upload_allowance: UploadAllowance,
    ) -> Self {
        UserEntry {
            id: r.id,
            username: r.username,
            role: r.role,
            display_name: r.display_name,
            email: r.email,
            created_at: r.created_at,
            updated_at: r.updated_at,
            providers,
            upload_used_bytes,
            upload_allowance,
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
    pub default_upload_allowance_bytes: Option<u64>,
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
    let used_map = sakka_db::media::upload_limits::used_by(&state.pool, &user_ids).await?;
    let allowance_map =
        sakka_db::media::upload_limits::allowances_for(&state.pool, &user_ids).await?;
    let limits = crate::api::media::load_limits(&state.pool)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not read upload limits");
            ApiError::internal("could not read upload limits")
        })?;
    Ok(Json(UserListResponse {
        users: rows
            .into_iter()
            .map(|r| {
                let providers = providers_map.remove(&r.id).unwrap_or_default();
                let upload_used_bytes = used_map.get(&r.id).copied().unwrap_or_default();
                let upload_allowance = allowance_map
                    .get(&r.id)
                    .copied()
                    .unwrap_or(Allowance::Default);
                UserEntry::from_row(
                    r,
                    providers,
                    upload_used_bytes,
                    UploadAllowance::from(upload_allowance),
                )
            })
            .collect(),
        total,
        default_upload_allowance_bytes: (limits.default_allowance_bytes > 0)
            .then_some(limits.default_allowance_bytes),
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
    headers: HeaderMap,
    Json(payload): Json<UpdateRole>,
) -> Result<Json<UserEntry>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let role = match payload.role.as_str() {
        "admin" => sakka_db::users::Role::Admin,
        "user" => sakka_db::users::Role::User,
        other => {
            return Err(ApiError::bad_request(format!(
                "Invalid role: '{other}' (valid: admin, user)"
            )));
        }
    };

    crate::api::operator_access::protect_account(&state.pool, &auth_user, id).await?;

    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };

    let pool = state.pool.clone();
    let actor_id = auth_user.id;
    let outcome = state
        .session_cache
        .revoke_user_after(id, async move {
            let actor = match presenting_hash.as_deref() {
                Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
                    user_id: actor_id,
                    presenting_hash: hash,
                },
                None => sakka_db::grant_authority::GrantActor::GlobalToken,
            };
            sakka_db::users::update_role_authorized(&pool, id, role, actor).await
        })
        .await?;
    match outcome {
        sakka_db::users::AuthorizedRoleUpdate::Applied => {}
        sakka_db::users::AuthorizedRoleUpdate::LastAdmin => {
            return Err(ApiError::bad_request("Cannot demote the last admin"));
        }
        sakka_db::users::AuthorizedRoleUpdate::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::users::AuthorizedRoleUpdate::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    }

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
    let upload_used_bytes = sakka_db::media::upload_limits::used_by_user(&state.pool, id).await?;
    let upload_allowance = sakka_db::media::upload_limits::allowance(&state.pool, id).await?;

    Ok(Json(UserEntry::from_row(
        user,
        providers,
        upload_used_bytes,
        UploadAllowance::from(upload_allowance),
    )))
}

/// `DELETE /api/admin/users/:id`
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<DeletedId>, ApiError> {
    if id == auth_user.id {
        return Err(ApiError::bad_request("Cannot delete your own account"));
    }

    sakka_db::users::find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;

    crate::api::operator_access::protect_account(&state.pool, &auth_user, id).await?;

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("account-delete", &auth_user.username).await;
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let presenting_hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let pool = state.pool.clone();
    let actor_id = auth_user.id;
    let outcome = state
        .session_cache
        .revoke_user_after(id, async move {
            let actor = match presenting_hash.as_deref() {
                Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
                    user_id: actor_id,
                    presenting_hash: hash,
                },
                None => sakka_db::grant_authority::GrantActor::GlobalToken,
            };
            sakka_db::users::delete_preserving_admin_authorized(&pool, id, actor).await
        })
        .await?;
    match outcome {
        sakka_db::users::AuthorizedDelete::Deleted(revoked) => {
            for key in &revoked {
                tracing::info!("{}", revoked_key_line(id, key));
            }
        }
        sakka_db::users::AuthorizedDelete::LastAdmin => {
            return Err(ApiError::bad_request("Cannot delete the last admin"));
        }
        sakka_db::users::AuthorizedDelete::TargetMissing => {
            return Err(ApiError::not_found(format!("User {} not found", id)));
        }
        sakka_db::users::AuthorizedDelete::CredentialRevoked => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        sakka_db::users::AuthorizedDelete::AuthorityRevoked => {
            return Err(ApiError::forbidden("Administrator permission required"));
        }
    }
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

/// The log line for a submit key revoked because account `user` was deleted.
fn revoked_key_line(user: i64, key: &sakka_db::users::RevokedSubmitKey) -> String {
    format!(
        "revoked submit key {} ({}): its owner, user {user}, was deleted",
        key.id, key.label
    )
}

#[cfg(test)]
#[test]
fn revoked_key_line_names_the_key_and_the_deleted_user() {
    let key = sakka_db::users::RevokedSubmitKey {
        id: 3,
        label: "ci-encoder".into(),
    };
    assert_eq!(
        revoked_key_line(7, &key),
        "revoked submit key 3 (ci-encoder): its owner, user 7, was deleted"
    );
}

#[cfg(test)]
mod inflight_delete_tests;
#[cfg(test)]
mod inflight_role_tests;

#[cfg(test)]
mod tests;
