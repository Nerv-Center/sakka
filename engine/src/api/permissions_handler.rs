use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, require_space_admin, require_space_write, ApiError};

#[derive(Debug, Serialize)]
pub struct PermissionEntry {
    pub user_id:    i64,
    pub space_slug: String,
    pub role:       String,
}

impl From<sakka_db::permissions::SpacePermission> for PermissionEntry {
    fn from(p: sakka_db::permissions::SpacePermission) -> Self {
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
/// Requires a system admin or a `space-admin` of this space.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    require_space_admin(&state.pool, &auth_user, &space).await?;
    let rows = sakka_db::permissions::list_for_space(&state.pool, &space).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
}

/// `PUT /api/admin/spaces/:space/permissions/:user_id`
///
/// Set (or replace) a user's role in a space (reader/author/editor/space-admin).
/// Requires a system admin or a `space-admin` of this space.
pub async fn set(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, user_id)): Path<(String, i64)>,
    Json(payload): Json<SetPermission>,
) -> Result<Json<PermissionEntry>, ApiError> {
    require_space_admin(&state.pool, &auth_user, &space).await?;

    // Per the locked RBAC model: reader < author < editor < space-admin.
    // Old values 'editor'/'author' kept; new model adds 'reader' and 'space-admin'.
    if !matches!(payload.role.as_str(), "reader" | "author" | "editor" | "space-admin") {
        return Err(ApiError::bad_request(
            "space permission role must be one of: reader, author, editor, space-admin",
        ));
    }

    sakka_db::permissions::set(&state.pool, user_id, &space, &payload.role).await?;

    let perm = sakka_db::permissions::get(&state.pool, user_id, &space)
        .await?
        .ok_or_else(|| ApiError::not_found("permission not found after set"))?;

    Ok(Json(PermissionEntry::from(perm)))
}

/// `DELETE /api/admin/spaces/:space/permissions/:user_id`
///
/// Remove a user's explicit permission for a space.
/// Requires a system admin or a `space-admin` of this space.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, user_id)): Path<(String, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_space_admin(&state.pool, &auth_user, &space).await?;
    sakka_db::permissions::delete(&state.pool, user_id, &space).await?;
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
    let rows = sakka_db::permissions::list_for_user(&state.pool, user_id).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
}

#[derive(Debug, Serialize)]
pub struct SpaceMemberEntry {
    pub user_id:  i64,
    pub username: String,
    pub role:     String,
}

/// `GET /api/spaces/:space/members`
///
/// List this space's members (username + role). Two audiences: writers
/// (authors/editors/space-admins) enumerate co-members to suggest draft-share
/// recipients; a system admin enumerates any space's roster to administer it
/// (the management surface's role mutations are already `require_space_admin`).
/// Writers are gated by `require_space_write`; a system admin bypasses it here
/// because listing members is administration, not authoring. Scoped to a single
/// space (never the global user roster). The caller is excluded from the result.
pub async fn list_members(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<SpaceMemberEntry>>, ApiError> {
    // System admins administer any space's roster without a per-space write role
    // (require_space_write's no-admin-bypass guards *authoring*, not this read).
    if auth_user.role != "admin" {
        require_space_write(&state.pool, &auth_user, &space).await?;
    }
    let members = sakka_db::permissions::list_members(&state.pool, &space).await?;
    Ok(Json(
        members
            .into_iter()
            .filter(|m| m.user_id != auth_user.id)
            .map(|m| SpaceMemberEntry { user_id: m.user_id, username: m.username, role: m.role })
            .collect(),
    ))
}

#[derive(Deserialize)]
pub struct InviteMemberRequest {
    pub username: String,
    pub role:     String,
}

/// `POST /api/spaces/:space/members`
///
/// Invite a user (by username) to a space at a per-space role — the
/// username-keyed counterpart of `set` (which takes a user_id, used by the
/// system-admin UI). Resolves the username server-side so a space-admin needn't
/// enumerate the user roster. System admin OR space-admin of this space only.
/// Returns the updated member list.
pub async fn invite_member(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(body): Json<InviteMemberRequest>,
) -> Result<Json<Vec<SpaceMemberEntry>>, ApiError> {
    require_space_admin(&state.pool, &auth_user, &space).await?;

    if !matches!(body.role.as_str(), "reader" | "author" | "editor" | "space-admin") {
        return Err(ApiError::bad_request(
            "space permission role must be one of: reader, author, editor, space-admin",
        ));
    }

    let target = sakka_db::users::find_by_username(&state.pool, &body.username)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User '{}' not found", body.username)))?;

    sakka_db::permissions::set(&state.pool, target.id, &space, &body.role).await?;

    // require_space_admin implies require_space_write, so reuse the list path.
    list_members(State(state), Extension(auth_user), Path(space)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser { id, username: "testuser".to_string(), role: "admin".to_string() }
    }

    fn make_non_admin(id: i64) -> AuthUser {
        AuthUser { id, username: "regular".to_string(), role: "author".to_string() }
    }

    async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role).await.unwrap()
    }

    // ---------------------------------------------------------------
    // 1. list_for_space on a space with no permissions → empty vec
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_list_for_space_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;

        let resp = list_for_space(
            State(state),
            Extension(make_auth_user(uid)),
            Path("nonexistent-space".to_string()),
        )
        .await
        .unwrap();

        assert!(resp.0.is_empty());
    }

    // ---------------------------------------------------------------
    // 2. set creates a permission, list confirms it
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_creates_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "alice", sakka_db::users::Role::User).await;

        let entry = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap();

        assert_eq!(entry.0.user_id, target_id);
        assert_eq!(entry.0.space_slug, "tech");
        assert_eq!(entry.0.role, "editor");

        // Confirm via list_for_space
        let list = list_for_space(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        assert_eq!(list.0.len(), 1);
        assert_eq!(list.0[0].user_id, target_id);
        assert_eq!(list.0[0].role, "editor");
    }

    // ---------------------------------------------------------------
    // 2b. set accepts all four locked-model roles
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_accepts_locked_model_roles() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;

        for role in &["reader", "author", "editor", "space-admin"] {
            // Fresh target user per iteration — `set` UPSERTs so we'd see only
            // the final role otherwise, but we want each accepted independently.
            let target_id = create_user(
                &state,
                &format!("u-{role}"),
                sakka_db::users::Role::User,
            ).await;

            let entry = set(
                State(state.clone()),
                Extension(make_auth_user(admin_id)),
                Path(("tech".to_string(), target_id)),
                Json(SetPermission { role: role.to_string() }),
            )
            .await
            .unwrap_or_else(|e| panic!("role '{role}' should be accepted; got {:?}", e));

            assert_eq!(entry.0.role, *role, "role '{role}' should be stored as-is");
        }
    }

    // ---------------------------------------------------------------
    // 3. set with invalid role → 400 Bad Request
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_invalid_role_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "bob", sakka_db::users::Role::User).await;

        for bad_role in &["viewer", "admin", "moderator", "superuser", ""] {
            let err = set(
                State(state.clone()),
                Extension(make_auth_user(admin_id)),
                Path(("tech".to_string(), target_id)),
                Json(SetPermission { role: bad_role.to_string() }),
            )
            .await
            .unwrap_err();

            assert_eq!(err.0, StatusCode::BAD_REQUEST, "role '{bad_role}' should be rejected");
        }
    }

    // ---------------------------------------------------------------
    // 4. set upserts — "author" then "editor", latest wins
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_upserts_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "carol", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "author".to_string() }),
        )
        .await
        .unwrap();

        let updated = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap();

        assert_eq!(updated.0.role, "editor");

        // Confirm only one entry exists
        let list = list_for_space(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        assert_eq!(list.0.len(), 1);
        assert_eq!(list.0[0].role, "editor");
    }

    // ---------------------------------------------------------------
    // 5. delete removes the permission, list is empty after
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_delete_removes_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "dave", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "author".to_string() }),
        )
        .await
        .unwrap();

        let resp = delete(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
        )
        .await
        .unwrap();

        assert_eq!(resp.0["deleted"], serde_json::json!(true));

        let list = list_for_space(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        assert!(list.0.is_empty());
    }

    // ---------------------------------------------------------------
    // 6. list_for_user shows permissions across multiple spaces
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_list_for_user_shows_all_spaces() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "eve", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap();

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("cooking".to_string(), target_id)),
            Json(SetPermission { role: "author".to_string() }),
        )
        .await
        .unwrap();

        let list = list_for_user(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path(target_id),
        )
        .await
        .unwrap();

        assert_eq!(list.0.len(), 2);
        // DB orders by space_slug ASC
        assert_eq!(list.0[0].space_slug, "cooking");
        assert_eq!(list.0[0].role, "author");
        assert_eq!(list.0[1].space_slug, "tech");
        assert_eq!(list.0[1].role, "editor");
    }

    // ---------------------------------------------------------------
    // 7–10. Non-admin callers are rejected with 403 on all endpoints
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_non_admin_rejected_list_for_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = list_for_space(
            State(state),
            Extension(make_non_admin(uid)),
            Path("tech".to_string()),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_non_admin_rejected_set() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = set(
            State(state),
            Extension(make_non_admin(uid)),
            Path(("tech".to_string(), uid)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_non_admin_rejected_delete() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = delete(
            State(state),
            Extension(make_non_admin(uid)),
            Path(("tech".to_string(), uid)),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_non_admin_rejected_list_for_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = list_for_user(
            State(state),
            Extension(make_non_admin(uid)),
            Path(uid),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    // ---------------------------------------------------------------
    // 11–14. Space-admin delegation (M5): a per-space `space-admin` may
    // manage roles in THEIR space, but not others; editors cannot.
    // ---------------------------------------------------------------

    /// Create a user (system role `user`), grant them a per-space role, and
    /// return their id. The per-space row — not the system tier — is what
    /// authorizes here.
    async fn space_member(state: &AppState, username: &str, space: &str, role: &str) -> i64 {
        let uid = create_user(state, username, sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, uid, space, role).await.unwrap();
        uid
    }

    /// An AuthUser with system role `user` (no system privilege).
    fn member_auth(id: i64) -> AuthUser {
        AuthUser { id, username: "member".to_string(), role: "user".to_string() }
    }

    #[tokio::test]
    async fn space_admin_can_manage_own_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;
        let target = create_user(&state, "target", sakka_db::users::Role::User).await;

        // set in own space
        let entry = set(
            State(state.clone()),
            Extension(member_auth(sa)),
            Path(("tech".to_string(), target)),
            Json(SetPermission { role: "author".to_string() }),
        ).await.unwrap();
        assert_eq!(entry.0.role, "author");

        // list own space
        let list = list_for_space(
            State(state.clone()),
            Extension(member_auth(sa)),
            Path("tech".to_string()),
        ).await.unwrap();
        assert!(list.0.iter().any(|p| p.user_id == target && p.role == "author"));

        // delete in own space
        let del = delete(
            State(state),
            Extension(member_auth(sa)),
            Path(("tech".to_string(), target)),
        ).await.unwrap();
        assert_eq!(del.0["deleted"], serde_json::json!(true));
    }

    #[tokio::test]
    async fn space_admin_cannot_manage_other_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;
        let target = create_user(&state, "target", sakka_db::users::Role::User).await;

        let err = set(
            State(state.clone()),
            Extension(member_auth(sa)),
            Path(("cooking".to_string(), target)), // NOT their space
            Json(SetPermission { role: "author".to_string() }),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);

        let err = list_for_space(
            State(state),
            Extension(member_auth(sa)),
            Path("cooking".to_string()),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn per_space_editor_cannot_manage_roles() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // editor (not space-admin) of tech
        let editor = space_member(&state, "ed", "tech", "editor").await;
        let target = create_user(&state, "target", sakka_db::users::Role::User).await;

        let err = set(
            State(state),
            Extension(member_auth(editor)),
            Path(("tech".to_string(), target)),
            Json(SetPermission { role: "author".to_string() }),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn space_admin_cannot_use_cross_space_list_for_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // list_for_user spans all spaces → system-admin only, even for a space-admin.
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        let err = list_for_user(
            State(state),
            Extension(member_auth(sa)),
            Path(sa),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    // ---------------------------------------------------------------
    // 15–16. list_members (draft-share recipient suggestions)
    // ---------------------------------------------------------------

    #[tokio::test]
    async fn list_members_writer_sees_co_members_minus_self() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let author = space_member(&state, "auth", "tech", "author").await;
        space_member(&state, "ed", "tech", "editor").await;
        space_member(&state, "rd", "tech", "reader").await;

        let list = list_members(
            State(state),
            Extension(member_auth(author)),
            Path("tech".to_string()),
        ).await.unwrap();

        let names: Vec<&str> = list.0.iter().map(|m| m.username.as_str()).collect();
        assert!(names.contains(&"ed") && names.contains(&"rd"), "sees co-members; got {names:?}");
        assert!(!names.contains(&"auth"), "excludes self; got {names:?}");
    }

    #[tokio::test]
    async fn list_members_reader_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // a reader is not a writer → cannot enumerate co-members
        let reader = space_member(&state, "rd", "tech", "reader").await;

        let err = list_members(
            State(state),
            Extension(member_auth(reader)),
            Path("tech".to_string()),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn list_members_system_admin_non_member_allowed() {
        // A system admin administering a space they are NOT a member of must be
        // able to enumerate its roster — listing members is administration (the
        // surface's role-change/remove ops are already require_space_admin), not
        // authoring, so it does not need a per-space write role. (require_space_write
        // deliberately withholds *authoring* from non-member admins; this read is
        // not authoring.)
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        space_member(&state, "ed", "tech", "editor").await;
        space_member(&state, "rd", "tech", "reader").await;
        // System admin with no per-space role on 'tech' (make_auth_user → role "admin").
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;

        let list = list_members(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        ).await.unwrap();

        let names: Vec<&str> = list.0.iter().map(|m| m.username.as_str()).collect();
        assert!(
            names.contains(&"ed") && names.contains(&"rd"),
            "system admin enumerates the full roster; got {names:?}",
        );
    }

    // ---------------------------------------------------------------
    // 17–19. invite_member (space-admin invite-by-username)
    // ---------------------------------------------------------------

    #[tokio::test]
    async fn invite_member_space_admin_by_username() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;
        create_user(&state, "newbie", sakka_db::users::Role::User).await;

        let list = invite_member(
            State(state),
            Extension(member_auth(sa)),
            Path("tech".to_string()),
            Json(InviteMemberRequest { username: "newbie".into(), role: "author".into() }),
        ).await.unwrap();
        assert!(
            list.0.iter().any(|m| m.username == "newbie" && m.role == "author"),
            "invited member appears in the returned list",
        );
    }

    #[tokio::test]
    async fn invite_member_unknown_username_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        let err = invite_member(
            State(state),
            Extension(member_auth(sa)),
            Path("tech".to_string()),
            Json(InviteMemberRequest { username: "ghost".into(), role: "author".into() }),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn invite_member_non_space_admin_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // an editor is a writer but NOT a space-admin → cannot invite
        let editor = space_member(&state, "ed", "tech", "editor").await;
        create_user(&state, "newbie", sakka_db::users::Role::User).await;

        let err = invite_member(
            State(state),
            Extension(member_auth(editor)),
            Path("tech".to_string()),
            Json(InviteMemberRequest { username: "newbie".into(), role: "reader".into() }),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }
}
