//! Invitation creation, redemption policy and administrative endpoint tests.

use super::*;
use crate::api::auth::AuthUser;
use tempfile::TempDir;

mod revoke_revocation;

async fn test_headers(state: &AppState, user: &AuthUser) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if user.id != 0
        && sakka_db::users::find_by_id(&state.pool, user.id)
            .await
            .unwrap()
            .is_some()
    {
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, user.id, 3600)
            .await
            .unwrap();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
    }
    headers
}

async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
    let headers = test_headers(&state, &user).await;
    super::create(State(state), Extension(user), headers, Json(payload)).await
}

async fn create_for_space(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(payload): Json<CreateInvitation>,
) -> Result<Json<CreateInvitationResponse>, ApiError> {
    let headers = test_headers(&state, &user).await;
    super::create_for_space(
        State(state),
        Extension(user),
        headers,
        Path(space),
        Json(payload),
    )
    .await
}

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    for slug in ["tech", "cooking"] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug,name) VALUES ($1,$2)",
        ))
        .bind(slug)
        .bind(slug)
        .execute(&pool)
        .await
        .unwrap();
    }
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

fn admin_user(id: i64) -> AuthUser {
    AuthUser {
        id,
        role: "admin".into(),
        username: "admin".into(),
    }
}

/// A user with system role `user` (no system privilege).
fn member_user(id: i64) -> AuthUser {
    AuthUser {
        id,
        role: "user".into(),
        username: "member".into(),
    }
}

/// Create a user (system role `user`), grant them `role` in `space`, return id.
async fn space_member(state: &Arc<AppState>, username: &str, space: &str, role: &str) -> i64 {
    let hash = crate::api::auth_core::hash_password("password12345").unwrap();
    let id = sakka_db::users::create(&state.pool, username, &hash, sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::permissions::set(&state.pool, id, space, role)
        .await
        .unwrap();
    id
}

/// Create a real admin user in the DB and return (user_id, AuthUser).
async fn create_db_admin(state: &Arc<AppState>) -> (i64, AuthUser) {
    let id = sakka_db::users::create(
        &state.pool,
        "admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    (id, admin_user(id))
}

#[tokio::test]
async fn test_create_invitation_returns_token() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, auth) = create_db_admin(&state).await;

    let Json(resp) = create(
        State(state.clone()),
        Extension(auth),
        Json(CreateInvitation {
            email: Some("user@example.com".into()),
            role: Some("user".into()),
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

    assert!(!resp.token.is_empty(), "token must be non-empty");
    assert!(!resp.token_hash.is_empty(), "token_hash must be non-empty");
    assert!(resp.expires_at > 0, "expires_at must be positive");
}

/// Create a site invitation with a stored `invite_ttl_hours` value written
/// straight into the settings table, as a database from before the 1-8760
/// hour bound can hold. Returns the response and the expiry it should have
/// for `hours`, as a range covering the time the call took.
async fn site_invitation_with_stored_lifetime(
    stored: &str,
    hours: i64,
) -> (CreateInvitationResponse, std::ops::RangeInclusive<i64>) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, auth) = create_db_admin(&state).await;
    sakka_db::settings::set(&state.pool, sakka_db::settings::INVITE_TTL_HOURS, stored)
        .await
        .unwrap();
    let before = sakka_content::dates::now_seconds();
    let Json(resp) = create(
        State(state.clone()),
        Extension(auth),
        Json(CreateInvitation {
            email: None,
            role: Some("user".into()),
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
    assert!(
        sakka_db::invitations::find_valid(&state.pool, &resp.token_hash)
            .await
            .unwrap()
            .is_some(),
        "stored {stored}: the new invitation must be usable"
    );
    (resp, before + hours * 3600..=after + hours * 3600)
}

/// A stored lifetime of 0 gives the site invitation one hour instead of an
/// invitation that has already expired.
#[tokio::test]
async fn site_invitation_with_a_stored_zero_lifetime_lasts_one_hour() {
    let (resp, expected) = site_invitation_with_stored_lifetime("0", 1).await;
    assert!(
        expected.contains(&resp.expires_at),
        "expires_at {} is not one hour from now ({expected:?})",
        resp.expires_at
    );
}

/// A huge stored lifetime gives the site invitation one year instead of
/// overflowing the expiry arithmetic.
#[tokio::test]
async fn site_invitation_with_a_huge_stored_lifetime_lasts_one_year() {
    let (resp, expected) = site_invitation_with_stored_lifetime("100000000000000000", 8760).await;
    assert!(
        expected.contains(&resp.expires_at),
        "expires_at {} is not one year from now ({expected:?})",
        resp.expires_at
    );
}

// test_create_requires_admin removed — admin gate moved to enforce_policy
// middleware (Admin label); covered by admin_routes_reject_viewer/author.

#[tokio::test]
async fn test_create_rejects_invalid_role() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = create(
        State(state),
        Extension(admin_user(1)),
        Json(CreateInvitation {
            email: None,
            role: Some("superuser".into()),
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
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_create_rejects_invalid_theme() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = create(
        State(state),
        Extension(admin_user(1)),
        Json(CreateInvitation {
            email: None,
            role: None,
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: None,
            theme: Some("nonexistent".into()),
            message: None,
        }),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_list_returns_created_invitations() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, auth) = create_db_admin(&state).await;

    // Create two invitations
    for email in ["a@b.com", "c@d.com"] {
        let _ = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateInvitation {
                email: Some(email.into()),
                role: None,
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
    }

    let Json(resp) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationParams {
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();

    assert_eq!(resp.invitations.len(), 2);
    assert_eq!(resp.counts.active, 2);
}

#[tokio::test]
async fn test_revoke_deletes_invitation() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, auth) = create_db_admin(&state).await;

    let Json(created) = create(
        State(state.clone()),
        Extension(auth.clone()),
        Json(CreateInvitation {
            email: Some("revoke@test.com".into()),
            role: None,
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

    // Revoke it
    let status = revoke(
        State(state.clone()),
        Extension(admin_user(0)),
        HeaderMap::new(),
        Path(created.token_hash.clone()),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusCode::NO_CONTENT);

    // List should now be empty
    let Json(resp) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationParams {
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(resp.invitations.len(), 0);
}

#[tokio::test]
async fn test_revoke_nonexistent_returns_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = revoke(
        State(state),
        Extension(admin_user(0)),
        HeaderMap::new(),
        Path("nonexistent_hash".into()),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_create_rejects_scope_without_value() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = create(
        State(state),
        Extension(admin_user(1)),
        Json(CreateInvitation {
            email: None,
            role: None,
            identity_type: None,
            identity_value: None,
            scope_type: Some("space".into()),
            scope_value: None,
            max_uses: None,
            theme: None,
            message: None,
        }),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_create_rejects_identity_type_without_value() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = create(
        State(state),
        Extension(admin_user(1)),
        Json(CreateInvitation {
            email: None,
            role: None,
            identity_type: Some("email".into()),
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
    .unwrap_or_else(|| panic!("should be rejected"));

    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

mod space;

#[tokio::test]
async fn instance_list_includes_redeemers() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (admin_id, auth) = create_db_admin(&state).await;

    // Create an invite and record a redemption against it.
    let Json(created) = create(
        State(state.clone()),
        Extension(auth.clone()),
        Json(CreateInvitation {
            email: None,
            role: None,
            identity_type: None,
            identity_value: None,
            scope_type: None,
            scope_value: None,
            max_uses: Some(5),
            theme: None,
            message: None,
        }),
    )
    .await
    .unwrap();
    sakka_db::invitations::record_redemption(&state.pool, &created.token_hash, admin_id, None)
        .await
        .unwrap();

    let Json(resp) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationParams {
            limit: None,
            offset: None,
        }),
    )
    .await
    .unwrap();

    let entry = resp
        .invitations
        .iter()
        .find(|i| i.token_hash == created.token_hash)
        .unwrap();
    assert_eq!(
        entry.redeemers.len(),
        1,
        "redeemed-by populated for oversight"
    );
    assert_eq!(entry.redeemers[0].username, "admin");
}

#[tokio::test]
async fn space_revoke_refuses_cross_space_invite() {
    // SECURITY §12.4 — revoking a "cooking"-scoped invite via the "tech" path
    // returns 404 (scope mismatch, handler-level IDOR protection).
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    sakka_db::invitations::create(
        &state.pool,
        &sakka_db::invitations::CreateParams {
            token_hash: "cook_del",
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

    let err = revoke_for_space(
        State(state.clone()),
        Extension(admin_user(0)),
        HeaderMap::new(),
        Path(("tech".to_string(), "cook_del".to_string())),
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("must refuse cross-space revoke"));
    assert_eq!(
        err.0,
        StatusCode::NOT_FOUND,
        "out-of-scope invite is 404, not revealed"
    );
    // The cooking invite must still exist.
    assert!(
        sakka_db::invitations::find_valid(&state.pool, "cook_del")
            .await
            .unwrap()
            .is_some()
    );
}

// ── pagination clamp (negative limit must not disable the cap) ─────────
//
// `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
// negative-LIMIT-means-unbounded behavior.

#[tokio::test]
async fn instance_list_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    for i in 0..5u8 {
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &format!("inst_inv_{i}"),
                email: None,
                role: "author",
                invited_by: None,
                issuer: sakka_db::invitations::Issuer::GlobalToken,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: "site",
                scope_value: None,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();
    }

    let Json(resp) = list(
        State(state),
        Extension(admin_user(0)),
        Query(PaginationParams {
            limit: Some(-1),
            offset: Some(-1),
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.invitations.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
    // Unlike list_for_space's page-scoped counts, this handler's `counts`
    // comes from count_by_status() — an independent COUNT(*) over the
    // whole table, no LIMIT. It must report the true totals regardless
    // of how the page itself got clamped.
    assert_eq!(
        resp.counts.active, 5,
        "counts is a page-independent aggregate and must report the true total"
    );
    assert_eq!(resp.counts.used, 0);
    assert_eq!(resp.counts.expired, 0);
}

#[tokio::test]
async fn space_list_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    for i in 0..5u8 {
        sakka_db::invitations::create(
            &state.pool,
            &sakka_db::invitations::CreateParams {
                token_hash: &format!("space_inv_{i}"),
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
    }

    let Json(resp) = list_for_space(
        State(state),
        Path("tech".to_string()),
        Query(PaginationParams {
            limit: Some(-1),
            offset: Some(-1),
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        resp.invitations.len(),
        1,
        "negative limit must clamp to the floor (1), not disable the cap"
    );
}
