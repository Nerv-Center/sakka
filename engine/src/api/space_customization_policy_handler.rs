//! Instance-admin control over per-space presentation customization.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json, http::HeaderMap};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::ApiError;

#[cfg(test)]
mod inflight_tests;

/// Minimal instance-admin inventory entry for policy targeting.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct AdminSpaceSummary {
    pub slug: String,
    pub name: String,
}

/// Stored customization policy for one space.
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct SpaceCustomizationPolicy {
    pub allow_space_admins: bool,
}

async fn require_space(state: &AppState, space: &str) -> Result<(), ApiError> {
    sakka_db::spaces::get(&state.pool, space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{space}' not found")))?;
    Ok(())
}

pub async fn list_admin_spaces(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<AdminSpaceSummary>>, ApiError> {
    let memberships: std::collections::HashSet<_> =
        sakka_db::permissions::list_for_user(&state.pool, user.id)
            .await?
            .into_iter()
            .map(|p| p.space_slug)
            .collect();
    let spaces = sakka_db::spaces::list(&state.pool)
        .await?
        .into_iter()
        .filter(|space| {
            space.visibility.is_readable_without_role() || memberships.contains(&space.slug)
        })
        .map(|space| AdminSpaceSummary {
            slug: space.slug,
            name: space.name,
        })
        .collect();
    Ok(Json(spaces))
}

pub async fn get_customization_policy(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
) -> Result<Json<SpaceCustomizationPolicy>, ApiError> {
    require_space(&state, &space).await?;
    Ok(Json(SpaceCustomizationPolicy {
        allow_space_admins: sakka_db::settings::space_admin_customization_allowed(
            &state.pool,
            &space,
        )
        .await,
    }))
}

pub async fn set_customization_policy(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(space): Path<String>,
    Json(policy): Json<SpaceCustomizationPolicy>,
) -> Result<Json<SpaceCustomizationPolicy>, ApiError> {
    require_space(&state, &space).await?;

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, false)
            .await?;
    if !writer.can_administer_space(auth_user.id, &space).await? {
        return Err(ApiError::not_found("Space not found"));
    }
    writer
        .set(
            &sakka_db::settings::space_customization_key(&space),
            if policy.allow_space_admins {
                "true"
            } else {
                "false"
            },
        )
        .await?;
    writer.commit().await?;

    let detail = format!("allow_space_admins set to {}", policy.allow_space_admins);
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SPACE_CUSTOMIZATION_POLICY_UPDATE,
        Some("space"),
        Some(&space),
        Some(&detail),
        None,
    )
    .await;

    Ok(Json(policy))
}
