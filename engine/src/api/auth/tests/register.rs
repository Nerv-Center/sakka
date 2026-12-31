//! Registration: bootstrap setup, open registration, invitations and
//! input validation.

use super::*;

// --- register ---

#[tokio::test]
async fn test_register_bootstrap_first_user_becomes_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // registration_open is 'false' by default — bootstrap must bypass it

    let resp = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "first_admin".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap();
    let auth = auth_response_from(resp).await;
    assert_eq!(auth.user.username, "first_admin");
    assert_eq!(auth.user.role, "admin");
}

#[tokio::test]
async fn test_register_bootstrap_rejects_non_localhost() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // No users yet — bootstrap mode. Non-loopback IP must be rejected.
    let err = register(
        State(state),
        crate::api::origin_from("203.0.113.5"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "remote_attacker".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_register_bootstrap_requires_setup_token_in_production() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    write_test_config(tmp.path(), false, None);

    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "first_admin".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_register_bootstrap_accepts_valid_setup_token_remotely() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    write_test_config(tmp.path(), false, Some("setup-secret-token"));

    let resp = register(
        State(state),
        crate::api::origin_from("203.0.113.5"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "token_admin".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: Some("setup-secret-token".to_string()),
            email: None,
        }),
    )
    .await
    .unwrap();
    let auth = auth_response_from(resp).await;
    assert_eq!(auth.user.username, "token_admin");
    assert_eq!(auth.user.role, "admin");

    let config = SiteConfig::load(tmp.path()).unwrap();
    assert!(
        config.setup_token_hash.is_none(),
        "setup token must be removed after use"
    );
}

#[tokio::test]
async fn concurrent_bootstrap_requests_create_only_one_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    write_test_config(tmp.path(), false, Some("single-use-setup-token"));

    let request = |state: Arc<AppState>, username: &str| {
        register(
            State(state),
            crate::api::origin_from("203.0.113.5"),
            axum::http::HeaderMap::new(),
            Json(RegisterRequest {
                username: username.to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: Some("single-use-setup-token".to_string()),
                email: None,
            }),
        )
    };

    let (first, second) = tokio::join!(
        request(state.clone(), "bootstrap-race-a"),
        request(state.clone(), "bootstrap-race-b"),
    );

    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    let rejected = if let Err(err) = first {
        err
    } else {
        second.unwrap_err()
    };
    assert_eq!(rejected.0, StatusCode::CONFLICT);

    let users = sakka_db::users::list(&state.pool).await.unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].role, "admin");
}

#[tokio::test]
async fn test_bootstrap_status_localhost_sees_truth() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // No users — localhost should see needs_setup: true
    let Json(body) = bootstrap_status(
        State(state.clone()),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Extension(crate::api::auth_quota::AttemptBudget(10)),
        HeaderMap::new(),
        Query(BootstrapQuery::default()),
    )
    .await
    .unwrap();
    assert!(body.needs_setup);

    // After creating a user — localhost should see needs_setup: false
    register_user(state.clone(), "admin", "adminpass12345").await;
    let Json(body2) = bootstrap_status(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Extension(crate::api::auth_quota::AttemptBudget(10)),
        HeaderMap::new(),
        Query(BootstrapQuery::default()),
    )
    .await
    .unwrap();
    assert!(!body2.needs_setup);
}

#[tokio::test]
async fn test_bootstrap_status_remote_always_false() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // No users — but remote callers must not learn this
    let Json(body) = bootstrap_status(
        State(state),
        Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
        Extension(crate::api::auth_quota::AttemptBudget(10)),
        HeaderMap::new(),
        Query(BootstrapQuery::default()),
    )
    .await
    .unwrap();
    assert!(!body.needs_setup);
}

#[tokio::test]
async fn test_bootstrap_status_requires_valid_setup_token_in_production() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    write_test_config(tmp.path(), false, Some("setup-secret-token"));

    let Json(no_token) = bootstrap_status(
        State(state.clone()),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Extension(crate::api::auth_quota::AttemptBudget(10)),
        HeaderMap::new(),
        Query(BootstrapQuery::default()),
    )
    .await
    .unwrap();
    assert!(!no_token.needs_setup);
    let mut headers = HeaderMap::new();
    headers.insert(
        SETUP_TOKEN_HEADER,
        HeaderValue::from_static("setup-secret-token"),
    );

    let Json(valid_token) = bootstrap_status(
        State(state),
        Extension(crate::api::ClientIp(Some("203.0.113.5".to_string()))),
        Extension(crate::api::auth_quota::AttemptBudget(10)),
        headers,
        Query(BootstrapQuery::default()),
    )
    .await
    .unwrap();
    assert!(valid_token.needs_setup);
}

#[tokio::test]
async fn test_register_when_open() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Create a first user to get past bootstrap
    register_user(state.clone(), "admin", "adminpass12345").await;
    // registration_open is already set to true by register_user helper

    let resp = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "newuser".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(auth_response_from(resp).await.user.username, "newuser");
}

#[tokio::test]
async fn test_register_when_closed_no_invitation() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Create admin to exit bootstrap mode (registration_open stays false)
    let pool = state.pool.clone();
    let ph = hash_password("adminpass12345").unwrap();
    sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
        .await
        .unwrap();

    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "hacker".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_register_with_valid_invitation() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let pool = state.pool.clone();

    // Create admin to exit bootstrap
    let ph = hash_password("adminpass12345").unwrap();
    let admin_id = sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
        .await
        .unwrap();

    // Create invitation
    let raw_token = "invitation-raw-token-12345";
    let hash = sha256_hex(raw_token);
    sakka_db::invitations::create(
        &pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &hash,
            email: None,
            role: "editor",
            invited_by: Some(admin_id),
            issuer: sakka_db::invitations::Issuer::User,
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

    let resp = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "invited".to_string(),
            password: "password12345".to_string(),
            invitation_token: Some(raw_token.to_string()),
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(auth_response_from(resp).await.user.role, "editor");

    // Invitation must be consumed
    assert!(
        sakka_db::invitations::find_valid(&pool, &hash)
            .await
            .unwrap()
            .is_none(),
        "invitation must be marked used"
    );
}

#[tokio::test]
async fn test_register_duplicate_username() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "taken", "password12345").await;

    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "taken".to_string(),
            password: "anotherpassword".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn is_unique_violation_classifies_duplicate_username() {
    // The exact error behind the registration 500: a second user INSERT with
    // a taken username. is_unique_violation must classify it, so the handler
    // maps the TOCTOU race to a clean 409 instead of a 500.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    sakka_db::users::create(
        &state.pool,
        "dupe",
        "$argon2id$hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let err = sakka_db::users::create(
        &state.pool,
        "dupe",
        "$argon2id$hash2",
        sakka_db::users::Role::User,
    )
    .await
    .expect_err("a duplicate username must error");
    assert!(
        sakka_db::is_unique_violation(&err),
        "duplicate-username error must be classified as a unique violation: {err:?}",
    );
}

#[tokio::test]
async fn test_register_password_too_short() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "newuser".to_string(),
            password: "short".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

// --- input validation ---

#[tokio::test]
async fn test_register_username_too_short() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "ab".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_register_username_too_long() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "a".repeat(65),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_register_username_invalid_chars() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Unicode lookalike (Cyrillic 'а') must be rejected.
    for bad in &["us er", "us@er", "us/er", "аdmin", "us\0er"] {
        let err = register(
            State(state.clone()),
            crate::api::origin_from("127.0.0.1"),
            axum::http::HeaderMap::new(),
            Json(RegisterRequest {
                username: bad.to_string(),
                password: "password12345".to_string(),
                invitation_token: None,
                setup_token: None,
                email: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            err.0,
            StatusCode::BAD_REQUEST,
            "expected rejection of '{bad}'"
        );
    }
}

#[tokio::test]
async fn test_register_password_too_long() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // 257 chars — one over the 256-char limit.
    let err = register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: "newuser".to_string(),
            password: "p".repeat(257),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::BAD_REQUEST);
}

// --- Space-scoped invite grants per-space role + redemption audit ---

/// Register a user via an optional invitation token and return the
/// AuthResponse. Uses loopback IP and assumes a first user has already been
/// created (so bootstrap mode is off). If no admin exists yet (user_count=0),
/// the caller is responsible for setting up state correctly.
async fn register_with_invite(
    state: Arc<AppState>,
    username: &str,
    invitation_token: Option<&str>,
) -> Result<axum::response::Response, ApiError> {
    register(
        State(state),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(RegisterRequest {
            username: username.to_string(),
            password: "password12345".to_string(),
            invitation_token: invitation_token.map(str::to_string),
            setup_token: None,
            email: None,
        }),
    )
    .await
}

#[tokio::test]
async fn space_scoped_invite_grants_per_space_role_and_logs_redemption() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let pool = state.pool.clone();

    // Create an admin so we are out of bootstrap mode.
    let ph = hash_password("adminpass12345").unwrap();
    sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
        .await
        .unwrap();

    // A space-scoped invite for "tech" at role "author" (created directly).
    // Redemption rechecks that the space still exists.
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "tech", "public").await;
    let raw = "redeem-raw-token-abc";
    let hash = sha256_hex(raw);
    sakka_db::invitations::create(
        &pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &hash,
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

    // Register a new user redeeming that invite.
    let resp = register_with_invite(state.clone(), "newjoiner", Some(raw))
        .await
        .expect("registration with a valid space invite succeeds");
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let auth: AuthResponse = serde_json::from_slice(&body).unwrap();
    let new_user_id = auth.user.id;

    // 1. Per-space role granted from the invite scope.
    let perm = sakka_db::permissions::get(&pool, new_user_id, "tech")
        .await
        .unwrap()
        .expect("a per-space row must be granted");
    assert_eq!(perm.role, "author");

    // 2. Redemption recorded with the redeemer identity.
    let redemptions = sakka_db::invitations::list_redemptions(&pool, &hash)
        .await
        .unwrap();
    assert_eq!(redemptions.len(), 1);
    assert_eq!(redemptions[0].user_id, new_user_id);

    // 3. An invite.redeem audit row links creator-invite-redeemer.
    let audit = sakka_db::audit::list(&pool, 20, 0).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|r| r.action == sakka_db::audit::actions::INVITE_REDEEM
                && r.user_id == Some(new_user_id)
                && r.resource_id.as_deref() == Some(hash.as_str())),
        "an invite.redeem audit row must link the redeemer to the invite"
    );
}

#[tokio::test]
async fn non_space_invite_does_not_create_stray_space_grant() {
    // A site-scoped invite must NOT create any space_permissions row.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let pool = state.pool.clone();

    // Create admin to exit bootstrap mode.
    let ph = hash_password("adminpass12345").unwrap();
    sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
        .await
        .unwrap();

    let raw = "site-invite-token-xyz";
    let hash = sha256_hex(raw);
    sakka_db::invitations::create(
        &pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &hash,
            email: None,
            role: "editor",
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

    let resp = register_with_invite(state.clone(), "sitejoiner", Some(raw))
        .await
        .expect("registration with a site invite succeeds");
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let auth: AuthResponse = serde_json::from_slice(&body).unwrap();
    let new_user_id = auth.user.id;

    // No stray space grant.
    let perms = sakka_db::permissions::list_for_user(&pool, new_user_id)
        .await
        .unwrap();
    assert!(
        perms.is_empty(),
        "site-scoped invite must not create any space_permissions row; got: {perms:?}"
    );
}

#[tokio::test]
async fn concurrent_registrations_cannot_redeem_one_invitation_twice() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let pool = state.pool.clone();

    let ph = hash_password("adminpass12345").unwrap();
    sakka_db::users::create(&pool, "admin", &ph, sakka_db::users::Role::Admin)
        .await
        .unwrap();

    let raw = "single-use-race-token";
    let hash = sha256_hex(raw);
    sakka_db::invitations::create(
        &pool,
        &sakka_db::invitations::CreateParams {
            token_hash: &hash,
            email: None,
            role: "admin",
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

    let (first, second) = tokio::join!(
        register_with_invite(state.clone(), "race-admin-a", Some(raw)),
        register_with_invite(state.clone(), "race-admin-b", Some(raw)),
    );

    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    let rejected = if let Err(err) = first {
        err
    } else {
        second.unwrap_err()
    };
    assert_eq!(rejected.0, StatusCode::FORBIDDEN);

    let users = sakka_db::users::list(&pool).await.unwrap();
    let race_admins = users
        .iter()
        .filter(|user| matches!(user.username.as_str(), "race-admin-a" | "race-admin-b"))
        .collect::<Vec<_>>();
    assert_eq!(race_admins.len(), 1);
    assert_eq!(race_admins[0].role, "admin");

    let invitation = sakka_db::invitations::find_by_token_hash(&pool, &hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(invitation.use_count, 1);
    let redemptions = sakka_db::invitations::list_redemptions(&pool, &hash)
        .await
        .unwrap();
    assert_eq!(redemptions.len(), 1);
    assert_eq!(redemptions[0].user_id, race_admins[0].id);
}
