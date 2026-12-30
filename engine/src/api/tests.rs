use super::*;

mod media_pagination;
mod upload_ownership;
mod worker_versions;

// ── firewall loopback bypass ─────────────────────────────────

#[test]
fn loopback_bypass_requires_genuine_local_peer() {
    use std::net::IpAddr;
    let lo: IpAddr = "127.0.0.1".parse().unwrap();
    let lo6: IpAddr = "::1".parse().unwrap();
    let proxy: IpAddr = "10.0.0.1".parse().unwrap();
    let remote: IpAddr = "203.0.113.9".parse().unwrap();

    // Direct localhost — both peer and resolved are loopback → bypass.
    assert!(is_local_bypass(lo, lo));
    assert!(is_local_bypass(lo6, lo6));
    // A trusted-range peer forging XFF:127.0.0.1 resolves to loopback, but the
    // peer is not loopback → NO bypass (the spoof the fix closes).
    assert!(!is_local_bypass(proxy, lo));
    // A loopback reverse proxy forwarding a remote client: peer loopback,
    // resolved remote → NO bypass.
    assert!(!is_local_bypass(lo, remote));
    // A direct remote client → no bypass.
    assert!(!is_local_bypass(remote, remote));
}

/// The firewall must gate the PUBLIC surface (reader + /media), not only
/// /api — `apply_global_limits` wraps the whole app. A blocklisted IP is
/// denied /media; a non-blocklisted IP is served.
#[tokio::test]
async fn firewall_gates_the_public_surface_not_just_api() {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use axum::routing::get;
    use std::net::SocketAddr;
    use tower::ServiceExt; // oneshot

    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

    // Seed the firewall cache to block 9.9.9.9.
    *state.firewall_cache.write().await =
        sakka_db::firewall::FirewallSnapshot::from_lists(&[], &["9.9.9.9".to_string()]);

    // Outer-app shape: a public /media route + an /api route, wrapped by the
    // global limits exactly as serve.rs wraps the real app.
    let app = apply_global_limits(
        Router::new()
            .route("/media/{*path}", get(|| async { "media-bytes" }))
            .route("/api/ping", get(|| async { "pong" })),
        state.clone(),
    );

    let get_from = |path: &'static str, ip: &'static str| {
        let app = app.clone();
        async move {
            let req = Request::builder()
                .uri(path)
                .extension(ConnectInfo(
                    format!("{ip}:40000").parse::<SocketAddr>().unwrap(),
                ))
                .body(Body::empty())
                .unwrap();
            app.oneshot(req).await.unwrap().status()
        }
    };

    // The blocklisted IP is denied the PUBLIC /media surface, not just /api.
    assert_eq!(
        get_from("/media/x.png", "9.9.9.9").await,
        StatusCode::FORBIDDEN
    );
    // A non-blocklisted IP is served /media.
    assert_eq!(get_from("/media/x.png", "1.2.3.4").await, StatusCode::OK);
}

#[tokio::test]
async fn another_server_applies_a_committed_firewall_block_before_its_next_request() {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use axum::routing::get;
    use std::net::SocketAddr;
    use tower::ServiceExt;

    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let server_a =
        std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let mut second_state = crate::serve::test_app_state(tmp.path(), pool).await;
    second_state.firewall_pool = server_a.firewall_pool.clone();
    let server_b = std::sync::Arc::new(second_state);
    *server_a.firewall_cache.write().await =
        sakka_db::firewall::FirewallSnapshot::load(&server_a.firewall_pool)
            .await
            .unwrap();
    *server_b.firewall_cache.write().await =
        sakka_db::firewall::FirewallSnapshot::load(&server_b.firewall_pool)
            .await
            .unwrap();

    let app_b = apply_global_limits(
        Router::new().route("/api/ping", get(|| async { "pong" })),
        server_b.clone(),
    );
    let request_from = |ip: &'static str| {
        let app = app_b.clone();
        async move {
            let request = Request::builder()
                .uri("/api/ping")
                .extension(ConnectInfo(
                    format!("{ip}:40000").parse::<SocketAddr>().unwrap(),
                ))
                .body(Body::empty())
                .unwrap();
            app.oneshot(request).await.unwrap().status()
        }
    };
    let blocked_ip = "203.0.113.79";
    assert_eq!(request_from(blocked_ip).await, StatusCode::OK);

    let result = firewall_handler::add_blocklist(
        axum::extract::State(server_a.clone()),
        axum::Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "test-global-token".into(),
            role: "admin".into(),
        }),
        axum::http::HeaderMap::new(),
        axum::Json(firewall_handler::AddIpPayload {
            ip: blocked_ip.into(),
            note: "synthetic cross-process block".into(),
        }),
    )
    .await
    .unwrap()
    .into_response();
    assert_eq!(result.status(), StatusCode::CREATED);
    assert!(server_a.firewall_cache.read().await.is_blocked(blocked_ip));
    assert!(!server_b.firewall_cache.read().await.is_blocked(blocked_ip));
    assert_eq!(request_from(blocked_ip).await, StatusCode::FORBIDDEN);

    sqlx::query("DROP TABLE firewall_revision")
        .execute(&server_b.firewall_pool)
        .await
        .unwrap();
    assert_eq!(
        request_from("203.0.113.80").await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

// ── validate_slug ─────────────────────────────────────────────────

#[test]
fn slug_accepts_normal_values() {
    assert!(validate_slug("hello-world").is_ok());
    assert!(validate_slug("post_123").is_ok());
    assert!(validate_slug("café").is_ok());
}

#[test]
fn slug_rejects_empty() {
    assert!(validate_slug("").is_err());
}

#[test]
fn slug_rejects_dot_traversal() {
    assert!(validate_slug(".").is_err());
    assert!(validate_slug("..").is_err());
}

#[test]
fn slug_rejects_slashes() {
    assert!(validate_slug("a/b").is_err());
    assert!(validate_slug("a\\b").is_err());
    assert!(validate_slug("../etc/passwd").is_err());
}

#[test]
fn slug_rejects_null_bytes() {
    assert!(validate_slug("hello\0world").is_err());
}

#[test]
fn slug_rejects_windows_drive_prefixes_and_alternate_data_streams() {
    assert!(validate_slug("C:flag").is_err());
    assert!(validate_slug("module:stream").is_err());
}

// ── RBAC checks ───────────────────────────────────────────────────

fn user(role: &str) -> auth::AuthUser {
    auth::AuthUser {
        id: 1,
        username: "test".into(),
        role: role.into(),
    }
}

#[test]
fn require_admin_accepts_admin() {
    assert!(require_admin(&user("admin")).is_ok());
}

#[test]
fn require_admin_rejects_non_admin() {
    assert!(require_admin(&user("user")).is_err());
    assert!(require_admin(&user("editor")).is_err());
    assert!(require_admin(&user("author")).is_err());
    assert!(require_admin(&user("viewer")).is_err());
}

#[test]
fn require_owner_or_admin_admin_always_passes() {
    assert!(require_owner_or_admin(&user("admin"), None).is_ok());
    assert!(require_owner_or_admin(&user("admin"), Some(999)).is_ok());
}

#[test]
fn require_owner_or_admin_author_own_post() {
    let u = auth::AuthUser {
        id: 42,
        username: "author1".into(),
        role: "author".into(),
    };
    assert!(require_owner_or_admin(&u, Some(42)).is_ok());
}

#[test]
fn require_owner_or_admin_author_other_post() {
    let u = auth::AuthUser {
        id: 42,
        username: "author1".into(),
        role: "author".into(),
    };
    assert!(require_owner_or_admin(&u, Some(99)).is_err());
}

#[test]
fn require_owner_or_admin_author_legacy_post() {
    // Legacy posts have author_id = None — only system admins can touch them
    let u = auth::AuthUser {
        id: 42,
        username: "author1".into(),
        role: "author".into(),
    };
    assert!(require_owner_or_admin(&u, None).is_err());
}

// ── Regression tests ──────────────────────────────────────────────

// Regression: fix(engine) security hardening — reject '..' in paths
#[test]
fn validate_slug_rejects_dotdot() {
    assert!(validate_slug("..").is_err());
    assert!(validate_slug(".").is_err());
}

// Regression: fix(engine) reject path separators in slugs
#[test]
fn validate_slug_rejects_slashes() {
    assert!(validate_slug("foo/bar").is_err());
    assert!(validate_slug("foo\\bar").is_err());
    assert!(validate_slug("../etc/passwd").is_err());
}

// Regression: fix(engine) reject null bytes in slugs
#[test]
fn validate_slug_rejects_null_bytes() {
    assert!(validate_slug("foo\0bar").is_err());
}

// Regression: fix(engine) reject empty slugs
#[test]
fn validate_slug_rejects_empty() {
    assert!(validate_slug("").is_err());
}

// Regression: fix(engine) RBAC — require_admin blocks non-admin roles
#[test]
fn require_admin_rejects_all_non_admin_roles() {
    for role in &["editor", "author", "viewer", "moderator"] {
        assert!(require_admin(&user(role)).is_err(), "should reject {role}");
    }
}

// Regression: fix(engine) RBAC — admin role always accepted
#[test]
fn regression_admin_role_accepted() {
    assert!(require_admin(&user("admin")).is_ok());
}

// ── RBAC handler structural regression tests ───────────────────────
// Written 2026-04-02 to catch RBAC gaps found in deep security audit.
// These verify handler source contains required role checks.

// Regression: fix(engine) public settings must not leak secret keys
#[test]
fn regression_settings_filters_secrets() {
    let src = include_str!("settings.rs");
    assert!(
        src.contains("filter_secret_keys") || src.contains("SECRET_KEY_PREFIXES"),
        "settings.rs get_settings must filter secret keys from runtime_settings"
    );
}

// Regression: firewall endpoints must be admin-only. Enforcement moved from
// in-handler require_admin to the enforce_policy middleware (the calls were
// removed once the table became the runtime gate). Behavioral denial is proven
// by admin_routes_reject_viewer/_author; this guards the classification.
#[test]
fn regression_firewall_handlers_require_admin() {
    use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
    let routes: Vec<_> = ROUTE_POLICIES
        .iter()
        .filter(|p| p.path.starts_with("/admin/firewall"))
        .collect();
    assert!(
        !routes.is_empty(),
        "no /admin/firewall routes in ROUTE_POLICIES"
    );
    for p in routes {
        assert_eq!(
            p.auth,
            AuthLevel::Admin,
            "{} {} must be Admin",
            p.method,
            p.path
        );
    }
}

// Regression: stats endpoint must be admin-only (now via the policy table).
#[test]
fn regression_stats_handler_requires_admin() {
    use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
    let p = ROUTE_POLICIES
        .iter()
        .find(|p| p.path == "/admin/stats" && p.method == axum::http::Method::GET)
        .expect("GET /admin/stats must be in ROUTE_POLICIES");
    assert_eq!(p.auth, AuthLevel::Admin, "GET /admin/stats must be Admin");
}

// Regression: trash list must be admin-only (now via the policy table).
#[test]
fn regression_trash_list_requires_role_check() {
    use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
    let p = ROUTE_POLICIES
        .iter()
        .find(|p| p.path == "/trash" && p.method == axum::http::Method::GET)
        .expect("GET /trash must be in ROUTE_POLICIES");
    assert_eq!(p.auth, AuthLevel::Admin, "GET /trash must be Admin");
}

// Regression: git config read must be admin-only (now via the policy table).
#[test]
fn regression_git_config_read_requires_operator() {
    use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
    let p = ROUTE_POLICIES
        .iter()
        .find(|p| p.path == "/git/config" && p.method == axum::http::Method::GET)
        .expect("GET /git/config must be in ROUTE_POLICIES");
    assert_eq!(
        p.auth,
        AuthLevel::Operator,
        "GET /git/config must require an operator"
    );
}

// Regression: fix(engine) RBAC — post create must reject viewers
#[test]
fn regression_post_create_rejects_viewer() {
    let src = include_str!("posts/mutations.rs");
    let pc = src
        .find("pub async fn create")
        .expect("create handler must exist");
    let next = src[pc + 1..]
        .find("pub async fn")
        .map_or(src.len(), |p| p + pc + 1);
    let body = &src[pc..next];
    assert!(
        body.contains("require_content_creator") || body.contains("require_author"),
        "posts.rs create must check minimum role (not just space permissions)"
    );
}

// Regression: fix(engine) RBAC — media upload must reject viewers
#[test]
fn regression_media_upload_rejects_viewer() {
    let src = include_str!("media/upload.rs");
    let up = src
        .find("pub async fn upload")
        .expect("upload handler must exist");
    let next = src[up + 1..]
        .find("pub async fn")
        .map_or(src.len(), |p| p + up + 1);
    let body = &src[up..next];
    assert!(
        body.contains("require_any_space_writer"),
        "media upload must check minimum role"
    );
}

// ── validate_media_filename ─────────────────────────────────────────

#[test]
fn media_filename_accepts_valid_paths() {
    assert!(validate_media_filename("photo.jpg").is_ok());
    assert!(validate_media_filename("space/cover.png").is_ok());
    assert!(validate_media_filename("icons/cat-icon.svg").is_ok());
    assert!(validate_media_filename("my file.webp").is_ok());
}

#[test]
fn media_filename_rejects_emoji() {
    assert!(validate_media_filename("\u{1f4da}").is_err()); // 📚
    assert!(validate_media_filename("\u{1f4dd}").is_err()); // 📝
    assert!(validate_media_filename("\u{2705}").is_err()); // ✅
}

#[test]
fn media_filename_rejects_no_extension() {
    assert!(validate_media_filename("noextension").is_err());
    assert!(validate_media_filename("justtext").is_err());
}

#[test]
fn media_filename_rejects_traversal() {
    assert!(validate_media_filename("../etc/passwd.txt").is_err());
    assert!(validate_media_filename("..\\windows\\system.ini").is_err());
    assert!(validate_media_filename("/etc/shadow.bak").is_err());
}

#[test]
fn media_filename_rejects_null_and_empty() {
    assert!(validate_media_filename("").is_err());
    assert!(validate_media_filename("file\0.jpg").is_err());
}

#[test]
fn media_filename_rejects_non_ascii_graphic() {
    // Non-ASCII bytes (emoji, CJK, etc.) are rejected
    assert!(validate_media_filename("ファイル.jpg").is_err());
}

// ── Global API token: browser UA rejection ────────────────────────

mod global_token_ua {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use tempfile::TempDir;
    use tower::ServiceExt; // for oneshot

    const RAW_TOKEN: &str = "test-global-token-abc123";

    async fn make_state_with_global_token(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        let hash = auth::hash_password(RAW_TOKEN).expect("hash password");
        Arc::new(AppState {
            api_token_hash: Some(hash),
            ..crate::serve::test_app_state(tmp, pool.clone()).await
        })
    }

    /// Exercise the production shared guard with one synthetic authenticated route.
    fn app(state: Arc<AppState>) -> Router {
        use kiban::{
            policy::{AccessRequirement, RouteSpec},
            server::protect,
        };
        let route = Router::new().route("/test", get(|| async { "ok" }));
        let spec = RouteSpec {
            method: axum::http::Method::GET,
            pattern: "/test".into(),
            access: AccessRequirement::Authenticated,
            body_limit: 128,
            timeout: std::time::Duration::from_secs(30),
        };
        let attempts = crate::api::auth_quota::AttemptBudget::of(&state);
        protect(
            route,
            &[spec],
            crate::api::web_config::services(state, attempts),
        )
        .unwrap()
        .into_router()
    }

    /// Regression: global API token must be rejected when User-Agent is a browser.
    #[tokio::test]
    async fn global_token_rejected_with_browser_ua() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_global_token(tmp.path()).await;
        let app = app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/test")
                    .header("authorization", format!("Bearer {RAW_TOKEN}"))
                    .extension(crate::api::local_peer())
                    .header("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    /// Regression: global API token must succeed with a script User-Agent.
    #[tokio::test]
    async fn global_token_accepted_with_script_ua() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_global_token(tmp.path()).await;
        let app = app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/test")
                    .header("authorization", format!("Bearer {RAW_TOKEN}"))
                    .extension(crate::api::local_peer())
                    .header("user-agent", "curl/8.0")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
    }

    /// Regression: global API token must succeed with no User-Agent header at all.
    #[tokio::test]
    async fn global_token_accepted_with_no_ua() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_global_token(tmp.path()).await;
        let app = app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/test")
                    .header("authorization", format!("Bearer {RAW_TOKEN}"))
                    .extension(crate::api::local_peer())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
    }

    /// Wrong token must be rejected regardless of User-Agent.
    #[tokio::test]
    async fn wrong_global_token_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state_with_global_token(tmp.path()).await;
        let app = app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/test")
                    .header("authorization", "Bearer wrong-token")
                    .header("user-agent", "curl/8.0")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
}

// ── M1/M2/M3 auth security regressions ─────────────────────────

// Regression: fix(engine) passkey auth must create mfa_pending token
// when MAC requires MFA and TOTP is enrolled, instead of issuing a
// full session that bypasses TOTP verification. Session admission
// reports the requirement as `Refusal::MfaRequired`.
#[test]
fn regression_passkey_requires_totp_when_mac_mfa_required() {
    let src = include_str!("webauthn_handler.rs");
    let required = src
        .find("Err(sakka_db::admission::Refusal::MfaRequired)")
        .expect("passkey auth must check required MFA");
    let section = &src[required..];
    assert!(
        section.contains("crate::api::auth::issue_mfa_challenge("),
        "passkey auth must issue a pending MFA challenge when MAC requires MFA"
    );
}

// Regression: fix(engine) TOTP delete must require password
// re-authentication to prevent MFA downgrade via session theft.
#[test]
fn regression_totp_delete_requires_password() {
    let src = include_str!("totp_handler.rs");
    let delete_fn = src
        .find("pub async fn delete_totp")
        .expect("delete_totp must exist");
    let next_fn = src[delete_fn + 1..]
        .find("pub async fn")
        .map_or(src.len(), |p| p + delete_fn + 1);
    let body = &src[delete_fn..next_fn];
    assert!(
        body.contains("verify_password") || body.contains("password"),
        "delete_totp must verify the current password before removing TOTP"
    );
}

// ── Property-based tests ─────────────────────────────────────────

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn validate_slug_never_panics(s in "\\PC*") {
            let _ = validate_slug(&s);
        }

        #[test]
        fn validate_slug_rejects_path_traversal(s in "\\PC*") {
            if s.contains('/') || s.contains('\\') || s.contains('\0')
                || s.is_empty() || s == "." || s == ".."
            {
                prop_assert!(validate_slug(&s).is_err());
            }
        }

        #[test]
        fn validate_slug_accepts_alphanumeric(s in "[a-zA-Z0-9_-]{1,50}") {
            prop_assume!(!sakka_content::identifier::is_device_name(&s));
            prop_assert!(validate_slug(&s).is_ok());
        }

        // ── validate_media_filename property tests ───────────────

        #[test]
        fn validate_media_filename_never_panics(s in "\\PC*") {
            let _ = validate_media_filename(&s);
        }

        #[test]
        fn validate_media_filename_rejects_traversal(s in "\\PC*") {
            if s.contains("..") || s.starts_with('/') || s.contains('\\') || s.contains('\0') {
                prop_assert!(validate_media_filename(&s).is_err());
            }
        }

        #[test]
        fn validate_media_filename_accepts_safe_names(
            name in "[a-zA-Z0-9_-]{1,20}",
            ext in "(jpg|png|svg|webp|gif|avif)"
        ) {
            let filename = format!("{name}.{ext}");
            prop_assert!(validate_media_filename(&filename).is_ok());
        }

        // ── RBAC property tests ─────────────────────────────────

        #[test]
        fn admin_always_passes_all_checks(
            author_id in proptest::option::of(0i64..1000),
        ) {
            let admin = user("admin");
            prop_assert!(require_admin(&admin).is_ok());
            prop_assert!(require_owner_or_admin(&admin, author_id).is_ok());
        }

        #[test]
        fn user_only_passes_own_post(
            own_id in 1i64..1000,
            other_id in 1001i64..2000,
        ) {
            let u = auth::AuthUser { id: own_id, username: "a".into(), role: "user".into() };
            prop_assert!(require_owner_or_admin(&u, Some(own_id)).is_ok());
            prop_assert!(require_owner_or_admin(&u, Some(other_id)).is_err());
            prop_assert!(require_owner_or_admin(&u, None).is_err());
        }

        // ── Space permission property tests ─────────────────────

        // After write-path RBAC fix: admin needs an explicit per-space role too.
        // Test: admin WITH a space-admin row on the target space → allowed.
        #[test]
        fn admin_with_space_role_can_write(
            space in "[a-z]{1,20}",
        ) {
            let perms = vec![sakka_db::permissions::SpacePermission {
                user_id: 1, space_slug: space.clone(), role: "space-admin".into(),
            }];
            prop_assert!(sakka_db::permissions::can_write_to_space("admin", &perms, &space));
        }

        // After the write-path RBAC fix, empty permissions → denied for all roles.
        #[test]
        fn empty_perms_denies_write_access(
            role in "(admin|user)",
            space in "[a-z]{1,20}",
        ) {
            let perms: Vec<sakka_db::permissions::SpacePermission> = vec![];
            prop_assert!(!sakka_db::permissions::can_write_to_space(&role, &perms, &space));
        }

        #[test]
        fn user_denied_unlisted_space(
            allowed in "[a-z]{1,10}",
            denied in "[A-Z]{1,10}",
        ) {
            // allowed is lowercase, denied is uppercase — guaranteed different
            let perms = vec![sakka_db::permissions::SpacePermission {
                user_id: 1, space_slug: allowed.clone(), role: "author".into(),
            }];
            prop_assert!(
                sakka_db::permissions::can_write_to_space("user", &perms, &allowed),
                "listed space must be allowed"
            );
            prop_assert!(
                !sakka_db::permissions::can_write_to_space("user", &perms, &denied),
                "unlisted space must be denied"
            );
        }

        #[test]
        fn can_write_never_panics(
            role in "\\PC{0,20}",
            space in "\\PC{0,30}",
            perm_slugs in proptest::collection::vec("\\PC{0,15}", 0..5),
        ) {
            let perms: Vec<sakka_db::permissions::SpacePermission> = perm_slugs.iter().map(|s| {
                sakka_db::permissions::SpacePermission {
                    user_id: 1, space_slug: s.clone(), role: "author".into(),
                }
            }).collect();
            let _ = sakka_db::permissions::can_write_to_space(&role, &perms, &space);
        }
    }
}

// --- Security regression tests ---

/// Cookie-based auth must extract the session token from the Cookie
/// header and resolve it to a valid user (dual-path middleware).
#[test]
fn security_cookie_token_extraction() {
    use axum::http::Request;

    // Build a request with a sakka_session cookie
    let req = Request::builder()
        .header("cookie", "other=foo; sakka_session=test-token-abc; bar=baz")
        .body(axum::body::Body::empty())
        .unwrap();

    let token = auth::extract_cookie_token(req.headers(), false);
    assert_eq!(token.as_deref(), Some("test-token-abc"));
}

/// Cookie extraction must return None when no sakka_session cookie exists.
#[test]
fn security_cookie_token_missing() {
    use axum::http::Request;

    let req = Request::builder()
        .header("cookie", "other=foo; bar=baz")
        .body(axum::body::Body::empty())
        .unwrap();

    assert!(auth::extract_cookie_token(req.headers(), false).is_none());
}

/// Cookie extraction must return None when no Cookie header exists.
#[test]
fn security_cookie_token_no_header() {
    use axum::http::Request;

    let req = Request::builder().body(axum::body::Body::empty()).unwrap();

    assert!(auth::extract_cookie_token(req.headers(), false).is_none());
}

// ── M4 regression: password reset must invalidate sessions ───

/// The username-based replacement shared by emergency CLI reset revokes every
/// target session and preserves other accounts' sessions.
#[tokio::test]
async fn regression_cli_reset_password_invalidates_sessions() {
    let pool = sakka_db::test_support::pool().await;
    let target = sakka_db::users::create(
        &pool,
        "cli-reset-target",
        "old-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let other = sakka_db::users::create(
        &pool,
        "cli-reset-other",
        "other-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    for (token, owner) in [
        ("target-first", target),
        ("target-second", target),
        ("other-session", other),
    ] {
        sakka_db::sessions::create(&pool, token, owner, 3600)
            .await
            .unwrap();
    }
    assert!(
        sakka_db::users::update_password(&pool, "cli-reset-target", "new-hash")
            .await
            .unwrap()
    );
    let user = sakka_db::users::find_by_id(&pool, target)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.password_hash, "new-hash");
    for token in ["target-first", "target-second"] {
        assert_eq!(
            sakka_db::sessions::find_for_user(&pool, token)
                .await
                .unwrap(),
            None
        );
    }
    assert_eq!(
        sakka_db::sessions::find_for_user(&pool, "other-session")
            .await
            .unwrap(),
        Some(other)
    );
}

// ── Regression: serve_media must use checked media resolution ──────

/// The route delegates containment and canonical spelling to the shared
/// resolver, whose path and syntax rules have their own tests.
#[test]
fn regression_serve_media_canonicalizes_paths() {
    let src = include_str!("../serve/handlers.rs");
    let fn_start = src
        .find("async fn serve_media")
        .expect("serve_media must exist");
    let fn_end = src[fn_start + 1..]
        .find("\nasync fn ")
        .or_else(|| src[fn_start + 1..].find("\nfn "))
        .map_or(src.len(), |p| p + fn_start + 1);
    let body = &src[fn_start..fn_end];
    assert!(
        body.contains("media_read::resolve_async"),
        "serve_media must use the shared media resolver"
    );
}

// ── M12 regression: try_extract_auth must check cookies ─────

/// try_extract_auth must check the session cookie (browser users),
/// not only Bearer tokens (API clients).
#[test]
fn regression_try_extract_auth_checks_cookies() {
    let src = include_str!("posts.rs");
    let fn_start = src
        .find("async fn try_extract_auth")
        .expect("try_extract_auth must exist");
    let fn_end = src[fn_start + 1..]
        .find("\nasync fn ")
        .or_else(|| src[fn_start + 1..].find("\nfn "))
        .map_or(src.len(), |p| p + fn_start + 1);
    let body = &src[fn_start..fn_end];
    assert!(
        body.contains("cookie") || body.contains("sakka_session"),
        "try_extract_auth must extract session tokens from cookies, not only Bearer"
    );
}
