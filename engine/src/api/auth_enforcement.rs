//! Route authorization enforcement tests.
//!
//! These tests verify that:
//! 1. Protected routes reject unauthenticated requests (401)
//! 2. Admin routes reject non-admin users (403)
//! 3. Every registered route has a policy entry (coverage)
//! 4. The TOP-LEVEL `app` router in serve.rs stays pinned to an explicit
//!    allowlist of public/self-gating routes (`TOP_LEVEL_APP_ROUTES`)
//!
//! **If you add a new route to the router, add a corresponding entry to
//! ROUTE_POLICIES.** The `all_routes_covered` test will fail otherwise.
//! **If you add a new route to serve.rs's top-level `app` builder, the
//! `top_level_app_router_is_exactly_allowlisted` test will fail until the
//! route is classified** (governed under `/api`, or allowlisted here with a
//! written justification).

use super::*;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use std::collections::BTreeSet;
use tempfile::TempDir;
use tower::ServiceExt;

use super::policy::{AuthLevel, ROUTE_POLICIES};
use AuthLevel::{SpaceAdmin, SpaceRead, SpaceWrite};

// ── Helpers ──────────────────────────────────────────────────────────

/// Build an AppState with auth enforcement enabled (NOT dev mode).
///
/// Sets `api_token_hash` to a real hash so the auth middleware enforces
/// authentication instead of injecting the `__dev__` fallback admin.
async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::test_support::pool().await;
    let token_hash = auth::hash_password("enforcement-test-global-token").expect("hash");
    Arc::new(AppState {
        api_token_hash: Some(token_hash),
        ..crate::serve::test_app_state(tmp, pool.clone()).await
    })
}

/// Create a user with the given role and return `(user_id, raw_session_token)`.
async fn create_user_session_with_id(
    pool: &sakka_db::Pool,
    username: &str,
    role: sakka_db::users::Role,
) -> (i64, String) {
    let hash = auth::hash_password("test-password-12345").expect("hash");
    let id = sakka_db::users::create(pool, username, &hash, role)
        .await
        .expect("create user");
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604800)
        .await
        .expect("create session");
    (id, token)
}

/// Create a user with the given role and return a raw session token. Thin
/// wrapper over `create_user_session_with_id` for the (common) case where
/// the caller only needs the token, not the id.
async fn create_user_session(
    pool: &sakka_db::Pool,
    username: &str,
    role: sakka_db::users::Role,
) -> String {
    create_user_session_with_id(pool, username, role).await.1
}

/// Seed a bare space DB row — no filesystem `_space.toml`. The space-settings
/// endpoint (`settings_scoped::{get,patch}_space_settings`) and the
/// `require_space_admin` permission check it's gated by are both DB-only (no
/// `ContentGraph`/filesystem lookup), unlike most other space-scoped routes,
/// so this is sufficient for router-level tests of that endpoint.
async fn seed_space_row(pool: &sakka_db::Pool, slug: &str) {
    sakka_db::spaces::insert(
        pool,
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
        },
    )
    .await
    .expect("seed_space_row");
}

/// Convert an Axum route pattern to a concrete URI for testing.
///
/// Handlers check auth BEFORE processing path params, so the actual
/// values don't matter — we just need syntactically valid URIs.
fn test_uri(pattern: &str) -> String {
    pattern
        .replace("{space}", "s")
        .replace("{category}", "c")
        .replace("{slug}", "p")
        .replace("{name}", "n")
        .replace("{id}", "1")
        .replace("{token}", "tok")
        .replace("{token_hash}", "h")
        .replace("{ip}", "1.2.3.4")
        .replace("{filename}", "f.jpg")
        .replace("{commit_id}", "abc")
        .replace("{user_id}", "1")
        .replace("{identity}", "alice%40localhost")
        .replace("{scope}", "default")
        .replace("{key}", "k")
        // No tag list has id 0. List 1 is the built-in Rating list, whose
        // delete answers 403 to an instance admin.
        .replace("{list}", "0")
        .replace("{kind}", "1")
        .replace("{tag}", "1")
        .replace("{target}", "t")
        .replace("{*path}", "a/b.txt")
        .replace("{*filename}", "f.jpg")
}

/// Build an HTTP request, optionally with a session cookie.
///
/// POST/PUT/PATCH/DELETE requests include `Content-Type: application/json`
/// with a `{}` body so Axum's `Json` extractor doesn't reject them with
/// 415 before the handler (and its role check) can run.
pub(super) fn build_request(method: &Method, path: &str, cookie: Option<&str>) -> Request<Body> {
    let uri = test_uri(path);
    let mut builder = Request::builder().method(method.clone()).uri(&uri);
    if let Some(token) = cookie {
        builder = builder.header("cookie", format!("sakka_session={token}"));
    }
    let needs_body = method == Method::POST
        || method == Method::PUT
        || method == Method::PATCH
        || method == Method::DELETE;
    if needs_body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    }
}

// ── Tests ────────────────────────────────────────────────────────────

/// Every non-public route must return 401 when called without auth.
///
/// If this test fails, a route was placed on the public sub-router
/// that should have been on the protected sub-router.
#[tokio::test]
async fn protected_routes_reject_unauthenticated() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES
        .iter()
        .filter(|p| p.auth != AuthLevel::Public)
    {
        let req = build_request(&p.method, p.path, None);
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status() != StatusCode::UNAUTHORIZED {
            failures.push(format!(
                "{} {} -> {} (expected 401)",
                p.method,
                p.path,
                resp.status()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Routes accessible without authentication:\n  {}",
        failures.join("\n  ")
    );
}

/// Admin routes must not return a success response when called by a viewer.
///
/// We check for non-2xx rather than exact 403 because some handlers
/// have Axum extractors (Json, Query) that reject malformed requests
/// with 400/415/422 before the handler body (and its `require_admin()`)
/// runs. Any non-success response means the viewer was denied.
///
/// If this test fails (a 2xx response), the admin handler is missing
/// its `require_admin(&auth_user)?;` call.
#[tokio::test]
async fn admin_routes_reject_viewer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(&state.pool, "viewer1", sakka_db::users::Role::User).await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES
        .iter()
        .filter(|p| matches!(p.auth, AuthLevel::Admin | AuthLevel::Operator))
    {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (viewer must not get 2xx from admin route)",
                p.method,
                p.path,
                resp.status()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Admin routes returning success to viewer:\n  {}",
        failures.join("\n  ")
    );
}

/// Admin routes must also reject authors (not just viewers).
#[tokio::test]
async fn admin_routes_reject_author() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(&state.pool, "author1", sakka_db::users::Role::User).await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES
        .iter()
        .filter(|p| matches!(p.auth, AuthLevel::Admin | AuthLevel::Operator))
    {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (author must not get 2xx from admin route)",
                p.method,
                p.path,
                resp.status()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Admin routes returning success to author:\n  {}",
        failures.join("\n  ")
    );
}

/// Admin routes must succeed (not 401/403) when called by an admin.
///
/// Non-auth errors (400, 404, 500) are fine — they mean auth passed
/// and the handler ran but the request was otherwise invalid (expected
/// in tests with placeholder paths and empty bodies).
#[tokio::test]
async fn admin_routes_accept_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(&state.pool, "admin1", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            failures.push(format!(
                "{} {} -> {} (should not be 401/403 for admin)",
                p.method, p.path, status
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Admin routes rejecting admin user:\n  {}",
        failures.join("\n  ")
    );
}

/// Space-scoped routes must deny a plain authenticated user who holds no role
/// on the target space. Like `admin_routes_reject_viewer`, this uses the literal
/// `{space}` path: the per-space gate runs (the user has no role on "{space}")
/// and denies before the handler cares about the param value.
///
/// If this fails (a 2xx), the handler is missing its `require_space_*` call.
#[tokio::test]
async fn space_routes_reject_non_member() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(&state.pool, "outsider1", sakka_db::users::Role::User).await;
    let app = router(state);

    let space_levels = [SpaceAdmin, SpaceWrite, SpaceRead];
    let mut failures = Vec::new();

    for p in ROUTE_POLICIES
        .iter()
        .filter(|p| space_levels.contains(&p.auth))
    {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();
        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (non-member must not get 2xx from a space-scoped route)",
                p.method,
                p.path,
                resp.status()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "Space-scoped routes returning success to a non-member:\n  {}",
        failures.join("\n  ")
    );
}

// ── Space-scoped settings: real handler + real middleware ─────────────
//
// `space_routes_reject_non_member` above already proves every SpaceAdmin
// route (including this one) denies a non-member at the literal `{space}`
// path. These two go further for `/settings/space/{space}` specifically:
// a real seeded space, a real granted `space-admin` role, and — for the
// success case — proof the request actually reached the real handler and
// persisted (not just that the gate returned 2xx).

/// A plain authenticated user with no role on the space must be denied the
/// SpaceAdmin-gated space-settings PATCH.
#[tokio::test]
async fn space_settings_patch_non_member_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space_row(&state.pool, "settings-outsider-space").await;
    let token = create_user_session(
        &state.pool,
        "settings-outsider",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let req = build_request(
        &Method::PATCH,
        "/settings/space/settings-outsider-space",
        Some(&token),
    );
    let resp = app.oneshot(req).await.unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "non-member must be denied the space-settings PATCH",
    );
}

/// A user granted the `space-admin` role on that exact space passes the
/// policy gate and reaches the real handler, which persists the patch.
#[tokio::test]
async fn space_settings_patch_space_admin_gets_200_and_persists() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space_row(&state.pool, "settings-admin-space").await;
    let (user_id, token) = create_user_session_with_id(
        &state.pool,
        "settings-spaceadmin",
        sakka_db::users::Role::User,
    )
    .await;
    sakka_db::permissions::set(&state.pool, user_id, "settings-admin-space", "space-admin")
        .await
        .expect("grant space-admin role");
    let app = router(state.clone());

    let req = Request::builder()
        .method(Method::PATCH)
        .uri("/settings/space/settings-admin-space")
        .header("cookie", format!("sakka_session={token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"description":"granted"}"#))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin of the target space must pass the policy gate to the real handler",
    );
    let row = sakka_db::spaces::get(&state.pool, "settings-admin-space")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.description.as_deref(),
        Some("granted"),
        "the patch must actually persist through the real handler, not just pass the gate",
    );
}

/// Routes whose gate is bespoke (HandlerGated) and which HAVE a behavioral test
/// proving they deny the relevant unauthorized principal. Adding a route here is
/// the promise that such a test exists (in this file or rbac_http_test.rs).
const HANDLER_GATED_TESTED: &[(Method, &str)] = &[
    // GET /lib: anonymous_cannot_read_library_source_or_list_modules
    (Method::GET, "/lib"),
    // POST /spaces/.../posts: write_no_space_role_post_create_denied
    (Method::POST, "/spaces/{space}/{category}/posts"),
    // PUT /spaces/.../posts/{slug}: update_post_non_owner_non_editor_denied
    (Method::PUT, "/spaces/{space}/{category}/posts/{slug}"),
    // DELETE /spaces/.../posts/{slug}: delete_post_non_owner_non_editor_denied
    (Method::DELETE, "/spaces/{space}/{category}/posts/{slug}"),
    // POST /spaces/.../posts/{slug}/move: move_post_non_owner_non_editor_denied
    (Method::POST, "/spaces/{space}/{category}/posts/{slug}/move"),
    // GET /posts/readable: readable_excludes_private_space_not_joined
    (Method::GET, "/posts/readable"),
    // GET /posts/readable/count: no_one_else_can_filter_or_count_a_blocked_post
    (Method::GET, "/posts/readable/count"),
    // GET /media: media_list_non_member_omits_private_space_files
    (Method::GET, "/media"),
    // POST /media: media_upload_no_write_role_denied
    (Method::POST, "/media"),
    // GET /media/upload-usage: upload_usage_no_write_role_denied
    (Method::GET, "/media/upload-usage"),
    // DELETE /media/{*filename}: media_delete_non_owner_denied
    (Method::DELETE, "/media/{*filename}"),
    // PUT /media-visibility/{*path}: media_visibility_non_owner_denied
    (Method::PUT, "/media-visibility/{*path}"),
    // GET /media-metadata/{*path}: media_metadata_non_member_gets_404
    (Method::GET, "/media-metadata/{*path}"),
    // PUT /media-metadata/{*path}: other_user_cannot_set_root_file_metadata
    (Method::PUT, "/media-metadata/{*path}"),
    // GET /media-tags/{*path}: non_member_of_public_space_cannot_read_tags
    (Method::GET, "/media-tags/{*path}"),
    // PUT /media-tags/{*path}: space_reader_cannot_tag_media
    (Method::PUT, "/media-tags/{*path}"),
    // POST /media-tag-options: tag_options_only_from_editable_files
    (Method::POST, "/media-tag-options"),
    // GET /git/status: user_without_editorial_grant_cannot_read_git_version_metadata
    (Method::GET, "/git/status"),
    // GET /git/history/...: git_history_no_role_private_space_gets_404
    (Method::GET, "/git/history/{space}/{category}/{slug}"),
    // GET /git/version/...: git_version_no_role_private_space_gets_404
    (
        Method::GET,
        "/git/version/{commit_id}/{space}/{category}/{slug}",
    ),
    // GET /git/diff/...: git_diff_no_role_private_space_gets_404
    (
        Method::GET,
        "/git/diff/{commit_id}/{space}/{category}/{slug}",
    ),
    // POST /git/restore: git_restore_no_space_role_denied
    (Method::POST, "/git/restore"),
    // POST /preview: preview_no_write_role_gets_403
    (Method::POST, "/preview"),
    // POST /preview/html: ordinary_user_cannot_evict_admin_preview
    (Method::POST, "/preview/html"),
    // GET /spaces/{space}/permissions/me: permissions_me_no_role_private_space_gets_404
    (Method::GET, "/spaces/{space}/permissions/me"),
    // GET /spaces/{space}/members: space_members_reader_denied
    (Method::GET, "/spaces/{space}/members"),
    // GET /spaces/.../shares: draft_author_can_share_non_author_cannot
    (
        Method::GET,
        "/spaces/{space}/{category}/posts/{slug}/shares",
    ),
    // POST /spaces/.../shares: draft_author_can_share_non_author_cannot
    (
        Method::POST,
        "/spaces/{space}/{category}/posts/{slug}/shares",
    ),
    // DELETE /spaces/.../shares/{username}: remove_share_non_author_gets_404
    (
        Method::DELETE,
        "/spaces/{space}/{category}/posts/{slug}/shares/{username}",
    ),
    // POST /auth/lsp-ticket: lsp_ticket_no_write_role_gets_403
    (Method::POST, "/auth/lsp-ticket"),
];

/// Every `HandlerGated` route in ROUTE_POLICIES must be registered in
/// `HANDLER_GATED_TESTED` — i.e. someone wrote a behavioral test for it. This is
/// what stops a bespoke gate from being silently dropped.
#[test]
fn handler_gated_routes_are_registered() {
    let policy: BTreeSet<(String, &str)> = ROUTE_POLICIES
        .iter()
        .filter(|p| matches!(p.auth, AuthLevel::HandlerGated(_)))
        .map(|p| (p.method.to_string(), p.path))
        .collect();
    let registered: BTreeSet<(String, &str)> = HANDLER_GATED_TESTED
        .iter()
        .map(|(m, path)| (m.to_string(), *path))
        .collect();

    let missing: Vec<_> = policy.difference(&registered).collect();
    let stale: Vec<_> = registered.difference(&policy).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "HandlerGated registry out of sync.\n  Missing a test (add after writing one): {missing:?}\n  Stale (route no longer HandlerGated): {stale:?}"
    );
}

mod scoped_tokens;

mod route_coverage;
