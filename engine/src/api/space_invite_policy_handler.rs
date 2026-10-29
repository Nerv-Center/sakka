//! `PUT /api/admin/spaces/:space/invite-policy` — instance-admin control over
//! a space's per-space invite delegation ceiling.
//!
//! The ceiling (`space.<slug>.role_ceiling`, cascade default "editor" — see
//! `sakka_db::settings::invite_role_ceiling`) binds every path that can grant
//! a per-space role: a direct permission PUT
//! (`permissions_handler::check_role_ceiling`) and an invite token
//! (`invitations_handler::create_for_space`) both enforce it, for every
//! caller including a system admin (see `capability_matrix_test.rs`'s
//! delegation-ceiling row). Previously the ceiling itself could only be
//! raised by writing `sakka_db::settings::set` directly; this endpoint gives
//! instance admins an HTTP surface for it instead.
//!
//! `AuthLevel::Admin` rejects unauthorized requests at admission. The write
//! also checks the presenting credential and current admin role in its
//! transaction, so a held request cannot outlive demotion. A space-admin of
//! the target space cannot raise the ceiling without the site admin role.
//!
//! Raising the anti-escalation ceiling is a security-significant action with
//! siblings that all leave a trace
//! (`permissions_handler::update_role`'s `ROLE_CHANGE`, `settings_scoped.rs`'s
//! `SETTINGS_UPDATE`/`SPACE_UPDATE`); this one is no different.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json, http::HeaderMap};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::ApiError;

#[cfg(test)]
mod inflight_tests;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetInvitePolicy {
    pub role_ceiling: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct InvitePolicyResponse {
    pub role_ceiling: String,
}

/// `GET /api/admin/spaces/:space/invite-policy`
///
/// Returns the effective ceiling after applying the per-space override,
/// instance default, and built-in fallback cascade.
pub async fn get_invite_policy(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
) -> Result<Json<InvitePolicyResponse>, ApiError> {
    sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{space}' not found")))?;

    Ok(Json(InvitePolicyResponse {
        role_ceiling: sakka_db::settings::invite_role_ceiling(&state.pool, &space).await,
    }))
}

/// `PUT /api/admin/spaces/:space/invite-policy`
///
/// Sets the per-space override for this space's invite role ceiling. 404s on
/// an unknown space. `role_ceiling` must be a real per-space role at or below
/// `space-admin` — reader/author/editor/space-admin — validated by reusing
/// `sakka_db::settings::role_at_or_below` (the same vocabulary every
/// ceiling-bound grant path already checks against) rather than a separately
/// hardcoded role list, so any system role (`admin`/`user`) or unrecognized
/// string 400s. Audits the write as `audit::actions::SPACE_CEILING_UPDATE`
/// against the space, mirroring `update_role`'s `ROLE_CHANGE` shape for the
/// system-tier equivalent — actor, space, and the new ceiling value, so a
/// compromised admin account can't raise the escalation cap invisibly.
pub async fn set_invite_policy(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(space): Path<String>,
    Json(payload): Json<SetInvitePolicy>,
) -> Result<Json<InvitePolicyResponse>, ApiError> {
    sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{space}' not found")))?;

    // role_at_or_below("space-admin") is true for exactly the four real
    // per-space roles (their rank is <= space-admin's rank by construction)
    // and false for anything else — system roles, typos, empty strings.
    if !sakka_db::settings::role_at_or_below(&payload.role_ceiling, "space-admin") {
        return Err(ApiError::bad_request(format!(
            "invalid role_ceiling '{}': must be one of reader, author, editor, space-admin",
            payload.role_ceiling
        )));
    }

    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, false)
            .await?;
    if !writer.can_administer_space(auth_user.id, &space).await? {
        return Err(ApiError::not_found("Space not found"));
    }
    writer
        .set(
            &sakka_db::settings::space_invite_key(&space, "role_ceiling"),
            &payload.role_ceiling,
        )
        .await?;
    writer.commit().await?;

    let detail = format!("role_ceiling set to {}", payload.role_ceiling);
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SPACE_CEILING_UPDATE,
        Some("space"),
        Some(&space),
        Some(&detail),
        None,
    )
    .await;

    Ok(Json(InvitePolicyResponse {
        role_ceiling: payload.role_ceiling,
    }))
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

    async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role)
            .await
            .unwrap()
    }

    async fn auth_headers(state: &AppState, user_id: i64) -> HeaderMap {
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, user_id, 3600)
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        headers
    }

    fn admin_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            username: "admin".into(),
            role: "admin".into(),
        }
    }

    /// Insert a minimal real row into the `spaces` table — required because
    /// this handler 404s on a space that doesn't exist there (unlike the
    /// grant paths it gates, which only read settings/permissions keyed by
    /// slug and never check `spaces` itself).
    async fn insert_space(state: &Arc<AppState>, slug: &str) {
        let row = sakka_db::spaces::SpaceRow {
            slug: slug.to_string(),
            name: slug.to_string(),
            description: None,
            theme: None,
            space_type: "wiki".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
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
        };
        sakka_db::spaces::insert(&state.pool, &row).await.unwrap();
    }

    // ---------------------------------------------------------------
    // Admission (Admin vs SpaceAdmin, non-admin rejection) is enforced by
    // enforce_policy. The handler also checks current authority in the write
    // transaction. Admission properties are
    // covered by the auth_enforcement sweep
    // (admin_routes_reject_viewer/_author/admin_routes_accept_admin) and by
    // capability_matrix_test.rs::matrix_space_admin_reaches_no_instance_route,
    // which both iterate every Admin-classified ROUTE_POLICIES entry
    // automatically now that this route is registered as one.
    // ---------------------------------------------------------------

    #[tokio::test]
    async fn bad_role_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        insert_space(&state, "tech").await;
        let admin = create_user(&state, "admin1", sakka_db::users::Role::Admin).await;

        for bad_role in &["admin", "user", "viewer", "superuser", ""] {
            let err = set_invite_policy(
                State(state.clone()),
                Extension(admin_user(admin)),
                HeaderMap::new(),
                Path("tech".to_string()),
                Json(SetInvitePolicy {
                    role_ceiling: bad_role.to_string(),
                }),
            )
            .await
            .err()
            .unwrap_or_else(|| panic!("role_ceiling '{bad_role}' should be rejected"));
            assert_eq!(
                err.0,
                StatusCode::BAD_REQUEST,
                "role_ceiling '{bad_role}' should be 400"
            );
        }
    }

    #[tokio::test]
    async fn unknown_space_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin = create_user(&state, "admin1", sakka_db::users::Role::Admin).await;

        let err = set_invite_policy(
            State(state),
            Extension(admin_user(admin)),
            HeaderMap::new(),
            Path("ghost-space".to_string()),
            Json(SetInvitePolicy {
                role_ceiling: "editor".into(),
            }),
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("unknown space must 404"));
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    /// Parity with `permissions_handler::set_allows_space_admin_at_raised_ceiling`:
    /// this endpoint is now the sanctioned, HTTP-reachable way to raise a
    /// space's ceiling. Prove it actually unblocks a real grant path (not
    /// just that the setting round-trips) — red-first, through the direct
    /// permission PUT that `check_role_ceiling` gates.
    #[tokio::test]
    async fn raises_ceiling_and_unblocks_direct_grant() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        insert_space(&state, "tech").await;
        let admin = create_user(&state, "admin1", sakka_db::users::Role::Admin).await;
        let target = create_user(&state, "climber", sakka_db::users::Role::User).await;

        // RED: default ceiling ("editor") refuses a space-admin grant.
        let err = crate::api::permissions_handler::set(
            State(state.clone()),
            Extension(admin_user(0)),
            axum::http::HeaderMap::new(),
            Path(("tech".to_string(), target)),
            Json(crate::api::permissions_handler::SetPermission {
                role: "space-admin".into(),
            }),
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("space-admin grant above the default ceiling must be rejected"));
        assert_eq!(
            err.0,
            StatusCode::FORBIDDEN,
            "red: grant must 403 before the ceiling is raised"
        );

        // Raise tech's ceiling through THIS endpoint.
        let Json(resp) = set_invite_policy(
            State(state.clone()),
            Extension(admin_user(admin)),
            auth_headers(&state, admin).await,
            Path("tech".to_string()),
            Json(SetInvitePolicy {
                role_ceiling: "space-admin".into(),
            }),
        )
        .await
        .expect("valid role_ceiling on a real space succeeds");
        assert_eq!(resp.role_ceiling, "space-admin");

        // GREEN: the identical grant now succeeds.
        let entry = crate::api::permissions_handler::set(
            State(state),
            Extension(admin_user(0)),
            axum::http::HeaderMap::new(),
            Path(("tech".to_string(), target)),
            Json(crate::api::permissions_handler::SetPermission {
                role: "space-admin".into(),
            }),
        )
        .await
        .expect("raised ceiling admits the grant");
        assert_eq!(entry.0.role, "space-admin");
    }

    #[tokio::test]
    async fn current_site_admin_with_private_space_membership_can_raise_ceiling() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        insert_space(&state, "private-proof").await;
        let mut space = sakka_db::spaces::get(&state.pool, "private-proof")
            .await
            .unwrap()
            .unwrap();
        space.visibility = "private".parse().unwrap();
        sakka_db::spaces::update(&state.pool, "private-proof", &space)
            .await
            .unwrap();
        let admin = create_user(&state, "private-admin", sakka_db::users::Role::Admin).await;
        sakka_db::permissions::set(&state.pool, admin, "private-proof", "space-admin")
            .await
            .unwrap();
        let headers = auth_headers(&state, admin).await;

        let Json(response) = set_invite_policy(
            State(state),
            Extension(admin_user(admin)),
            headers,
            Path("private-proof".to_string()),
            Json(SetInvitePolicy {
                role_ceiling: "space-admin".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.role_ceiling, "space-admin");
    }

    /// M1 (security review): the anti-escalation ceiling raise must leave an
    /// audit trace — actor, space, and the new value — matching
    /// `users_handler::update_role`'s `ROLE_CHANGE` shape for the
    /// system-tier equivalent. Without this, a compromised admin session
    /// could raise a space's ceiling invisibly while the follow-on grant it
    /// unlocks is still logged.
    #[tokio::test]
    async fn raise_writes_audit_entry() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        insert_space(&state, "tech").await;
        let admin = create_user(&state, "auditor", sakka_db::users::Role::Admin).await;

        let Json(_) = set_invite_policy(
            State(state.clone()),
            Extension(admin_user(admin)),
            auth_headers(&state, admin).await,
            Path("tech".to_string()),
            Json(SetInvitePolicy {
                role_ceiling: "space-admin".into(),
            }),
        )
        .await
        .expect("valid raise succeeds");

        let entries = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
        let entry = entries
            .iter()
            .find(|e| e.action == sakka_db::audit::actions::SPACE_CEILING_UPDATE)
            .expect("a SPACE_CEILING_UPDATE audit row must exist");
        assert_eq!(entry.user_id, Some(admin), "actor recorded");
        assert_eq!(entry.resource_type.as_deref(), Some("space"));
        assert_eq!(
            entry.resource_id.as_deref(),
            Some("tech"),
            "resource_id names the space"
        );
        let detail = entry.detail.as_deref().unwrap_or("");
        assert!(
            detail.contains("space-admin"),
            "detail names the new ceiling: {detail}"
        );
    }
}
