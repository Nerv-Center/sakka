use std::collections::HashSet;
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::api::upload_allowance_handler::UploadAllowance;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;
use sakka_db::media::upload_limits::Allowance;

use super::ApiError;
use super::responses::DeletedId;

#[derive(Serialize, schemars::JsonSchema)]
pub struct UserEntry {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub disabled: bool,
    pub can_change_access: bool,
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
        can_change_access: bool,
    ) -> Self {
        UserEntry {
            id: r.id,
            username: r.username,
            role: r.role,
            disabled: r.disabled,
            can_change_access,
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

struct AccessCapabilities {
    actor_id: i64,
    operator_ids: HashSet<i64>,
    enabled_admins: i64,
}

impl AccessCapabilities {
    async fn load(pool: &sakka_db::Pool, actor_id: i64) -> Result<Self, ApiError> {
        let operator_ids = sakka_db::operators::list(pool)
            .await?
            .into_iter()
            .map(|operator| operator.user_id)
            .collect();
        let enabled_admins = sakka_db::users::count_admins(pool).await?;
        Ok(Self {
            actor_id,
            operator_ids,
            enabled_admins,
        })
    }

    fn can_change(&self, user: &sakka_db::users::UserRow) -> bool {
        user.id != self.actor_id
            && (!self.operator_ids.contains(&user.id)
                || (self.actor_id != 0 && self.operator_ids.contains(&self.actor_id)))
            && (user.disabled || user.role != "admin" || self.enabled_admins > 1)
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
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<UserListResponse>, ApiError> {
    let (limit, offset) = clamp_page(query.limit, query.offset, 100, 500);
    let rows = sakka_db::users::list_paginated(&state.pool, limit, offset).await?;
    let total = sakka_db::users::count(&state.pool).await?;
    let access = AccessCapabilities::load(&state.pool, auth_user.id).await?;
    let user_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let mut providers_map = sakka_db::oidc::providers_for_users(&state.pool, &user_ids).await?;
    let used_map = sakka_db::media::upload_limits::used_by(&state.pool, &user_ids).await?;
    let allowance_map =
        sakka_db::media::upload_limits::allowances_for(&state.pool, &user_ids).await?;
    let limits = crate::api::media::load_limits(&state.pool)
        .await
        .map_err(crate::api::media::upload_limits_error)?;
    Ok(Json(UserListResponse {
        users: rows
            .into_iter()
            .map(|r| {
                let can_change_access = access.can_change(&r);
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
                    can_change_access,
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
    let can_change_access = AccessCapabilities::load(&state.pool, actor_id)
        .await?
        .can_change(&user);

    Ok(Json(UserEntry::from_row(
        user,
        providers,
        upload_used_bytes,
        UploadAllowance::from(upload_allowance),
        can_change_access,
    )))
}

// An untagged struct variant restricts Serde to object input for this request.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum UpdateAccess {
    Object { disabled: bool },
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct UserAccess {
    pub id: i64,
    pub disabled: bool,
}

/// `PATCH /api/admin/users/{id}/access`
pub async fn update_access(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(id): Path<i64>,
    Json(UpdateAccess::Object { disabled }): Json<UpdateAccess>,
) -> Result<Json<UserAccess>, ApiError> {
    use sakka_db::users::AccessUpdate;

    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    crate::api::operator_access::protect_account(&state.pool, authority.user(), id).await?;

    let pool = state.pool.clone();
    let outcome = state
        .session_cache
        .revoke_user_after(id, async move {
            sakka_db::users::set_disabled_authorized(&pool, id, disabled, authority.actor()).await
        })
        .await?;

    match outcome {
        AccessUpdate::Applied | AccessUpdate::Unchanged => Ok(Json(UserAccess { id, disabled })),
        AccessUpdate::NotFound => Err(ApiError::not_found(format!("User {id} not found"))),
        AccessUpdate::SelfDisable => Err(ApiError::bad_request("Cannot disable your own account")),
        AccessUpdate::LastAdmin => Err(ApiError::bad_request("Cannot disable the last admin")),
        AccessUpdate::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        AccessUpdate::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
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
