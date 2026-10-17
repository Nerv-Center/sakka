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

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use crate::api::ApiError;
use crate::api::access::{SpaceRole, can_customize_space, user_space_role};
use crate::api::auth::AuthUser;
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
    /// Whether the caller may change presentation settings for this space.
    pub can_customize: bool,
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
    let can_write = matches!(
        role_enum,
        Some(SpaceRole::Author | SpaceRole::Editor | SpaceRole::SpaceAdmin)
    );
    let can_customize = can_customize_space(&state, &auth_user, &space_slug, role_enum).await;

    Ok(Json(MySpacePermission {
        space_visibility: space.visibility,
        role: role_enum,
        can_read,
        can_write,
        can_customize,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    async fn insert_space(state: &AppState, slug: &str, visibility: &str) {
        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: slug.into(),
                name: slug.into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: visibility.into(),
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();
    }

    async fn user(state: &AppState, name: &str, role: sakka_db::users::Role) -> AuthUser {
        let id = sakka_db::users::create(&state.pool, name, "$2b$hash", role)
            .await
            .unwrap();
        AuthUser {
            id,
            username: name.into(),
            role: if role == sakka_db::users::Role::Admin {
                "admin"
            } else {
                "user"
            }
            .into(),
        }
    }

    #[tokio::test]
    async fn can_customize_combines_system_role_space_role_policy_and_space_isolation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        insert_space(&state, "locked", "public").await;
        insert_space(&state, "open", "public").await;

        let admin = user(&state, "system-admin", sakka_db::users::Role::Admin).await;
        let space_admin = user(&state, "space-admin", sakka_db::users::Role::User).await;
        let editor = user(&state, "editor", sakka_db::users::Role::User).await;
        for space in ["locked", "open"] {
            sakka_db::permissions::set(&state.pool, space_admin.id, space, "space-admin")
                .await
                .unwrap();
            sakka_db::permissions::set(&state.pool, editor.id, space, "editor")
                .await
                .unwrap();
        }
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_customization_key("locked"),
            "false",
        )
        .await
        .unwrap();

        let locked_space_admin = get_my_permission(
            State(state.clone()),
            Extension(space_admin.clone()),
            Path("locked".into()),
        )
        .await
        .unwrap()
        .0;
        let open_space_admin = get_my_permission(
            State(state.clone()),
            Extension(space_admin),
            Path("open".into()),
        )
        .await
        .unwrap()
        .0;
        let locked_editor = get_my_permission(
            State(state.clone()),
            Extension(editor),
            Path("locked".into()),
        )
        .await
        .unwrap()
        .0;
        let locked_system_admin =
            get_my_permission(State(state), Extension(admin), Path("locked".into()))
                .await
                .unwrap()
                .0;

        assert!(!locked_space_admin.can_customize);
        assert!(open_space_admin.can_customize);
        assert!(!locked_editor.can_customize);
        assert!(locked_system_admin.can_customize);
    }
}
