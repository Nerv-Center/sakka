//! Route authorization enforcement tests.
//!
//! These tests verify that:
//! 1. Protected routes reject unauthenticated requests (401)
//! 2. Admin routes reject non-admin users (403)
//! 3. Every registered route has a policy entry (coverage)
//!
//! **If you add a new route to the router, add a corresponding entry to
//! ROUTE_POLICIES.** The `all_routes_covered` test will fail otherwise.

use super::*;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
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
    let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
    let token_hash =
        auth::hash_password("enforcement-test-global-token").expect("hash");
    Arc::new(AppState {
        api_token_hash: Some(token_hash),
        ..crate::serve::test_app_state(tmp, pool.clone()).await
    })
}

/// Create a user with the given role and return a raw session token.
async fn create_user_session(
    pool: &sakka_db::Pool,
    username: &str,
    role: sakka_db::users::Role,
) -> String {
    let hash = auth::hash_password("test-password-12345").expect("hash");
    let id = sakka_db::users::create(pool, username, &hash, role)
        .await
        .expect("create user");
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604800)
        .await
        .expect("create session");
    token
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
fn build_request(
    method: &Method,
    path: &str,
    cookie: Option<&str>,
) -> Request<Body> {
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

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth != AuthLevel::Public) {
        let req = build_request(&p.method, p.path, None);
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status() != StatusCode::UNAUTHORIZED {
            failures.push(format!(
                "{} {} -> {} (expected 401)",
                p.method, p.path, resp.status()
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
    let token = create_user_session(
        &state.pool,
        "viewer1",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (viewer must not get 2xx from admin route)",
                p.method, p.path, resp.status()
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
    let token = create_user_session(
        &state.pool,
        "author1",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (author must not get 2xx from admin route)",
                p.method, p.path, resp.status()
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
    let token = create_user_session(
        &state.pool,
        "admin1",
        sakka_db::users::Role::Admin,
    )
    .await;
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

    for p in ROUTE_POLICIES.iter().filter(|p| space_levels.contains(&p.auth)) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();
        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (non-member must not get 2xx from a space-scoped route)",
                p.method, p.path, resp.status()
            ));
        }
    }
    assert!(failures.is_empty(),
        "Space-scoped routes returning success to a non-member:\n  {}",
        failures.join("\n  "));
}

/// Routes whose gate is bespoke (HandlerGated) and which HAVE a behavioral test
/// proving they deny the relevant unauthorized principal. Adding a route here is
/// the promise that such a test exists (in this file or rbac_http_test.rs).
const HANDLER_GATED_TESTED: &[(Method, &str)] = &[
    // POST /spaces/.../posts: write_no_space_role_post_create_denied
    (Method::POST,   "/spaces/{space}/{category}/posts"),
    // PUT /spaces/.../posts/{slug}: update_post_non_owner_non_editor_denied
    (Method::PUT,    "/spaces/{space}/{category}/posts/{slug}"),
    // DELETE /spaces/.../posts/{slug}: delete_post_non_owner_non_editor_denied
    (Method::DELETE, "/spaces/{space}/{category}/posts/{slug}"),
    // POST /spaces/.../posts/{slug}/move: move_post_non_owner_non_editor_denied
    (Method::POST,   "/spaces/{space}/{category}/posts/{slug}/move"),
    // GET /posts/readable: readable_excludes_private_space_not_joined
    (Method::GET,    "/posts/readable"),
    // GET /media: media_list_non_member_omits_private_space_files
    (Method::GET,    "/media"),
    // POST /media: media_upload_no_write_role_denied
    (Method::POST,   "/media"),
    // DELETE /media/{*filename}: media_delete_non_owner_denied
    (Method::DELETE, "/media/{*filename}"),
    // PUT /media/visibility/{*path}: media_visibility_non_owner_denied
    (Method::PUT,    "/media/visibility/{*path}"),
    // GET /git/history/...: git_history_no_role_private_space_gets_404
    (Method::GET,    "/git/history/{space}/{category}/{slug}"),
    // GET /git/version/...: git_version_no_role_private_space_gets_404
    (Method::GET,    "/git/version/{commit_id}/{space}/{category}/{slug}"),
    // GET /git/diff/...: git_diff_no_role_private_space_gets_404
    (Method::GET,    "/git/diff/{commit_id}/{space}/{category}/{slug}"),
    // POST /git/restore: git_restore_no_space_role_denied
    (Method::POST,   "/git/restore"),
    // POST /preview: preview_no_write_role_gets_403
    (Method::POST,   "/preview"),
    // GET /spaces/{space}/permissions/me: permissions_me_no_role_private_space_gets_404
    (Method::GET,    "/spaces/{space}/permissions/me"),
    // GET /spaces/{space}/members: space_members_reader_denied
    (Method::GET,    "/spaces/{space}/members"),
    // GET /spaces/.../shares: draft_author_can_share_non_author_cannot
    (Method::GET,    "/spaces/{space}/{category}/posts/{slug}/shares"),
    // POST /spaces/.../shares: draft_author_can_share_non_author_cannot
    (Method::POST,   "/spaces/{space}/{category}/posts/{slug}/shares"),
    // DELETE /spaces/.../shares/{username}: remove_share_non_author_gets_404
    (Method::DELETE, "/spaces/{space}/{category}/posts/{slug}/shares/{username}"),
    // POST /auth/lsp-ticket: lsp_ticket_no_write_role_gets_403
    (Method::POST,   "/auth/lsp-ticket"),
];

/// Every `HandlerGated` route in ROUTE_POLICIES must be registered in
/// `HANDLER_GATED_TESTED` — i.e. someone wrote a behavioral test for it. This is
/// what stops a bespoke gate from being silently dropped.
#[test]
fn handler_gated_routes_are_registered() {
    let policy: BTreeSet<(String, &str)> = ROUTE_POLICIES.iter()
        .filter(|p| matches!(p.auth, AuthLevel::HandlerGated(_)))
        .map(|p| (p.method.to_string(), p.path))
        .collect();
    let registered: BTreeSet<(String, &str)> = HANDLER_GATED_TESTED.iter()
        .map(|(m, path)| (m.to_string(), *path))
        .collect();

    let missing: Vec<_> = policy.difference(&registered).collect();
    let stale: Vec<_> = registered.difference(&policy).collect();
    assert!(missing.is_empty() && stale.is_empty(),
        "HandlerGated registry out of sync.\n  Missing a test (add after writing one): {missing:?}\n  Stale (route no longer HandlerGated): {stale:?}");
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
    sakka_db::api_tokens::create(
        &state.pool,
        uid,
        "encoder",
        &hash_baitai,
        "baitai",
        None,
    )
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
    sakka_db::api_tokens::create(
        &state.pool,
        uid,
        "personal",
        &hash_user,
        "user",
        None,
    )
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
/// `fn router()`. A path can register multiple methods via chaining
/// (`get(h).post(h2)`); each becomes its own pair. Quote-aware paren-matching
/// bounds each `.route(...)` so a later route's method isn't misattributed.
fn extract_route_methods(source: &str) -> BTreeSet<(String, String)> {
    let fn_start = source.find("pub fn router(").expect("pub fn router must exist in mod.rs");
    let rest = &source[fn_start..];
    let fn_end = rest.find("\n#[").or_else(|| rest.find("\npub struct ")).unwrap_or(rest.len());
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
                if esc { esc = false; } else if c == '\\' { esc = true; } else if c == '"' { in_str = false; }
            } else {
                match c {
                    '"' => in_str = true,
                    '(' => depth += 1,
                    ')' => { depth -= 1; if depth == 0 { close = j; break; } }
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
                    for (tok, m) in [("get(", "GET"), ("post(", "POST"), ("put(", "PUT"), ("delete(", "DELETE"), ("patch(", "PATCH")] {
                        if seg.contains(tok) { out.insert((m.to_string(), path.to_string())); }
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
    let source = include_str!("mod.rs");
    let registered = extract_route_methods(source);
    let policy: BTreeSet<(String, String)> =
        ROUTE_POLICIES.iter().map(|p| (p.method.to_string(), p.path.to_string())).collect();
    let missing: Vec<_> = registered.difference(&policy).collect();
    assert!(missing.is_empty(),
        "Router (method, path) missing from ROUTE_POLICIES (would fail-closed 403 at runtime):\n  {missing:?}");
}

/// No phantom entries in ROUTE_POLICIES that don't match a real route.
///
/// Catches stale policy entries after route removal or path changes.
#[test]
fn no_phantom_policies() {
    let source = include_str!("mod.rs");
    let registered = extract_route_methods(source);
    let policy: BTreeSet<(String, String)> =
        ROUTE_POLICIES.iter().map(|p| (p.method.to_string(), p.path.to_string())).collect();
    let phantoms: Vec<_> = policy.difference(&registered).collect();
    assert!(phantoms.is_empty(),
        "ROUTE_POLICIES (method, path) with no matching route in router():\n  {phantoms:?}");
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
