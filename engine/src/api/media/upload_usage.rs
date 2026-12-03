//! Report an account's original-upload usage and effective allowance.

use std::sync::Arc;

use axum::{Extension, Json, extract::State};
use serde::Serialize;

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_db::media::upload_limits::effective_allowance;

#[derive(Serialize, schemars::JsonSchema)]
pub struct UploadUsageResponse {
    pub used_bytes: u64,
    pub allowance_bytes: Option<u64>,
    pub site_used_bytes: Option<u64>,
    pub site_cap_bytes: Option<u64>,
    pub free_space_floor_bytes: Option<u64>,
}

/// `GET /api/media/upload-usage`
pub async fn upload_usage(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<UploadUsageResponse>, ApiError> {
    crate::api::require_any_space_writer(&state.pool, &auth_user).await?;

    let used_bytes = if auth_user.id == 0 {
        sakka_db::media::upload_limits::used_by_global_token(&state.pool).await?
    } else {
        sakka_db::media::upload_limits::used_by_user(&state.pool, auth_user.id).await?
    };

    if auth_user.id == 0 || auth_user.role == sakka_db::users::Role::Admin.as_str() {
        let site_used_bytes = sakka_db::media::upload_limits::site_used(&state.pool).await?;
        let limits = crate::api::media::load_limits(&state.pool)
            .await
            .map_err(crate::api::media::upload_limits_error)?;
        let free_space_floor_bytes = crate::api::media::load_floor(&state.pool)
            .await
            .map_err(crate::api::media::upload_limits_error)?;
        return Ok(Json(UploadUsageResponse {
            used_bytes,
            allowance_bytes: None,
            site_used_bytes: Some(site_used_bytes),
            site_cap_bytes: (limits.site_cap_bytes > 0).then_some(limits.site_cap_bytes),
            free_space_floor_bytes: (free_space_floor_bytes > 0).then_some(free_space_floor_bytes),
        }));
    }

    let limits = crate::api::media::load_limits(&state.pool)
        .await
        .map_err(crate::api::media::upload_limits_error)?;
    let allowance = sakka_db::media::upload_limits::allowance(&state.pool, auth_user.id).await?;
    let allowance_bytes = effective_allowance(auth_user.role.as_str(), allowance, limits);

    Ok(Json(UploadUsageResponse {
        used_bytes,
        allowance_bytes,
        site_used_bytes: None,
        site_cap_bytes: None,
        free_space_floor_bytes: None,
    }))
}

#[cfg(test)]
mod tests;
