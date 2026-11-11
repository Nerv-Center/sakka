use super::*;
use tempfile::TempDir;
mod lsp;
mod registration;

#[test]
fn admin_wan_mfa_floor_upgrades_only_admin_optional_nonlocal() {
    use MacDecision::{Allow, Deny};
    use MfaRequirement::{Exempt, Optional, Required};
    use sakka_auth::NetworkZone::{Lan, Local, Wan};

    // The floor: an admin on a non-local zone is forced to Required from
    // BOTH the default Optional AND an explicit Exempt — on Wan AND Lan — so
    // an admin can't reach a non-local surface single-factor.
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Optional), "admin", Wan),
        Allow(Required)
    );
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Optional), "admin", Lan),
        Allow(Required)
    );
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Exempt), "admin", Wan),
        Allow(Required)
    );
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Exempt), "admin", Lan),
        Allow(Required)
    );
    // Local admin keeps the policy's requirement (the localhost setup path).
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Optional), "admin", Local),
        Allow(Optional)
    );
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Exempt), "admin", Local),
        Allow(Exempt)
    );
    // Non-admin roles are untouched on any zone — the floor is admin-only.
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Optional), "user", Wan),
        Allow(Optional)
    );
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Exempt), "user", Wan),
        Allow(Exempt)
    );
    // Already-Required and Deny pass through unchanged.
    assert_eq!(
        enforce_admin_wan_mfa(Allow(Required), "admin", Wan),
        Allow(Required)
    );
    assert_eq!(enforce_admin_wan_mfa(Deny, "admin", Wan), Deny);
}

/// Extract AuthResponse from an axum::response::Response body.
async fn auth_response_from(resp: axum::response::Response) -> AuthResponse {
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn write_test_config(tmp: &std::path::Path, dev_mode: bool, setup_token: Option<&str>) {
    let setup_hash = setup_token.map(|token| hash_password(token).unwrap());
    let config = SiteConfig {
        title: "Test Site".into(),
        base_url: "http://localhost:8080".into(),
        description: None,
        default_theme: None,
        homepage_theme: None,
        api_token_hash: None,
        setup_token_hash: setup_hash,
        instance_host: None,
        trusted_proxies: Vec::new(),
        posts_per_page: None,
        locale: None,
        date_format: None,
        headers: Default::default(),
        git: Default::default(),
        media: Default::default(),
        hooks: Default::default(),
        editor: Default::default(),
        default_license: None,
        default_visibility: None,
        icon: None,
        snippets: Vec::new(),
        oidc: Vec::new(),
        footer_text: None,
        admin_bar_style: None,
        show_license_footer: true,
        show_license_badge: true,
        nav_links: Vec::new(),
        nav_pages: Vec::new(),
        logo_url: String::new(),
        logo_position: String::new(),
        logo_size: String::new(),
        show_title: true,
        security: Default::default(),
        monitoring: Default::default(),
        server: sakka_content::config::ServerConfig { dev_mode },
    };
    config.save(tmp).unwrap();
}

async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    write_test_config(tmp, true, None);
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

/// Write a theme directory containing only `tokens.json` (the scaffold
/// vanilla-base tokens) under `<tmp>/themes/<slug>/`, returning the
/// `themes` dir. No `theme.toml`, so the manifest default is empty.
fn write_tokens_theme(tmp: &std::path::Path, slug: &str) -> std::path::PathBuf {
    let themes = tmp.join("themes");
    let theme_dir = themes.join(slug);
    std::fs::create_dir_all(&theme_dir).unwrap();
    let tokens_json = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scaffold/themes/vanilla-base/tokens.json"
    ));
    std::fs::write(theme_dir.join("tokens.json"), tokens_json).unwrap();
    themes
}

#[tokio::test]
async fn auth_card_style_defaults_to_glass() {
    let pool = sakka_db::test_support::pool().await;
    // No `style/bg_effects` config row → the documented default.
    assert_eq!(
        auth_card_style(&pool, "vanilla-base").await,
        "glass-default"
    );
}

#[tokio::test]
async fn auth_card_style_reads_stored_value() {
    let pool = sakka_db::test_support::pool().await;
    sakka_db::theme_configs::set(
        &pool,
        "vanilla-base",
        "style",
        "bg_effects",
        &serde_json::json!({ "_cardStyle": "solid-mondrian" }),
    )
    .await
    .unwrap();
    assert_eq!(
        auth_card_style(&pool, "vanilla-base").await,
        "solid-mondrian"
    );
}

#[test]
fn theme_token_css_emits_root_block() {
    let tmp = TempDir::new().unwrap();
    let themes = write_tokens_theme(tmp.path(), "vanilla-base");
    let css = theme_token_css(&themes, "vanilla-base");
    assert!(
        css.contains(":root"),
        "must emit a :root token block; got:\n{css}"
    );
    assert!(
        css.contains("--"),
        "must emit at least one CSS custom property"
    );
}

#[test]
fn theme_token_css_empty_when_no_tokens() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    std::fs::create_dir_all(themes.join("ghost")).unwrap();
    assert_eq!(
        theme_token_css(&themes, "ghost"),
        "",
        "missing tokens.json → empty string"
    );
}

/// The login/invite endpoints both return a four-field envelope; the
/// frontend `AuthShell` relies on all four keys being present.
#[tokio::test]
async fn auth_theme_envelope_has_all_fields() {
    let tmp = TempDir::new().unwrap();
    write_tokens_theme(tmp.path(), "vanilla-base");
    let pool = sakka_db::test_support::pool().await;
    let env = auth_theme(&pool, tmp.path(), "login").await;

    assert_eq!(env.theme, "vanilla-base");
    assert_eq!(env.card_style, "glass-default");
    assert!(
        env.tokens.contains(":root"),
        "tokens must carry the resolved :root block",
    );
    // No background config + no theme.toml → effect resolves to None.
    assert!(
        env.effect.is_none(),
        "effect must be None when no background is configured"
    );

    // Pin the wire guarantee itself, not just the Rust-side Option: a plain
    // Option<T> field (no skip_serializing_if) always serializes its key,
    // emitting `null` rather than omitting "effect" — the frontend
    // `AuthShell` relies on the key always being present.
    let wire = serde_json::to_value(&env).unwrap();
    assert!(
        wire.get("effect").is_some(),
        "effect key must always be present on the wire"
    );
    assert!(wire["effect"].is_null());
}

async fn register_user(state: Arc<AppState>, username: &str, password: &str) -> AuthResponse {
    // Enable open registration in settings
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();

    // Use loopback IP — bootstrap requires localhost, and subsequent
    // calls go through the registration_open path (also fine with loopback).
    let resp = register(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(RegisterRequest {
            username: username.to_string(),
            password: password.to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .unwrap();
    auth_response_from(resp).await
}

// --- login ---

#[tokio::test]
async fn test_login_success() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let _auth = register_user(state.clone(), "alice", "hunter2hunter2").await;

    let resp = login(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(LoginRequest {
            username: "alice".to_string(),
            password: "hunter2hunter2".to_string(),
        }),
    )
    .await
    .unwrap();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["user"]["username"], "alice");
    assert!(!v["token"].as_str().unwrap_or("").is_empty());
}

#[tokio::test]
async fn test_login_wrong_password() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "bob", "correctpassword123").await;

    let err = login(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(LoginRequest {
            username: "bob".to_string(),
            password: "wrongpassword".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_login_nonexistent_user() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let err = login(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(LoginRequest {
            username: "nobody".to_string(),
            password: "somepassword".to_string(),
        }),
    )
    .await
    .unwrap_err();
    // Same error as wrong password — no user enumeration
    assert_eq!(err.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_login_totp_user_returns_202() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let auth = register_user(state.clone(), "mfauser", "hunter2hunter2").await;

    // Enrol TOTP for this user
    sakka_db::totp::set_secret(&state.pool, auth.user.id, "JBSWY3DPEHPK3PXP")
        .await
        .unwrap();

    let resp = login(
        State(state.clone()),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(LoginRequest {
            username: "mfauser".to_string(),
            password: "hunter2hunter2".to_string(),
        }),
    )
    .await
    .unwrap()
    .into_response();

    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let body = axum::body::to_bytes(resp.into_body(), 512).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["needs_totp"], serde_json::json!(true));
    let mfa_token = json["mfa_token"].as_str().unwrap();
    assert!(!mfa_token.is_empty());

    // The MFA token must be stored in state
    assert!(state.mfa_pending.lock().await.contains_key(mfa_token));

    // No session must have been created yet
    assert!(
        sakka_db::sessions::find_for_user(&state.pool, mfa_token)
            .await
            .unwrap()
            .is_none(),
        "session must not be created before TOTP verification"
    );
}

// --- logout ---

#[tokio::test]
async fn test_logout_invalidates_session() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let auth = register_user(state.clone(), "carol", "password12345").await;
    let token = auth.token.clone();

    // Session must be valid before logout
    assert!(
        sakka_db::sessions::find_for_user(&state.pool, &token)
            .await
            .unwrap()
            .is_some()
    );

    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
    logout(State(state.clone()), headers).await;

    // Session must be gone after logout
    assert!(
        sakka_db::sessions::find_for_user(&state.pool, &token)
            .await
            .unwrap()
            .is_none()
    );
}

// --- me ---

#[tokio::test]
async fn test_me_returns_current_user() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let auth = register_user(state.clone(), "diana", "password12345").await;

    let auth_user = AuthUser {
        id: auth.user.id,
        username: auth.user.username.clone(),
        role: auth.user.role.clone(),
    };

    let resp = me(State(state), Extension(auth_user)).await.unwrap();
    assert_eq!(resp.0.username, "diana");
    assert_eq!(resp.0.id, auth.user.id);
}

mod state_maps;

// --- MAC enforcement ---

#[tokio::test]
async fn test_mac_denies_wan_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "admin", "password12345").await;

    let config = sakka_auth::mac::MacConfig {
        roles: std::collections::HashMap::from([(
            "admin".to_string(),
            sakka_auth::mac::ZonePolicies {
                wan: sakka_auth::mac::ZonePolicy {
                    allowed: false,
                    mfa: sakka_auth::mac::MfaRequirement::Optional,
                },
                ..Default::default()
            },
        )]),
        users: std::collections::HashMap::new(),
    };
    sakka_db::mac::save_config(&state.pool, &config)
        .await
        .unwrap();

    let err = login(
        State(state),
        Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
        Json(LoginRequest {
            username: "admin".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_mac_requires_mfa_not_enrolled() {
    // MFA required on WAN but not enrolled — hard block.
    // Initial setup must happen via localhost where MFA is Exempt.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "admin", "password12345").await;

    let config = sakka_auth::mac::MacConfig {
        roles: std::collections::HashMap::from([(
            "admin".to_string(),
            sakka_auth::mac::ZonePolicies {
                wan: sakka_auth::mac::ZonePolicy {
                    allowed: true,
                    mfa: sakka_auth::mac::MfaRequirement::Required,
                },
                ..Default::default()
            },
        )]),
        users: std::collections::HashMap::new(),
    };
    sakka_db::mac::save_config(&state.pool, &config)
        .await
        .unwrap();

    let err = login(
        State(state),
        Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
        Json(LoginRequest {
            username: "admin".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_mac_default_allows_localhost() {
    // Default MAC + admin from localhost — should succeed (no MFA needed).
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "admin", "password12345").await;

    let resp = login(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(LoginRequest {
            username: "admin".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await;
    assert!(resp.is_ok(), "default MAC should allow localhost logins");
}

#[tokio::test]
async fn test_mac_default_blocks_admin_wan_without_mfa() {
    // Default MAC upgrades admin to MFA Required — WAN without MFA is blocked.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "admin", "password12345").await;

    let err = login(
        State(state),
        Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
        Json(LoginRequest {
            username: "admin".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_mac_admin_wan_with_mfa_gets_202() {
    // Admin + WAN + MFA enrolled — should get 202 (TOTP challenge), not 403.
    // This proves WAN access works when MFA is properly set up.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "admin", "password12345").await;

    // Enroll TOTP for admin (user_id = 1)
    sakka_db::totp::set_secret(&state.pool, 1, "JBSWY3DPEHPK3PXP")
        .await
        .unwrap();

    let resp = login(
        State(state),
        Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
        Json(LoginRequest {
            username: "admin".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .unwrap();
    // 202 = MFA challenge issued (not 200, not 403)
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn test_mac_admin_wan_exempt_is_floored_to_required() {
    // An admin setting MFA to Exempt on WAN does NOT get an override: the
    // admin-WAN MFA floor forces Required, so a non-enrolled admin is hard-
    // blocked over the WAN despite the Exempt policy. (Enrolment happens over
    // localhost, where the floor lifts.) This is the "never weaken" invariant.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    register_user(state.clone(), "admin", "password12345").await;

    let config = sakka_auth::mac::MacConfig {
        roles: std::collections::HashMap::from([(
            "admin".to_string(),
            sakka_auth::mac::ZonePolicies {
                wan: sakka_auth::mac::ZonePolicy {
                    allowed: true,
                    mfa: sakka_auth::mac::MfaRequirement::Exempt,
                },
                ..Default::default()
            },
        )]),
        users: std::collections::HashMap::new(),
    };
    sakka_db::mac::save_config(&state.pool, &config)
        .await
        .unwrap();

    let err = login(
        State(state),
        Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
        Json(LoginRequest {
            username: "admin".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .expect_err("admin+WAN+Exempt must be floored to Required and blocked without TOTP");
    assert_eq!(err.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_mac_non_admin_wan_no_mfa_allowed() {
    // Non-admin (author) + WAN + no MFA — should succeed.
    // Only admin role gets the MFA upgrade.
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // First user is admin
    register_user(state.clone(), "admin", "password12345").await;
    // Second user is author (default for non-first)
    register_user(state.clone(), "writer", "password12345").await;

    let resp = login(
        State(state),
        Extension(crate::api::ClientIp(Some("8.8.8.8".to_string()))),
        Json(LoginRequest {
            username: "writer".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

// --- Security regression tests ---

/// The hardcoded default "sakka-default-share-secret" that was
/// publicly visible in the source code must never be accepted.
/// This is a compile-time check: grep for the string in production code.
#[test]
fn security_share_secret_hardcoded_default_removed() {
    // The old fallback was: .unwrap_or("sakka-default-share-secret")
    // Verify it no longer exists in the cookie/share token code paths
    let source = include_str!("../post_access_handler.rs");
    assert!(
        !source.contains("sakka-default-share-secret"),
        "post_access_handler.rs must not contain the hardcoded default share secret"
    );
    let source = include_str!("../posts.rs");
    assert!(
        !source.contains(r#"unwrap_or("sakka-default-share-secret")"#),
        "posts.rs must not use the hardcoded default share secret as a fallback"
    );
}

/// Login response must set a HttpOnly session cookie.
#[tokio::test]
async fn security_login_sets_session_cookie() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let _auth = register_user(state.clone(), "cookie_user", "password12345").await;

    let resp = login(
        State(state),
        Extension(crate::api::ClientIp(Some("127.0.0.1".to_string()))),
        Json(LoginRequest {
            username: "cookie_user".to_string(),
            password: "password12345".to_string(),
        }),
    )
    .await
    .unwrap();

    let cookie = resp
        .headers()
        .get("set-cookie")
        .expect("login response must include Set-Cookie header")
        .to_str()
        .unwrap();
    assert!(
        cookie.starts_with("sakka_session="),
        "cookie must be named sakka_session"
    );
    assert!(cookie.contains("HttpOnly"), "cookie must be HttpOnly");
    assert!(
        cookie.contains("SameSite=Strict"),
        "cookie must be SameSite=Strict"
    );
    assert!(cookie.contains("Path=/"), "cookie must be scoped to /");
}

/// Logout must clear the session cookie with Max-Age=0.
#[tokio::test]
async fn security_logout_clears_cookie() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let auth = register_user(state.clone(), "logout_user", "password12345").await;

    // Logout via cookie (not Bearer) to test the new path
    let mut headers = HeaderMap::new();
    headers.insert(
        "cookie",
        format!("sakka_session={}", auth.token).parse().unwrap(),
    );
    let resp = logout(State(state.clone()), headers).await.into_response();

    let cookie = resp
        .headers()
        .get("set-cookie")
        .expect("logout must include Set-Cookie header to clear cookie")
        .to_str()
        .unwrap();
    assert!(
        cookie.contains("Max-Age=0"),
        "logout cookie must expire immediately"
    );

    // Session must actually be deleted from DB
    assert!(
        sakka_db::sessions::find_for_user(&state.pool, &auth.token)
            .await
            .unwrap()
            .is_none(),
        "session must be deleted from DB after cookie-based logout"
    );
}

mod backoff;

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn validate_username_never_panics(s in "\\PC*") {
            let _ = validate_username(&s);
        }

        #[test]
        fn validate_password_never_panics(s in "\\PC*") {
            let _ = validate_password(&s);
        }

        #[test]
        fn valid_usernames_accepted(s in "[a-zA-Z0-9_-]{3,64}") {
            prop_assert!(validate_username(&s).is_ok());
        }

        #[test]
        fn short_usernames_rejected(s in ".{0,2}") {
            prop_assert!(validate_username(&s).is_err());
        }

        #[test]
        fn valid_passwords_accepted(s in "[a-zA-Z0-9!@#$%]{8,72}") {
            prop_assert!(validate_password(&s).is_ok());
        }

        #[test]
        fn short_passwords_rejected(s in "[a-zA-Z0-9]{0,7}") {
            prop_assert!(validate_password(&s).is_err());
        }
    }
}

// --- page_bg_effect resolution ──────────────────────────────────────────

fn write_starfield_theme(themes: &std::path::Path) {
    let t = themes.join("cosmos");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(
        t.join("theme.toml"),
        "name = \"Cosmos\"\n\n[background]\neffect = \"starfield\"\nstars = 600\n",
    )
    .unwrap();
}

/// Assigning the `login` scope → a theme whose manifest ships
/// `[background] effect = "starfield"` must surface that effect in the
/// `auth_theme` envelope.
#[tokio::test]
async fn auth_theme_uses_assigned_theme_for_login() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_starfield_theme(&themes);
    let pool = sakka_db::test_support::pool().await;

    // Explicitly assign the cosmos theme to the login scope.
    sakka_db::theme_assignments::set(&pool, "login", "cosmos")
        .await
        .unwrap();

    let env = auth_theme(&pool, tmp.path(), "login").await;
    assert_eq!(env.theme, "cosmos");
    assert_eq!(
        env.effect
            .as_ref()
            .and_then(|v| v.get("effect"))
            .and_then(|v| v.as_str()),
        Some("starfield"),
        "cosmos ships effect = starfield",
    );
}

/// When there is no `login` assignment but `default` points to the cosmos
/// theme, `auth_theme("login")` must fall back to cosmos and surface the
/// starfield background.
#[tokio::test]
async fn auth_theme_login_falls_back_to_default_theme() {
    let tmp = TempDir::new().unwrap();
    let themes = tmp.path().join("themes");
    write_starfield_theme(&themes);
    let pool = sakka_db::test_support::pool().await;

    // No login-specific assignment; the site default theme setting is cosmos.
    sakka_db::settings::set(&pool, sakka_db::settings::SITE_DEFAULT_THEME, "cosmos")
        .await
        .unwrap();

    let env = auth_theme(&pool, tmp.path(), "login").await;
    assert_eq!(env.theme, "cosmos");
    assert_eq!(
        env.effect
            .as_ref()
            .and_then(|v| v.get("effect"))
            .and_then(|v| v.as_str()),
        Some("starfield"),
    );
}
