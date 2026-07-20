//! `GET /spaces/:space/permissions/me` — caller's per-space role + capabilities.
//!
//! Returns the calling authenticated user's role in the named space and two
//! convenience booleans so the frontend can gate affordances (e.g. "New Post"
//! button visibility) without a second request.
//!
//! Auth: requires authentication (`Auth` class in auth_enforcement).
//! Anonymous → 401 (enforced by the protected sub-router middleware).
//! Space not found or private space without a role → 404 (do not reveal existence).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::Serialize;

use crate::api::access::{user_space_role, SpaceRole};
use crate::api::auth::AuthUser;
use crate::api::ApiError;
use crate::serve::AppState;

/// Response body for `GET /spaces/:space/permissions/me`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MySpacePermission {
    /// Space visibility: "public" | "unlisted" | "private". Mirrors
    /// `SpaceInfo.visibility` — a direct passthrough of `spaces.visibility`,
    /// so it stays a plain string rather than a closed union for the same
    /// reason that field does.
    pub space_visibility: String,
    /// Caller's per-space role, or null when they have no explicit row.
    /// Anonymous on a public space → null (but this endpoint requires auth, so
    /// the caller is always authenticated here). Closed to the 4-tier model:
    /// unlike the raw `space_permissions.role` column, this value has already
    /// passed through `SpaceRole::from_str`'s legacy normalization.
    pub role: Option<SpaceRole>,
    /// Convenience flag: caller can read posts in this space per the locked model.
    /// True when the space is public/unlisted OR when the caller has any per-space role.
    pub can_read: bool,
    /// Convenience flag: caller has write capability (author | editor | space-admin).
    pub can_write: bool,
}

/// `GET /api/spaces/:space/permissions/me`
///
/// Returns the authenticated caller's per-space role + read/write capabilities.
/// The route is on the protected sub-router so `auth_middleware` has already
/// validated the session token and injected `AuthUser` before this handler runs.
pub async fn get_my_permission(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space_slug): Path<String>,
) -> Result<Json<MySpacePermission>, ApiError> {
    // Resolve the space — 404 if it doesn't exist.
    let space = sakka_db::spaces::get(&state.pool, &space_slug)
        .await
        .map_err(|e| ApiError::internal(format!("space lookup failed: {e}")))?
        .ok_or_else(|| ApiError::not_found(format!("Space '{space_slug}' not found")))?;

    let visibility = space.visibility.as_str();

    // Look up the caller's per-space role (None → no explicit row).
    let role_enum = user_space_role(&state, &auth_user, &space_slug).await?;

    // For private spaces, if the caller has no role, 404 to avoid leaking existence.
    if visibility == "private" && role_enum.is_none() {
        return Err(ApiError::not_found(format!(
            "Space '{space_slug}' not found"
        )));
    }

    // can_read: public/unlisted spaces are readable by any authenticated user;
    // private spaces require an explicit per-space role (which we checked above).
    let can_read = matches!(visibility, "public" | "unlisted") || role_enum.is_some();

    // can_write: author, editor, or space-admin per-space role required.
    let can_write = matches!(role_enum, Some(SpaceRole::Author | SpaceRole::Editor | SpaceRole::SpaceAdmin));

    Ok(Json(MySpacePermission {
        space_visibility: space.visibility,
        role:             role_enum,
        can_read,
        can_write,
    }))
}
