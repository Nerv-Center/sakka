use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::responses::DeletedFlag;
use super::{ApiError, require_space_write};

#[cfg(test)]
mod grant_race_tests;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PermissionEntry {
    pub user_id: i64,
    pub space_slug: String,
    /// The raw `space_permissions.role` column value. Not modeled as a closed
    /// enum: unlike `MySpacePermission.role` (which is normalized through
    /// `SpaceRole::from_str`), this is a direct passthrough, and
    /// `SpaceRole::from_str`'s own "legacy values" handling documents that
    /// pre-4-tier rows carrying `"admin"` may still exist in an un-migrated
    /// database. A closed union here would reject those rows at the frontend
    /// contract boundary instead of just displaying them.
    pub role: String,
}

impl From<sakka_db::permissions::SpacePermission> for PermissionEntry {
    fn from(p: sakka_db::permissions::SpacePermission) -> Self {
        PermissionEntry {
            user_id: p.user_id,
            space_slug: p.space_slug,
            role: p.role,
        }
    }
}

#[derive(Deserialize)]
pub struct SetPermission {
    pub role: String,
}

/// Enforce the space's delegation role ceiling on a direct grant — the SAME
/// check the invite-token path applies (`invitations_handler::create_for_space`
/// via `settings::role_at_or_below`): per-space override -> global default ->
/// "editor". Applies to every caller, exactly like the invite path; an
/// instance admin who needs a higher grant raises the space's
/// `space.{slug}.role_ceiling` setting first. Without this, the ceiling would
/// only bind invitations while `set`/`invite_member` handed out any role.
async fn check_role_ceiling(state: &AppState, space: &str, role: &str) -> Result<(), ApiError> {
    let ceiling = sakka_db::settings::invite_role_ceiling(&state.pool, space).await;
    if !sakka_db::settings::role_at_or_below(role, &ceiling) {
        return Err(ApiError::forbidden(format!(
            "role '{role}' exceeds this space's role ceiling ('{ceiling}')"
        )));
    }
    Ok(())
}

/// `GET /api/admin/spaces/:space/permissions`
///
/// List all users who have an explicit permission entry for this space.
/// Requires a system admin or a `space-admin` of this space.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    let rows = sakka_db::permissions::list_for_space(&state.pool, &space).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
}

/// `PUT /api/admin/spaces/:space/permissions/:user_id`
///
/// Set (or replace) a user's role in a space (reader/author/editor/space-admin).
/// Requires a system admin or a `space-admin` of this space. The role is
/// additionally capped by the space's delegation ceiling (see below) — a
/// direct grant must not exceed what an invitation could confer.
pub async fn set(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path((space, user_id)): Path<(String, i64)>,
    Json(payload): Json<SetPermission>,
) -> Result<Json<PermissionEntry>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    // Per the locked RBAC model: reader < author < editor < space-admin.
    // Old values 'editor'/'author' kept; new model adds 'reader' and 'space-admin'.
    if !matches!(
        payload.role.as_str(),
        "reader" | "author" | "editor" | "space-admin"
    ) {
        return Err(ApiError::bad_request(
            "space permission role must be one of: reader, author, editor, space-admin",
        ));
    }

    check_role_ceiling(&state, &space, &payload.role).await?;

    let hash = super::presented_credential_hash(&headers, state.is_https);
    let actor = grant_actor(&auth_user, hash.as_deref())?;
    if !sakka_db::permissions::set_authorized(&state.pool, actor, user_id, &space, &payload.role)
        .await?
    {
        return Err(ApiError::forbidden("space administration revoked"));
    }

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
    headers: HeaderMap,
    Path((space, user_id)): Path<(String, i64)>,
) -> Result<Json<DeletedFlag>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let hash = super::presented_credential_hash(&headers, state.is_https);
    let actor = grant_actor(&auth_user, hash.as_deref())?;
    if !sakka_db::permissions::delete_authorized(&state.pool, actor, user_id, &space).await? {
        return Err(ApiError::forbidden("space administration revoked"));
    }
    Ok(Json(DeletedFlag { deleted: true }))
}

fn grant_actor<'a>(
    user: &AuthUser,
    presented_hash: Option<&'a str>,
) -> Result<sakka_db::grant_authority::GrantActor<'a>, ApiError> {
    if user.id == 0 {
        return Ok(sakka_db::grant_authority::GrantActor::GlobalToken);
    }
    let presenting_hash = presented_hash.ok_or_else(|| {
        ApiError(
            axum::http::StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )
    })?;
    Ok(sakka_db::grant_authority::GrantActor::Personal {
        user_id: user.id,
        presenting_hash,
    })
}

/// `GET /api/admin/users/:id/permissions`
///
/// List all space permissions for a user.
pub async fn list_for_user(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(user_id): Path<i64>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    let rows = sakka_db::permissions::list_for_user(&state.pool, user_id).await?;
    let memberships: std::collections::HashSet<_> =
        sakka_db::permissions::list_for_user(&state.pool, user.id)
            .await?
            .into_iter()
            .filter(|permission| {
                crate::api::access::SpaceRole::from_str(&permission.role).is_some()
            })
            .map(|permission| permission.space_slug)
            .collect();
    let visible: std::collections::HashSet<_> = sakka_db::spaces::list(&state.pool)
        .await?
        .into_iter()
        .filter(|space| {
            space.visibility.is_readable_without_role() || memberships.contains(&space.slug)
        })
        .map(|space| space.slug)
        .collect();
    Ok(Json(
        rows.into_iter()
            .filter(|row| visible.contains(&row.space_slug))
            .map(PermissionEntry::from)
            .collect(),
    ))
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpaceMemberEntry {
    pub user_id: i64,
    pub username: String,
    /// Same raw-passthrough caveat as `PermissionEntry.role` — see its
    /// doc comment.
    pub role: String,
}

/// `GET /api/spaces/:space/members`
///
/// List co-members for writers. Instance admins may also administer public
/// rosters; private spaces require explicit write authority. Includes the caller.
pub async fn list_members(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<SpaceMemberEntry>>, ApiError> {
    crate::api::access::require_space_read(&state, Some(&auth_user), &space).await?;
    let private = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .is_some_and(|space| !space.visibility.is_readable_without_role());
    if auth_user.role != "admin" || private {
        require_space_write(&state.pool, &auth_user, &space).await?;
    }
    let members = sakka_db::permissions::list_members(&state.pool, &space).await?;
    Ok(Json(
        members
            .into_iter()
            .map(|m| SpaceMemberEntry {
                user_id: m.user_id,
                username: m.username,
                role: m.role,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
pub struct InviteMemberRequest {
    pub username: String,
    pub role: String,
}

/// `POST /api/spaces/:space/members`
///
/// Invite a user (by username) to a space at a per-space role — the
/// username-keyed counterpart of `set` (which takes a user_id, used by the
/// system-admin UI). Resolves the username server-side so a space-admin needn't
/// enumerate the user roster. System admin OR space-admin of this space only;
/// the role is capped by the space's delegation ceiling, same as `set` and the
/// invite-token path. Returns the updated member list.
pub async fn invite_member(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(space): Path<String>,
    Json(body): Json<InviteMemberRequest>,
) -> Result<Json<Vec<SpaceMemberEntry>>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    if !matches!(
        body.role.as_str(),
        "reader" | "author" | "editor" | "space-admin"
    ) {
        return Err(ApiError::bad_request(
            "space permission role must be one of: reader, author, editor, space-admin",
        ));
    }

    check_role_ceiling(&state, &space, &body.role).await?;

    let target = sakka_db::users::find_by_username(&state.pool, &body.username)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User '{}' not found", body.username)))?;

    let hash = super::presented_credential_hash(&headers, state.is_https);
    let actor = grant_actor(&auth_user, hash.as_deref())?;
    if !sakka_db::permissions::set_authorized(&state.pool, actor, target.id, &space, &body.role)
        .await?
    {
        return Err(ApiError::forbidden("space administration revoked"));
    }

    // require_space_admin implies require_space_write, so reuse the list path.
    list_members(State(state), Extension(auth_user), Path(space)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tempfile::TempDir;

    async fn set(
        state: State<Arc<AppState>>,
        path: Path<(String, i64)>,
        payload: Json<SetPermission>,
    ) -> Result<Json<PermissionEntry>, ApiError> {
        super::set(
            state,
            Extension(make_auth_user(0)),
            HeaderMap::new(),
            path,
            payload,
        )
        .await
    }

    async fn delete(
        state: State<Arc<AppState>>,
        path: Path<(String, i64)>,
    ) -> Result<Json<DeletedFlag>, ApiError> {
        super::delete(state, Extension(make_auth_user(0)), HeaderMap::new(), path).await
    }

    async fn invite_member(
        state: State<Arc<AppState>>,
        actor: Extension<AuthUser>,
        path: Path<String>,
        payload: Json<InviteMemberRequest>,
    ) -> Result<Json<Vec<SpaceMemberEntry>>, ApiError> {
        let session = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &session, actor.id, 3600).await?;
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            format!("sakka_session={session}").parse().unwrap(),
        );
        super::invite_member(state, actor, headers, path, payload).await
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        for slug in ["tech", "cooking"] {
            crate::api::posts::tests::create_public_space_in_db(&pool, slug).await;
        }
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            username: "testuser".to_string(),
            role: "admin".to_string(),
        }
    }

    async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role)
            .await
            .unwrap()
    }

    // ---------------------------------------------------------------
    // 1. list_for_space on a space with no permissions → empty vec
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_list_for_space_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let resp = list_for_space(State(state), Path("nonexistent-space".to_string()))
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
        let target_id = create_user(&state, "alice", sakka_db::users::Role::User).await;

        let entry = set(
            State(state.clone()),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission {
                role: "editor".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(entry.0.user_id, target_id);
        assert_eq!(entry.0.space_slug, "tech");
        assert_eq!(entry.0.role, "editor");

        // Confirm via list_for_space
        let list = list_for_space(State(state), Path("tech".to_string()))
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

        // The delegation ceiling gates how HIGH a grant may go (see the
        // ceiling tests below). Raise it so every enum value is admissible
        // here and this test keeps exercising pure role-string validation.
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_invite_key("tech", "role_ceiling"),
            "space-admin",
        )
        .await
        .unwrap();

        for role in &["reader", "author", "editor", "space-admin"] {
            // Fresh target user per iteration — `set` UPSERTs so we'd see only
            // the final role otherwise, but we want each accepted independently.
            let target_id =
                create_user(&state, &format!("u-{role}"), sakka_db::users::Role::User).await;

            let entry = set(
                State(state.clone()),
                Path(("tech".to_string(), target_id)),
                Json(SetPermission {
                    role: role.to_string(),
                }),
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
        let target_id = create_user(&state, "bob", sakka_db::users::Role::User).await;

        for bad_role in &["viewer", "admin", "moderator", "superuser", ""] {
            let err = set(
                State(state.clone()),
                Path(("tech".to_string(), target_id)),
                Json(SetPermission {
                    role: bad_role.to_string(),
                }),
            )
            .await
            .unwrap_err();

            assert_eq!(
                err.0,
                StatusCode::BAD_REQUEST,
                "role '{bad_role}' should be rejected"
            );
        }
    }

    // ---------------------------------------------------------------
    // 4. set upserts — "author" then "editor", latest wins
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_upserts_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let target_id = create_user(&state, "carol", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission {
                role: "author".to_string(),
            }),
        )
        .await
        .unwrap();

        let updated = set(
            State(state.clone()),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission {
                role: "editor".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(updated.0.role, "editor");

        // Confirm only one entry exists
        let list = list_for_space(State(state), Path("tech".to_string()))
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
        let target_id = create_user(&state, "dave", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission {
                role: "author".to_string(),
            }),
        )
        .await
        .unwrap();

        let resp = delete(State(state.clone()), Path(("tech".to_string(), target_id)))
            .await
            .unwrap();

        assert!(resp.0.deleted);

        let list = list_for_space(State(state), Path("tech".to_string()))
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
        let _admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "eve", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission {
                role: "editor".to_string(),
            }),
        )
        .await
        .unwrap();

        let _ = set(
            State(state.clone()),
            Path(("cooking".to_string(), target_id)),
            Json(SetPermission {
                role: "author".to_string(),
            }),
        )
        .await
        .unwrap();

        let list = list_for_user(
            State(state),
            Extension(make_auth_user(target_id)),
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
    // list_for_space / set / delete / list_for_user no longer carry
    // handler-level gates — the enforce_policy middleware enforces
    // SpaceAdmin (space routes) and Admin (GET /admin/users/{id}/permissions).
    // Behavioral rejection lives in the auth_enforcement suite
    // (space_routes_reject_non_member, admin_routes_reject_viewer/_author)
    // and the rbac_http_test integration suite.
    // ---------------------------------------------------------------

    // ---------------------------------------------------------------
    // 11–14. Space-admin delegation: a per-space `space-admin` may
    // manage roles in THEIR space, but not others; editors cannot.
    // ---------------------------------------------------------------

    /// Create a user (system role `user`), grant them a per-space role, and
    /// return their id. The per-space row — not the system tier — is what
    /// authorizes here.
    async fn space_member(state: &AppState, username: &str, space: &str, role: &str) -> i64 {
        let uid = create_user(state, username, sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, uid, space, role)
            .await
            .unwrap();
        uid
    }

    /// An AuthUser with system role `user` (no system privilege).
    fn member_auth(id: i64) -> AuthUser {
        AuthUser {
            id,
            username: "member".to_string(),
            role: "user".to_string(),
        }
    }

    #[tokio::test]
    async fn space_admin_can_manage_own_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let target = create_user(&state, "target", sakka_db::users::Role::User).await;

        // set in own space
        let entry = set(
            State(state.clone()),
            Path(("tech".to_string(), target)),
            Json(SetPermission {
                role: "author".to_string(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(entry.0.role, "author");

        // list own space
        let list = list_for_space(State(state.clone()), Path("tech".to_string()))
            .await
            .unwrap();
        assert!(
            list.0
                .iter()
                .any(|p| p.user_id == target && p.role == "author")
        );

        // delete in own space
        let del = delete(State(state), Path(("tech".to_string(), target)))
            .await
            .unwrap();
        assert!(del.0.deleted);
    }

    // space_admin_cannot_manage_other_space and per_space_editor_cannot_manage_roles
    // previously tested the handler-level require_space_admin gate, which is now
    // enforced by the enforce_policy middleware (SpaceAdmin). Those rejection
    // scenarios are exercised in the rbac_http_test integration suite.

    #[tokio::test]
    async fn list_for_user_returns_all_space_permissions() {
        // gate-level enforcement moved to enforce_policy middleware
        // (Admin); direct-call rejection is covered by admin_routes_reject_viewer/author.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;

        let list = list_for_user(State(state), Extension(member_auth(sa)), Path(sa))
            .await
            .unwrap();
        // sa has one permission entry in 'tech'.
        assert_eq!(list.0.len(), 1);
    }

    // ---------------------------------------------------------------
    // 15–16. list_members (the space roster)
    // ---------------------------------------------------------------

    #[tokio::test]
    async fn list_members_writer_sees_the_whole_roster() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let author = space_member(&state, "auth", "tech", "author").await;
        space_member(&state, "ed", "tech", "editor").await;
        space_member(&state, "rd", "tech", "reader").await;

        let list = list_members(
            State(state),
            Extension(member_auth(author)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        let names: Vec<&str> = list.0.iter().map(|m| m.username.as_str()).collect();
        assert!(
            names.contains(&"ed") && names.contains(&"rd"),
            "sees co-members; got {names:?}"
        );
        assert!(
            names.contains(&"auth"),
            "includes the caller; got {names:?}"
        );
        assert_eq!(names.len(), 3, "one entry per member; got {names:?}");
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
        )
        .await
        .unwrap_err();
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
        )
        .await
        .unwrap();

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
            Json(InviteMemberRequest {
                username: "newbie".into(),
                role: "author".into(),
            }),
        )
        .await
        .unwrap();
        assert!(
            list.0
                .iter()
                .any(|m| m.username == "newbie" && m.role == "author"),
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
            Json(InviteMemberRequest {
                username: "ghost".into(),
                role: "author".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    // ---------------------------------------------------------------
    // 20–22. Delegation role ceiling on direct grants: `set` and
    // `invite_member` enforce the same per-space ceiling as the
    // invite-token path (`invitations_handler::create_for_space`) —
    // default "editor"; an instance admin may raise it per space via
    // the `space.{slug}.role_ceiling` setting. Without this, a
    // space-admin blocked from *inviting* at space-admin could simply
    // grant the same role directly.
    // ---------------------------------------------------------------

    #[tokio::test]
    async fn set_rejects_role_above_ceiling() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let target = create_user(&state, "climber", sakka_db::users::Role::User).await;

        // Default ceiling is `editor` — a space-admin grant must be refused…
        let err = set(
            State(state.clone()),
            Path(("tech".to_string(), target)),
            Json(SetPermission {
                role: "space-admin".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            err.0,
            StatusCode::FORBIDDEN,
            "space-admin grant above the editor ceiling must be 403"
        );

        // …and must not have persisted anything.
        assert!(
            sakka_db::permissions::get(&state.pool, target, "tech")
                .await
                .unwrap()
                .is_none(),
            "rejected grant must not persist",
        );

        // A grant at the ceiling still succeeds.
        let entry = set(
            State(state),
            Path(("tech".to_string(), target)),
            Json(SetPermission {
                role: "editor".to_string(),
            }),
        )
        .await
        .expect("editor grant at the ceiling succeeds");
        assert_eq!(entry.0.role, "editor");
    }

    #[tokio::test]
    async fn invite_member_rejects_role_above_ceiling() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let sa = space_member(&state, "sa", "tech", "space-admin").await;
        create_user(&state, "newbie", sakka_db::users::Role::User).await;

        let err = invite_member(
            State(state.clone()),
            Extension(member_auth(sa)),
            Path("tech".to_string()),
            Json(InviteMemberRequest {
                username: "newbie".into(),
                role: "space-admin".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            err.0,
            StatusCode::FORBIDDEN,
            "space-admin invite above the editor ceiling must be 403"
        );

        let list = invite_member(
            State(state),
            Extension(member_auth(sa)),
            Path("tech".to_string()),
            Json(InviteMemberRequest {
                username: "newbie".into(),
                role: "editor".into(),
            }),
        )
        .await
        .expect("editor invite at the ceiling succeeds");
        assert!(
            list.0
                .iter()
                .any(|m| m.username == "newbie" && m.role == "editor"),
            "at-ceiling invite lands in the member list",
        );
    }

    #[tokio::test]
    async fn set_allows_space_admin_at_raised_ceiling() {
        // Parity with the invite path: once an instance admin raises the
        // space's ceiling, a space-admin grant goes through.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let target = create_user(&state, "promoted", sakka_db::users::Role::User).await;
        sakka_db::settings::set(
            &state.pool,
            &sakka_db::settings::space_invite_key("tech", "role_ceiling"),
            "space-admin",
        )
        .await
        .unwrap();

        let entry = set(
            State(state),
            Path(("tech".to_string(), target)),
            Json(SetPermission {
                role: "space-admin".to_string(),
            }),
        )
        .await
        .expect("raised ceiling admits space-admin");
        assert_eq!(entry.0.role, "space-admin");
    }
}
