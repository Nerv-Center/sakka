//! Space-scoped invitation behavior tests.

use super::*;

#[tokio::test]
async fn space_create_forces_scope_to_path_ignoring_client_value() {
    // SECURITY §12.1 — IDOR: a space-admin of "tech" passes scope_value="cooking";
    // the server must overwrite it with the path "tech".
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;

    let Json(resp) = create_for_space(
        State(state.clone()),
        Extension(member_user(sa)),
        Path("tech".to_string()),
        Json(CreateInvitation {
            email: None,
            role: Some("author".into()),
            identity_type: None,
            identity_value: None,
            scope_type: Some("space".into()),
            scope_value: Some("cooking".into()), // attacker tries another space
            max_uses: None,
            theme: None,
            message: None,
        }),
    )
    .await
    .expect("space-admin within ceiling should succeed");

    // Read the persisted invite back: scope must be the path, not "cooking".
    let inv = sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
        .await
        .unwrap()
        .expect("invite exists");
    assert_eq!(inv.scope_type, "space");
    assert_eq!(
        inv.scope_value.as_deref(),
        Some("tech"),
        "scope_value MUST be forced to the path space, not the client value"
    );
}

#[tokio::test]
async fn space_create_rejects_system_role() {
    // SECURITY §12.2 — privilege escalation: a space-admin must not mint an
    // invite carrying a system role (admin/user).
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;

    for sys_role in ["admin", "user"] {
        let err = create_for_space(
            State(state.clone()),
            Extension(member_user(sa)),
            Path("tech".to_string()),
            Json(CreateInvitation {
                email: None,
                role: Some(sys_role.into()),
                identity_type: None,
                identity_value: None,
                scope_type: None,
                scope_value: None,
                max_uses: None,
                theme: None,
                message: None,
            }),
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("system role must be rejected"));
        assert_eq!(
            err.0,
            StatusCode::FORBIDDEN,
            "system role '{sys_role}' must be 403"
        );
    }
}

#[tokio::test]
async fn space_create_rejects_role_above_default_ceiling() {
    // SECURITY §12.2 — default ceiling is editor; space-admin invite is rejected.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;

    let err = create_for_space(
        State(state.clone()),
        Extension(member_user(sa)),
        Path("tech".to_string()),
        Json(CreateInvitation {
            email: None,
            role: Some("space-admin".into()),
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        }),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("space-admin role above editor ceiling must be rejected"));
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn space_create_allows_role_at_raised_ceiling() {
    // An instance admin raises tech's ceiling to space-admin; now it's allowed.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;
    sakka_db::settings::set(
        &state.pool,
        &sakka_db::settings::space_invite_key("tech", "role_ceiling"),
        "space-admin",
    )
    .await
    .unwrap();

    let Json(resp) = create_for_space(
        State(state.clone()),
        Extension(member_user(sa)),
        Path("tech".to_string()),
        Json(CreateInvitation {
            email: None,
            role: Some("space-admin".into()),
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        }),
    )
    .await
    .expect("at raised ceiling, space-admin invite succeeds");
    let inv = sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv.role, "space-admin");
}

#[tokio::test]
async fn space_create_writes_audit_row() {
    // SECURITY Pillar 2 — creation is logged with creator, space, role, target.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;

    let _ = create_for_space(
        State(state.clone()),
        Extension(member_user(sa)),
        Path("tech".to_string()),
        Json(CreateInvitation {
            email: Some("invitee@example.com".into()),
            role: Some("author".into()),
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: Some("welcome".into()),
        }),
    )
    .await
    .expect("create ok");

    let rows = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = rows
        .iter()
        .find(|r| r.action == sakka_db::audit::actions::INVITE_CREATE)
        .expect("an invite.create audit row must exist");
    assert_eq!(entry.user_id, Some(sa), "creator recorded");
    assert_eq!(entry.resource_type.as_deref(), Some("invitation"));
    let detail = entry.detail.as_deref().unwrap_or("");
    assert!(detail.contains("tech"), "detail names the space: {detail}");
    assert!(detail.contains("author"), "detail names the role: {detail}");
    assert!(
        detail.contains("invitee@example.com"),
        "detail names the target: {detail}"
    );
}

#[tokio::test]
async fn space_create_clamps_max_uses_and_ttl_to_caps() {
    // SECURITY §12.3 — caps bound the blast radius.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;
    // Tight caps: max 3 uses, 24h TTL.
    sakka_db::settings::set(&state.pool, sakka_db::settings::INVITE_MAX_USES_CAP, "3")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::INVITE_TTL_CAP_HOURS, "24")
        .await
        .unwrap();

    let before = sakka_content::dates::now_seconds();
    let Json(resp) = create_for_space(
        State(state.clone()),
        Extension(member_user(sa)),
        Path("tech".to_string()),
        Json(CreateInvitation {
            email: None,
            role: Some("author".into()),
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: Some(9999), // way over the cap
            theme: None,
            message: None,
        }),
    )
    .await
    .expect("succeeds but clamped");

    let inv = sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inv.max_uses, 3, "max_uses clamped down to the cap");
    // expires_at must be within ~24h (cap), not the default 72h.
    let ttl = resp.expires_at - before;
    assert!(
        ttl <= 24 * 3600 + 5,
        "TTL clamped to the 24h cap, got {ttl}s"
    );
    assert!(ttl > 23 * 3600, "TTL should be near the cap, got {ttl}s");
}

/// A stored invite lifetime too large for `i64` (saved before the 1-8760
/// hour bound existed) gives a space invitation the space's cap, instead of
/// wrapping negative and leaving it one hour.
#[tokio::test]
async fn space_invitation_with_a_huge_stored_lifetime_gets_the_cap() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let sa = space_member(&state, "sa", "tech", "space-admin").await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::INVITE_TTL_HOURS,
        &u64::MAX.to_string(),
    )
    .await
    .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::INVITE_TTL_CAP_HOURS, "48")
        .await
        .unwrap();

    let before = sakka_content::dates::now_seconds();
    let Json(resp) = create_for_space(
        State(state.clone()),
        Extension(member_user(sa)),
        Path("tech".to_string()),
        Json(CreateInvitation {
            email: None,
            role: Some("author".into()),
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        }),
    )
    .await
    .unwrap();
    let after = sakka_content::dates::now_seconds();

    let cap = 48 * 3600;
    assert!(
        (before + cap..=after + cap).contains(&resp.expires_at),
        "expires_at {} is not the 48-hour cap from now ({}..={})",
        resp.expires_at,
        before + cap,
        after + cap
    );
}

#[tokio::test]
async fn space_list_returns_only_this_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // One tech invite, one cooking invite (created directly in DB).
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: "tech_inv",
            email: None,
            role: "author",
            invited_by: None,
            issuer: sakka_db::invitations::Issuer::GlobalToken,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "space",
            scope_value: Some("tech"),
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: "cook_inv",
            email: None,
            role: "author",
            invited_by: None,
            issuer: sakka_db::invitations::Issuer::GlobalToken,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "space",
            scope_value: Some("cooking"),
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();

    let Json(resp) = list_for_space(
        State(state.clone()),
        Path("tech".to_string()),
        Query(PaginationParams {
            limit: None,
            offset: None,
        }),
    )
    .await
    .expect("space-admin can list own space");

    assert_eq!(resp.invitations.len(), 1, "only the tech invite");
    assert_eq!(resp.invitations[0].token_hash, "tech_inv");
}

// space_list_rejected_for_other_space_admin previously tested the handler-level
// require_space_admin gate. That gate now lives in the enforce_policy middleware
// (SpaceAdmin). Cross-space rejection is covered by the rbac_http_test suite.

#[tokio::test]
async fn space_revoke_deletes_own_space_invite() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: "tech_del",
            email: None,
            role: "author",
            invited_by: None,
            issuer: sakka_db::invitations::Issuer::GlobalToken,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "space",
            scope_value: Some("tech"),
            max_uses: 1,
            theme: None,
            message: None,
        },
    )
    .await
    .unwrap();

    let status = revoke_for_space(
        State(state.clone()),
        Extension(admin_user(0)),
        HeaderMap::new(),
        Path(("tech".to_string(), "tech_del".to_string())),
    )
    .await
    .expect("revoke own-space invite");
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        sakka_db::invitations::find_valid(&state.pool, "tech_del")
            .await
            .unwrap()
            .is_none()
    );
}
