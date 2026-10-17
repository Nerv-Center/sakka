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
            visibility: "public".into(),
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

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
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

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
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
    // GET /media: media_list_non_member_omits_private_space_files
    (Method::GET, "/media"),
    // POST /media: media_upload_no_write_role_denied
    (Method::POST, "/media"),
    // DELETE /media/{*filename}: media_delete_non_owner_denied
    (Method::DELETE, "/media/{*filename}"),
    // PUT /media/visibility/{*path}: media_visibility_non_owner_denied
    (Method::PUT, "/media/visibility/{*path}"),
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

/// A `baitai`-scoped API token must be refused (401) on ordinary user
/// routes even when the token is valid and the owning user exists.
///
/// This exercises the real `auth_middleware` on an `AppState` with
/// `api_token_hash = Some(...)` so the dev-mode `__dev__` fallback is
/// skipped.  The positive control confirms that a `user`-scoped token
/// created the same way DOES authenticate the same route (not 401).
#[tokio::test]
async fn baitai_scoped_token_is_rejected_on_user_routes() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Create a user to own both tokens.
    let password_hash = auth::hash_password("test-password-12345").expect("hash");
    let uid = sakka_db::users::create(
        &state.pool,
        "baitai-test-user",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .expect("create user");

    // Mint a baitai-scoped token.
    let raw_baitai = "baitai-rejection-test-token";
    let hash_baitai = auth::sha256_hex(raw_baitai);
    sakka_db::api_tokens::create(&state.pool, uid, "encoder", &hash_baitai, "baitai", None)
        .await
        .expect("create baitai token");

    let app = router(state.clone());

    // The baitai token must be rejected on /auth/me.
    let req = Request::builder()
        .method(Method::GET)
        .uri("/auth/me")
        .header("authorization", format!("Bearer {raw_baitai}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "baitai-scoped token must not authenticate /auth/me"
    );

    // Positive control: a user-scoped token for the same user must pass auth.
    let raw_user = "user-scoped-acceptance-token";
    let hash_user = auth::sha256_hex(raw_user);
    sakka_db::api_tokens::create(&state.pool, uid, "personal", &hash_user, "user", None)
        .await
        .expect("create user token");

    let req = Request::builder()
        .method(Method::GET)
        .uri("/auth/me")
        .header("authorization", format!("Bearer {raw_user}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "user-scoped token must authenticate /auth/me (got {})",
        resp.status()
    );
    assert_ne!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "user-scoped token must not be forbidden on /auth/me (got {})",
        resp.status()
    );
}

// ── Route coverage ───────────────────────────────────────────────────

/// Extract (METHOD, path) pairs from every `.route("...", <methodrouter>)` in
/// the router-builder function named by `fn_marker` (e.g. `"pub fn router("`,
/// or `"pub fn baitai_routes("` for a merged sub-router in another file). A path
/// can register multiple methods via chaining (`get(h).post(h2)`); each becomes
/// its own pair. Quote-aware paren-matching bounds each `.route(...)` so a later
/// route's method isn't misattributed. The function body is bounded by the next
/// `\n#[` (attribute, e.g. `#[cfg(test)]`) or `\npub struct ` — the item that
/// follows every router-builder fn in these files.
fn extract_route_methods(source: &str, fn_marker: &str) -> BTreeSet<(String, String)> {
    let fn_start = source
        .find(fn_marker)
        .unwrap_or_else(|| panic!("{fn_marker} must exist in the given source"));
    let rest = &source[fn_start..];
    let fn_end = rest
        .find("\n#[")
        .or_else(|| rest.find("\npub struct "))
        .unwrap_or(rest.len());
    let fn_source = &rest[..fn_end];
    let bytes = fn_source.as_bytes();

    let mut out = BTreeSet::new();
    let mut i = 0usize;
    while let Some(pos) = fn_source[i..].find(".route(") {
        let open = i + pos + ".route(".len() - 1; // index of the '('
        // Quote-aware paren-match to this .route(...)'s closing ')'.
        let (mut depth, mut j, mut in_str, mut esc, mut close) = (0i32, open, false, false, open);
        while j < bytes.len() {
            let c = bytes[j] as char;
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
            } else {
                match c {
                    '"' => in_str = true,
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = j;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            j += 1;
        }
        let seg = &fn_source[open..=close]; // ("path", <methodrouter>)
        if let Some(q1) = seg.find('"') {
            if let Some(q2) = seg[q1 + 1..].find('"') {
                let path = &seg[q1 + 1..q1 + 1 + q2];
                if path.starts_with('/') {
                    for (tok, m) in [
                        ("get(", "GET"),
                        ("post(", "POST"),
                        ("put(", "PUT"),
                        ("delete(", "DELETE"),
                        ("patch(", "PATCH"),
                    ] {
                        if seg.contains(tok) {
                            out.insert((m.to_string(), path.to_string()));
                        }
                    }
                }
            }
        }
        i = close + 1;
    }
    out
}

/// Every `.route("...", ...)` path+method in the router must have a matching
/// entry in ROUTE_POLICIES.
///
/// If this test fails, you added a new route to `fn router()` in
/// `engine/src/api/mod.rs` without adding it to ROUTE_POLICIES.
/// Add the missing entry with the appropriate AuthLevel.
#[test]
fn all_routes_covered() {
    let registered = protected_route_methods();
    let policy: BTreeSet<(String, String)> = ROUTE_POLICIES
        .iter()
        .map(|p| (p.method.to_string(), p.path.to_string()))
        .collect();
    let missing: Vec<_> = registered.difference(&policy).collect();
    assert!(
        missing.is_empty(),
        "Router (method, path) missing from ROUTE_POLICIES (would fail-closed 403 at runtime):\n  {missing:?}"
    );
}

fn protected_route_methods() -> BTreeSet<(String, String)> {
    let mut routes = extract_route_methods(include_str!("routes.rs"), "pub fn router(");
    routes.extend(extract_route_methods(
        include_str!("pages_handler/routes.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("space_portals.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("space_pages.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("space_navigation.rs"),
        "pub fn routes(",
    ));
    routes
}

/// (METHOD, path) pairs served by the sub-routers merged into `router()` OUTSIDE
/// the `protected` router — the baitai worker plane, the baitai control plane,
/// and the media-cap byte plane. These are defined in their own files, so the
/// `extract_route_methods(mod.rs, "pub fn router(")` scan above never sees them;
/// they bypass `enforce_policy` entirely and authenticate by their own mechanism.
fn merged_subrouter_routes() -> BTreeSet<(String, String)> {
    let mut out = extract_route_methods(include_str!("baitai_handler.rs"), "pub fn baitai_routes(");
    out.extend(extract_route_methods(
        include_str!("baitai_control_handler.rs"),
        "pub fn baitai_control_routes(",
    ));
    out.extend(extract_route_methods(
        include_str!("media_cap_handler.rs"),
        "pub fn media_cap_routes(",
    ));
    out
}

/// The merged sub-routers bypass `enforce_policy`, so each of their routes must
/// be declared on the `policy::OTHER_AUTHED_ROUTES` allowlist (with its real auth
/// mechanism) instead of in `ROUTE_POLICIES`. This test pins the allowlist to be
/// EXACTLY the set of routes those merged modules actually serve — no more, no
/// less.
///
/// This closes the coverage hole `all_routes_covered` left open: it scans only
/// `fn router()`, so a route added to a merged module (e.g. a new
/// `/v1/baitai/...` endpoint) escaped the policy manifest silently. Now such a
/// route fails here until it is consciously allowlisted or moved onto the
/// protected router. A removed merged route trips the `stale` arm.
#[test]
fn merged_subrouter_routes_are_exactly_allowlisted() {
    let served = merged_subrouter_routes();

    // Every exemption must document WHY it is off session policy and how it
    // authenticates — an allowlist entry with an empty reason is an undocumented
    // hole, which is exactly what this whole mechanism exists to prevent.
    let undocumented: Vec<_> = policy::OTHER_AUTHED_ROUTES
        .iter()
        .filter(|r| r.auth_mechanism.trim().is_empty())
        .map(|r| (r.method.to_string(), r.path))
        .collect();
    assert!(
        undocumented.is_empty(),
        "OTHER_AUTHED_ROUTES entries missing an auth_mechanism reason: {undocumented:?}"
    );

    let allowlist: BTreeSet<(String, String)> = policy::OTHER_AUTHED_ROUTES
        .iter()
        .map(|r| (r.method.to_string(), r.path.to_string()))
        .collect();

    let missing: Vec<_> = served.difference(&allowlist).collect();
    let stale: Vec<_> = allowlist.difference(&served).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "Merged sub-router routes out of sync with policy::OTHER_AUTHED_ROUTES.\n  \
         Merged route NOT on the allowlist — it bypasses enforce_policy and is \
         currently ungoverned; add it to OTHER_AUTHED_ROUTES with its auth \
         mechanism, or move it onto the protected router + ROUTE_POLICIES: {missing:?}\n  \
         Stale allowlist entry (no matching served route): {stale:?}"
    );
}

/// End-to-end coverage honesty: EVERY route the app serves — those built in
/// `fn router()` AND those on the merged sub-routers — is accounted for by
/// EITHER `ROUTE_POLICIES` (session-policy enforced by `enforce_policy`) OR
/// `policy::OTHER_AUTHED_ROUTES` (authenticated by another mechanism). No route
/// may be silently outside both.
///
/// This is the guarantee `all_routes_covered` only appeared to give: because it
/// scanned `fn router()` alone, a session-authed route added to a merged module
/// would get a green parity test and no `enforce_policy` gate. Here the union of
/// every served route is diffed against the union of both manifests, so any such
/// route fails the build.
#[test]
fn every_served_route_is_governed() {
    let mut served = protected_route_methods();
    served.extend(merged_subrouter_routes());

    let mut governed: BTreeSet<(String, String)> = ROUTE_POLICIES
        .iter()
        .map(|p| (p.method.to_string(), p.path.to_string()))
        .collect();
    governed.extend(
        policy::OTHER_AUTHED_ROUTES
            .iter()
            .map(|r| (r.method.to_string(), r.path.to_string())),
    );

    let ungoverned: Vec<_> = served.difference(&governed).collect();
    assert!(
        ungoverned.is_empty(),
        "Served routes governed by NEITHER ROUTE_POLICIES nor \
         policy::OTHER_AUTHED_ROUTES (silently ungated at runtime):\n  {ungoverned:?}"
    );
}

// ── Top-level serve.rs router coverage ───────────────────────────────

/// A route registered on serve/bootstrap.rs's TOP-LEVEL `app` router — the surface
/// OUTSIDE the `/api` nest. These routes sit in front of `auth_middleware` /
/// `enforce_policy` entirely, so each one must carry a written justification
/// for why it is safe without session governance.
struct TopLevelRoute {
    method: Method,
    path: &'static str,
    /// Why this route is ungoverned-by-design (public or self-gating).
    why_ungoverned: &'static str,
}

/// The complete, human-classified set of literal-path routes on the top-level
/// `app` router (and the `crawler_routes` sub-router merged into it). All are
/// GET + public or self-gating today. `top_level_app_router_is_exactly_allowlisted`
/// pins the served set to EXACTLY this list, so any route added to serve.rs
/// fails the build until a human classifies it here (or governs it under `/api`).
///
/// Not listed here but pinned by the same test:
///   - `GET crawlers::HONEYPOT_PATH` (`/_sakka/crawler-trap`) — a
///     constant, not a string literal, so the textual route extraction cannot
///     see it; asserted separately. Deliberately public: it exists to be
///     crawled, and a hit only feeds the honeypot IP blocklist.
///   - `.nest("/api", ...)` — governed by `all_routes_covered`,
///     `merged_subrouter_routes_are_exactly_allowlisted`, and
///     `every_served_route_is_governed` above.
///   - `.fallback_service(...)` — the published static reader site
///     (`ServeDir` over the build output + 404.html). Public by definition:
///     it serves only what `sakka build` rendered for anonymous readers.
const TOP_LEVEL_APP_ROUTES: &[TopLevelRoute] = &[
    TopLevelRoute {
        method: Method::GET,
        path: "/robots.txt",
        why_ungoverned: "public by design: dynamic robots.txt assembled from the DB \
                         crawler policy; read-only site metadata, no user data",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/media/{*path}",
        why_ungoverned: "self-gating handler: serve_media canonicalizes the path \
                         (symlink-escape regression test in api/mod.rs) and gates \
                         private rows per-request via can_view_private_media \
                         (session + space role), serving them Cache-Control: \
                         private,no-store; public rows are the published site's assets",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/_kanri",
        why_ungoverned: "public SPA shell: serves only the embedded kanri index.html; \
                         every data operation the SPA performs goes through /api/* \
                         which IS policy-governed",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/_kanri/",
        why_ungoverned: "public SPA shell: trailing-slash variant of /_kanri; same \
                         static-asset-only surface",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/_kanri/{*path}",
        why_ungoverned: "public SPA shell assets (JS/CSS/fonts) + client-side route \
                         rewrite to index.html; no data access outside governed /api/*",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/invite/{token}",
        why_ungoverned: "public invite landing page: serves the SPA shell via URL \
                         rewrite; the token is only validated and redeemed through \
                         governed /api routes (GET /api/invite/{token} is Public in \
                         ROUTE_POLICIES, redemption runs through the auth flow)",
    },
];

/// Slice serve/bootstrap.rs down to the region that builds the top-level routing
/// surface: from the `crawler_routes` builder through the `app` builder's
/// route section, ending at the app's first `.layer(` call. Both markers are
/// `expect`ed — if serve/bootstrap.rs is restructured, this test fails loudly instead of
/// silently scanning the wrong region.
fn serve_rs_top_level_region() -> &'static str {
    let source = include_str!("../serve/bootstrap.rs");
    let start = source.find("let crawler_routes = Router::new()").expect(
        "serve/bootstrap.rs must build `crawler_routes` — update serve_rs_top_level_region()",
    );
    let end = start
        + source[start..]
            .find(".layer(")
            .expect("the top-level `app` builder must end in .layer(...) calls");
    &source[start..end]
}

/// serve/bootstrap.rs's TOP-LEVEL `app` router must serve EXACTLY the routes classified
/// in `TOP_LEVEL_APP_ROUTES` (plus the honeypot constant, asserted here).
///
/// This closes the last enumeration gap: `all_routes_covered` and friends
/// govern everything nested under `/api`, but the top-level router — mounted
/// in front of `auth_middleware` — was previously scanned by NO test. All of
/// its routes are GET + public/self-gating today, so there is no live hole;
/// this gate exists so a future sensitive or mutating route added to the `app`
/// builder FAILS THE BUILD until a human either moves it under `/api` (+ a
/// ROUTE_POLICIES entry) or allowlists it above with a `why_ungoverned`
/// justification.
///
/// Reuses the same `extract_route_methods` textual scan as the `/api` parity
/// gates, pointed at the serve.rs region; structural pins (counts of
/// `.route(` / `Router::new()` / `.merge(` / `.nest(` / `.fallback_service(`
/// across the WHOLE file) catch what a literal-string scan cannot — routes
/// with constant paths, routes appended after the `.layer(` chain, or a new
/// router built elsewhere in serve/bootstrap.rs.
#[test]
fn top_level_app_router_is_exactly_allowlisted() {
    let source = include_str!("../serve/bootstrap.rs");
    let region = serve_rs_top_level_region();

    // 0. Documentation honesty: an allowlist entry without a reason is an
    //    undocumented hole — the exact thing this gate exists to prevent.
    let undocumented: Vec<_> = TOP_LEVEL_APP_ROUTES
        .iter()
        .filter(|r| r.why_ungoverned.trim().is_empty())
        .map(|r| (r.method.to_string(), r.path))
        .collect();
    assert!(
        undocumented.is_empty(),
        "TOP_LEVEL_APP_ROUTES entries missing a why_ungoverned reason: {undocumented:?}"
    );

    // 1. Literal-path routes served == allowlist, exactly.
    let served = extract_route_methods(region, "let crawler_routes");
    let allowlist: BTreeSet<(String, String)> = TOP_LEVEL_APP_ROUTES
        .iter()
        .map(|r| (r.method.to_string(), r.path.to_string()))
        .collect();
    let missing: Vec<_> = served.difference(&allowlist).collect();
    let stale: Vec<_> = allowlist.difference(&served).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "serve.rs top-level router out of sync with TOP_LEVEL_APP_ROUTES.\n  \
         Route served but NOT classified — it bypasses auth_middleware/enforce_policy \
         entirely; either move it under the /api nest (+ ROUTE_POLICIES entry) or add \
         it to TOP_LEVEL_APP_ROUTES with a why_ungoverned justification: {missing:?}\n  \
         Stale allowlist entry (no matching served route): {stale:?}"
    );

    // 2. Constant-path routes: exactly ONE `.route(` call in the region takes
    //    a non-literal path, and it must be the crawler honeypot. A second
    //    constant-path route (which the literal scan in step 1 cannot see)
    //    changes this count and fails here.
    let region_route_calls = region.matches(".route(").count();
    let region_literal_calls = region.matches(".route(\"").count();
    assert_eq!(
        region_route_calls - region_literal_calls,
        1,
        "expected exactly one constant-path .route() call (the crawler honeypot) on \
         the top-level router; a new constant-path route must be classified in \
         TOP_LEVEL_APP_ROUTES and asserted here"
    );
    assert!(
        region.contains(".route(crawlers::HONEYPOT_PATH"),
        "the single constant-path route must be the crawler honeypot \
         (GET sakka_security::crawlers::HONEYPOT_PATH — public trap by design; \
         hits only feed the honeypot IP blocklist)"
    );

    // 3. Structural pins over the WHOLE of serve.rs: no routing surface may
    //    exist outside the scanned region.
    assert_eq!(
        source.matches(".route(").count(),
        region_route_calls,
        ".route() call found in serve.rs OUTSIDE the scanned top-level region — \
         it escapes this gate; register it inside the crawler_routes/app builders \
         (before the .layer() chain) and classify it in TOP_LEVEL_APP_ROUTES"
    );
    assert_eq!(
        source.matches("Router::new()").count(),
        2,
        "serve/bootstrap.rs must build exactly two routers (crawler_routes + app); a new \
         router is an ungoverned routing surface until classified by this gate"
    );
    assert_eq!(
        source.matches(".merge(").count(),
        1,
        "exactly one .merge() (crawler_routes, which this gate scans); merging \
         another sub-router into `app` would smuggle in unclassified routes"
    );
    assert_eq!(
        source.matches(".nest(").count(),
        1,
        "exactly one .nest() expected in serve.rs (the /api sub-router)"
    );
    assert!(
        region.contains(".nest(\"/api\""),
        "the single .nest() must mount /api — that surface is governed by \
         ROUTE_POLICIES + OTHER_AUTHED_ROUTES via the parity tests above"
    );
    assert_eq!(
        source.matches(".fallback_service(").count(),
        1,
        "exactly one .fallback_service() (the published static reader site — \
         ServeDir over the build output; public by definition)"
    );
    assert_eq!(
        source.matches(".route_service(").count() + source.matches(".nest_service(").count(),
        0,
        "no .route_service()/.nest_service() expected in serve.rs; adding one \
         creates a routing surface this gate must be taught to classify"
    );
}

/// No phantom entries in ROUTE_POLICIES that don't match a real route.
///
/// Catches stale policy entries after route removal or path changes.
#[test]
fn no_phantom_policies() {
    let registered = protected_route_methods();
    let policy: BTreeSet<(String, String)> = ROUTE_POLICIES
        .iter()
        .map(|p| (p.method.to_string(), p.path.to_string()))
        .collect();
    let phantoms: Vec<_> = policy.difference(&registered).collect();
    assert!(
        phantoms.is_empty(),
        "ROUTE_POLICIES (method, path) with no matching route in router():\n  {phantoms:?}"
    );
}

/// Every entry in ROUTE_POLICIES must be resolvable by `policy::lookup` both
/// with and without the `/api` prefix. This guards against the HashMap key
/// format drifting from the paths stored in the table.
#[test]
fn every_policy_entry_resolves_and_api_prefix_is_stripped() {
    for p in policy::ROUTE_POLICIES {
        assert_eq!(
            policy::lookup(&p.method, p.path),
            Some(p.auth),
            "un-prefixed lookup must resolve {} {}",
            p.method,
            p.path
        );
        let prefixed = format!("/api{}", p.path);
        assert_eq!(
            policy::lookup(&p.method, &prefixed),
            Some(p.auth),
            "prefixed lookup must resolve {} {}",
            p.method,
            prefixed
        );
    }
}
