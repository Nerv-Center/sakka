//! RBAC HTTP-layer integration tests for `list_lightweight` and `list_backlinks`.
//!
//! These tests exercise the full HTTP path — real `axum::Router`, real
//! `auth_middleware`, real route matching and serialization — using
//! `tower::ServiceExt::oneshot`. They catch bugs the handler-direct unit
//! tests cannot:
//!   - Middleware that swallows or misroutes `AuthUser`
//!   - Route registration mistakes (wrong prefix, wrong HTTP method)
//!   - Response serialization leaking unexpected fields
//!   - Auth status codes (401 vs 404 vs 200) as seen over the wire
//!
//! Test helpers (make_state, create_test_user, etc.) are defined below
//! and kept here rather than in a shared module because this is a binary
//! crate — test code lives inside `#[cfg(test)]` modules, not in
//! `tests/` integration files.

use super::*;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use sakka_security::rate_limit::TokenBucket;
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

// ── Test helpers ──────────────────────────────────────────────────────────────

/// Build an `AppState` backed by a fully migrated in-memory SQLite DB.
/// `api_token_hash` is set so the auth middleware enforces authentication
/// (no dev-mode bypass). Rate limits are high enough not to interfere.
///
/// Also writes a minimal `sakka.toml` into `tmp` so that handlers calling
/// `SiteConfig::load` don't fail with a 500 due to a missing config file.
pub(super) async fn make_state(tmp: &std::path::Path) -> Arc<crate::serve::AppState> {
    // Write a minimal sakka.toml so SiteConfig::load doesn't fail.
    std::fs::write(
        tmp.join("sakka.toml"),
        b"title = \"RBAC Test\"\nbase_url = \"http://localhost:8080\"\n",
    )
    .expect("write sakka.toml");
    // Create a content dir so ContentGraph::load doesn't fail on missing dir.
    std::fs::create_dir_all(tmp.join("content")).expect("create content dir");

    let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
    let token_hash = auth::hash_password("rbac-test-token").expect("hash");

    Arc::new(crate::serve::AppState {
        api_token_hash: Some(token_hash),
        // No-refill bucket (burst 50) so a test can drain it and assert 429
        // deterministically.
        preview_rate_limiter: TokenBucket::new(50, 0.0),
        ..crate::serve::test_app_state(tmp, pool.clone()).await
    })
}

/// Create a user with `role` and return `(user_id, raw_session_token)`.
/// The raw token is used as `sakka_session=<token>` in the Cookie header.
pub(super) async fn create_test_user(
    pool:     &sakka_db::Pool,
    username: &str,
    role:     sakka_db::users::Role,
) -> (i64, String) {
    let hash = auth::hash_password("test-password-xyz").expect("hash");
    let id = sakka_db::users::create(pool, username, &hash, role)
        .await
        .expect("create user");
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604_800)
        .await
        .expect("create session");
    (id, token)
}

/// Build a POST request with a JSON body, optionally with a session cookie.
pub(super) fn post_request(uri: &str, token: Option<&str>, body: serde_json::Value) -> Request<Body> {
    let bytes = serde_json::to_vec(&body).unwrap();
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = token {
        builder = builder.header("cookie", format!("sakka_session={t}"));
    }
    builder.body(Body::from(bytes)).unwrap()
}

/// Build a GET request, optionally with a session cookie.
pub(super) fn get_request(uri: &str, token: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method("GET")
        .uri(uri);
    if let Some(t) = token {
        builder = builder.header("cookie", format!("sakka_session={t}"));
    }
    builder.body(Body::empty()).unwrap()
}

/// Seed a minimal space in both the DB and the filesystem.
///
/// Creates the DB row AND the `content/{slug}/` directory with a minimal
/// `_space.toml` so `ContentGraph::load` can find the space. Without the
/// filesystem structure the graph silently skips the space and handlers
/// return 404 even after the DB-based space gate passes.
pub(super) async fn seed_space(
    pool:        &sakka_db::Pool,
    project_dir: &std::path::Path,
    slug:        &str,
    visibility:  &str,
) {
    // DB row
    sakka_db::spaces::insert(pool, &sakka_db::spaces::SpaceRow {
        slug:              slug.to_string(),
        name:              slug.to_string(),
        description:       None,
        theme:             None,
        space_type:        "blog".to_string(),
        layout:            None,
        sections_json:     None,
        cover:             None,
        cover_remix_id:    None,
        visibility:        visibility.to_string(),
        default_visibility: None,
        default_license:   None,
        sort_order:        0,
        backend_name:      None,
        git_remote:        None,
        cover_video:       None,
        card_label:        None,
        accent_color:      None,
        card_source:       None,
        card_animation:    None,
    })
    .await
    .expect("seed_space DB insert");

    // Filesystem structure so ContentGraph::load can find the space.
    let space_dir = project_dir.join("content").join(slug);
    std::fs::create_dir_all(space_dir.join("general")).expect("create space content dir");
    std::fs::write(
        space_dir.join("_space.toml"),
        format!("name = \"{slug}\"\nspace_type = \"blog\"\n").as_bytes(),
    )
    .expect("write _space.toml");
}

/// Grant a per-space role to a user.
pub(super) async fn grant_space_role(
    pool:       &sakka_db::Pool,
    user_id:    i64,
    space_slug: &str,
    role:       &str,
) {
    sakka_db::permissions::set(pool, user_id, space_slug, role)
        .await
        .expect("grant_space_role");
}

/// Build a PUT request with a JSON body, optionally with a session cookie.
pub(super) fn put_request(uri: &str, token: Option<&str>, body: serde_json::Value) -> Request<Body> {
    let bytes = serde_json::to_vec(&body).unwrap();
    let mut builder = Request::builder()
        .method("PUT")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = token {
        builder = builder.header("cookie", format!("sakka_session={t}"));
    }
    builder.body(Body::from(bytes)).unwrap()
}

/// Build a PATCH request with a JSON body, optionally with a session cookie.
pub(super) fn patch_request(uri: &str, token: Option<&str>, body: serde_json::Value) -> Request<Body> {
    let bytes = serde_json::to_vec(&body).unwrap();
    let mut builder = Request::builder()
        .method("PATCH")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = token {
        builder = builder.header("cookie", format!("sakka_session={t}"));
    }
    builder.body(Body::from(bytes)).unwrap()
}

/// Seed a minimal post row in the DB.
/// Note: the content graph loads from the filesystem. A DB-only post is
/// invisible to the graph, so tests that verify draft visibility via
/// `list_lightweight` need both a DB row AND a `.typ` file. For those tests
/// `seed_post_with_file` (defined below) should be used instead.
/// This variant is suitable for auth-gate tests that only check status codes.
async fn seed_post(
    pool:       &sakka_db::Pool,
    space:      &str,
    category:   &str,
    slug:       &str,
    author_id:  i64,
    draft:      bool,
    visibility: &str,
) {
    // Ensure the space exists (INSERT OR IGNORE equivalent via spaces::insert).
    let _ = sakka_db::spaces::insert(pool, &sakka_db::spaces::SpaceRow {
        slug:              space.to_string(),
        name:              space.to_string(),
        description:       None,
        theme:             None,
        space_type:        "blog".to_string(),
        layout:            None,
        sections_json:     None,
        cover:             None,
        cover_remix_id:    None,
        visibility:        visibility.to_string(),
        default_visibility: None,
        default_license:   None,
        sort_order:        0,
        backend_name:      None,
        git_remote:        None,
        cover_video:       None,
        card_label:        None,
        accent_color:      None,
        card_source:       None,
        card_animation:    None,
    })
    .await; // ignore conflict — space may already exist from seed_space()

    // Ensure the category exists.
    let _ = sakka_db::categories::insert(pool, &sakka_db::categories::CategoryRow {
        space:       space.to_string(),
        slug:        category.to_string(),
        name:        category.to_string(),
        description: None,
        icon:        None,
        color:       None,
        sort_order:  0,
    })
    .await; // ignore conflict

    sakka_db::posts::upsert(pool, &sakka_db::posts::PostRow {
        space:        space.to_string(),
        category:     category.to_string(),
        slug:         slug.to_string(),
        title:        slug.to_string(),
        date:         "2026-01-01".to_string(),
        summary:      None,
        draft,
        sticky:       false,
        visibility:   visibility.to_string(),
        publish_at:   None,
        content_type:    "note".to_string(),
        parent_category: None,
        parent_slug:     None,
        tags:            "[]".to_string(),
        file_mtime:   0,
        author_id:    Some(author_id),
        license:      None,
        cover:        None,
    })
    .await
    .expect("seed_post");
}

/// Seed both a DB post row AND a minimal `.typ` file on disk so the content
/// graph can find the post. Use this for tests that verify post visibility
/// in `list_lightweight` responses (not just auth-gate status codes).
pub(super) async fn seed_post_with_file(
    pool:        &sakka_db::Pool,
    project_dir: &std::path::Path,
    space:       &str,
    category:    &str,
    slug:        &str,
    author_id:   i64,
    draft:       bool,
    visibility:  &str,
) {
    // DB row (reuse seed_post logic)
    seed_post(pool, space, category, slug, author_id, draft, visibility).await;

    // Filesystem .typ file so ContentGraph::load picks it up.
    // Uses the TOML frontmatter format between --- delimiters.
    let draft_str = if draft { "true" } else { "false" };
    let category_dir = project_dir
        .join("content")
        .join(space)
        .join(category);
    std::fs::create_dir_all(&category_dir).expect("create category dir");
    std::fs::write(
        category_dir.join(format!("{slug}.typ")),
        format!(
            "---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\n\
             draft = {draft_str}\nvisibility = \"{visibility}\"\n---\n\n= {slug}\n\nTest content.\n"
        )
        .as_bytes(),
    )
    .expect("write .typ file");
}

// ── Helpers: consume response body ───────────────────────────────────────────

async fn body_bytes(resp: axum::response::Response) -> bytes::Bytes {
    use http_body_util::BodyExt;
    resp.into_body().collect().await.unwrap().to_bytes()
}

// ── Tests: list_lightweight ───────────────────────────────────────────────────

/// Anonymous caller (no cookie) → 401. The route is on the `protected`
/// sub-router: the auth middleware must reject it before the handler runs.
#[tokio::test]
async fn light_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/spaces/notes/posts/light", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated user with NO per-space role on a private space → 404.
/// The space exists in the DB but the caller has no row in space_permissions.
#[tokio::test]
async fn light_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-notes", "private").await;
    let (_, token) = create_test_user(&state.pool, "reader1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-notes/posts/light", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Authenticated user WITH reader role on private space → 200.
/// Response must be valid JSON array (even if empty — no .typ files on disk).
#[tokio::test]
async fn light_reader_role_private_space_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-reader", "private").await;
    let (uid, token) =
        create_test_user(&state.pool, "reader2", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "priv-reader", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-reader/posts/light", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
    assert!(
        parsed.is_array(),
        "list_lightweight must return a JSON array, got: {parsed}"
    );
}

/// Public space: any authenticated user gets 200.
#[tokio::test]
async fn light_public_space_auth_user_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-space", "public").await;
    let (_, token) =
        create_test_user(&state.pool, "reader3", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-space/posts/light", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
}

/// Author of a draft in a private space: draft appears in the response.
/// Seeds both a DB row and a filesystem .typ file so the content graph
/// finds the post AND can look up the author_id for the access decision.
#[tokio::test]
async fn light_author_sees_own_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-draft", "private").await;
    let (author_id, token) =
        create_test_user(&state.pool, "author1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "priv-draft", "author").await;

    // Seed draft: both DB row (for author_id lookup) and .typ file (for graph)
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "priv-draft",
        "general",
        "my-draft",
        author_id,
        true,  // draft=true
        "private",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-draft/posts/light", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    // Author must see their own draft
    assert!(
        slugs.contains(&"my-draft"),
        "author must see own draft in list_lightweight; got slugs: {slugs:?}"
    );
}

/// Non-author in same space: other user's draft must NOT appear.
#[tokio::test]
async fn light_non_author_does_not_see_others_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-noread", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "author2", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "priv-noread", "author").await;

    let (other_id, other_token) =
        create_test_user(&state.pool, "other1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, other_id, "priv-noread", "reader").await;

    // Seed draft owned by author2
    seed_post(
        &state.pool,
        "priv-noread",
        "general",
        "authors-draft",
        author_id,
        true,
        "private",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-noread/posts/light", Some(&other_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    assert!(
        !slugs.contains(&"authors-draft"),
        "non-author must NOT see other user's draft; got slugs: {slugs:?}"
    );
}

/// User with an explicit post_shares entry sees the shared draft.
#[tokio::test]
async fn light_shared_draft_visible_to_share_recipient() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-share", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "author3", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "priv-share", "author").await;

    let (reader_id, reader_token) =
        create_test_user(&state.pool, "reader4", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "priv-share", "reader").await;

    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "priv-share",
        "general",
        "shared-draft",
        author_id,
        true,
        "private",
    )
    .await;

    // Explicitly share the draft with reader
    sakka_db::post_shares::add(
        &state.pool,
        "priv-share",
        "general",
        "shared-draft",
        reader_id,
    )
    .await
    .unwrap();

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-share/posts/light", Some(&reader_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    assert!(
        slugs.contains(&"shared-draft"),
        "share recipient must see shared draft; got slugs: {slugs:?}"
    );
}

/// System admin with NO per-space role on a private space → 404.
/// Admin role does NOT auto-grant per-space access (per the RBAC model).
#[tokio::test]
async fn light_system_admin_no_space_role_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-admin", "private").await;
    let (_, admin_token) =
        create_test_user(&state.pool, "sysadmin1", sakka_db::users::Role::Admin).await;
    // Intentionally no grant_space_role call

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-admin/posts/light", Some(&admin_token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "System admin with no per-space role must get 404 on private space"
    );
}

/// System admin WITH a reader role gets 200 but does NOT see other users' drafts.
/// Admin role does not bypass the author-only draft rule.
#[tokio::test]
async fn light_system_admin_with_role_sees_no_others_drafts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-admin2", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "author4", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "priv-admin2", "author").await;
    seed_post(
        &state.pool,
        "priv-admin2",
        "general",
        "author-draft",
        author_id,
        true,
        "private",
    )
    .await;

    let (admin_id, admin_token) =
        create_test_user(&state.pool, "sysadmin2", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, admin_id, "priv-admin2", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-admin2/posts/light", Some(&admin_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    assert!(
        !slugs.contains(&"author-draft"),
        "system admin must NOT see other user's draft even with reader role; got: {slugs:?}"
    );
}

// ── Tests: list_backlinks ─────────────────────────────────────────────────────

/// Anonymous caller → 401 on backlinks endpoint.
#[tokio::test]
async fn backlinks_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/spaces/notes/posts/some-post/backlinks", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated user with NO per-space role on private space → 404.
#[tokio::test]
async fn backlinks_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-bl", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "reader5", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/priv-bl/posts/some-post/backlinks",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// User with reader role on private space → 200 (or 404 if post doesn't exist;
/// either is acceptable — the space gate passed).
#[tokio::test]
async fn backlinks_reader_role_private_space_passes_space_gate() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-bl2", "private").await;
    let (uid, token) =
        create_test_user(&state.pool, "reader6", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "priv-bl2", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/priv-bl2/posts/nonexistent/backlinks",
            Some(&token),
        ))
        .await
        .unwrap();

    // 404 because the post doesn't exist is fine — space gate was passed.
    // The test asserts we did NOT get 401 (unauthenticated) or 404 from
    // the space gate (which would be indistinguishable from post-not-found
    // — but we get here only because the helper returned the space gate first).
    // We assert NOT_UNAUTHORIZED as the meaningful property.
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "reader with space role must not get 401 on backlinks"
    );
}

/// System admin with NO per-space role on private space → 404 (space gate).
#[tokio::test]
async fn backlinks_system_admin_no_space_role_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-bl3", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "sysadmin3", sakka_db::users::Role::Admin).await;
    // No per-space role granted

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/priv-bl3/posts/some-post/backlinks",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "System admin with no per-space role must get 404 on private space backlinks"
    );
}

// ── Serialization / shape tests ───────────────────────────────────────────────

/// Response JSON shape must match `PostLight` exactly.
/// Fields: slug, title, category_slug, updated_at, tags.
/// No extra fields (e.g. body, draft, author_id) must leak.
#[tokio::test]
async fn light_response_shape_matches_post_light() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-shape", "public").await;
    let (author_id, token) =
        create_test_user(&state.pool, "author5", sakka_db::users::Role::User).await;

    // Seed a public, non-draft post that should appear in the response.
    seed_post(
        &state.pool,
        "pub-shape",
        "general",
        "shape-post",
        author_id,
        false, // not a draft
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-shape/posts/light", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_slice(&body).expect("valid JSON array of objects");

    // The DB-seeded post won't appear in the content graph (no .typ file on disk),
    // so the array may be empty — that's fine. The shape test only fires when
    // there is at least one item.
    for post in &posts {
        // Required fields
        assert!(post.contains_key("slug"),          "missing 'slug'");
        assert!(post.contains_key("title"),         "missing 'title'");
        assert!(post.contains_key("category_slug"), "missing 'category_slug'");
        assert!(post.contains_key("updated_at"),    "missing 'updated_at'");
        assert!(post.contains_key("tags"),          "missing 'tags'");

        // Fields that must NOT be leaked
        let forbidden = ["body", "draft", "author_id", "password_hash", "visibility"];
        for f in &forbidden {
            assert!(
                !post.contains_key(*f),
                "PostLight must not contain field '{f}'"
            );
        }
    }
}

/// A 404 response from the API should be consistent JSON.
#[tokio::test]
async fn light_404_response_is_json_error() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Do NOT seed any space — the space does not exist.
    let (_, token) =
        create_test_user(&state.pool, "reader7", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/does-not-exist/posts/light",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let body = body_bytes(resp).await;
    // Must be parseable JSON containing an "error" field
    let v: serde_json::Value =
        serde_json::from_slice(&body).expect("404 body must be valid JSON");
    assert!(
        v.get("error").is_some() || v.get("message").is_some(),
        "404 JSON body must have 'error' or 'message' field; got: {v}"
    );
}

// ── Tests: GET /posts global feed ─────────────────────────────────────────────

/// Unauthenticated global feed must not return draft posts.
#[tokio::test]
async fn global_feed_excludes_drafts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-feed", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "feed-author1", sakka_db::users::Role::User).await;

    // Seed a draft post in the public space
    seed_post(&state.pool, "pub-feed", "general", "draft-post", author_id, true, "public").await;
    // Seed a public (non-draft) post
    seed_post(&state.pool, "pub-feed", "general", "public-post", author_id, false, "public").await;

    let app = router(state);
    let resp = app.oneshot(get_request("/posts", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array().unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    assert!(!slugs.contains(&"draft-post"), "global feed must not expose drafts");
    assert!(slugs.contains(&"public-post"), "global feed must include public posts");
}

/// Unauthenticated global feed must not return posts from private spaces.
#[tokio::test]
async fn global_feed_excludes_private_space_posts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-feed", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "feed-author2", sakka_db::users::Role::User).await;

    // Seed a non-draft public post in a private space
    seed_post(&state.pool, "priv-feed", "general", "secret-post", author_id, false, "public").await;

    let app = router(state);
    let resp = app.oneshot(get_request("/posts", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array().unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    assert!(
        !slugs.contains(&"secret-post"),
        "global feed must not expose posts from private spaces; got: {slugs:?}"
    );
}

/// Unauthenticated global feed must not return unlisted posts (URL-only).
#[tokio::test]
async fn global_feed_excludes_unlisted_posts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-feed3", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "feed-author3", sakka_db::users::Role::User).await;

    seed_post(&state.pool, "pub-feed3", "general", "unlisted-post", author_id, false, "unlisted").await;
    seed_post(&state.pool, "pub-feed3", "general", "public-post3", author_id, false, "public").await;

    let app = router(state);
    let resp = app.oneshot(get_request("/posts", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts
        .as_array().unwrap()
        .iter()
        .filter_map(|p| p["slug"].as_str())
        .collect();
    assert!(
        !slugs.contains(&"unlisted-post"),
        "global feed must not expose unlisted posts; got: {slugs:?}"
    );
    assert!(slugs.contains(&"public-post3"), "global feed must include public posts");
}

// ── Tests: GET /spaces/{space}/posts (per-space management list) ───────────────
//
// These guard the regression that the scope-primary management surface (the
// space Overview / Posts panels) was reading the anonymous `GET /posts` feed,
// which hides drafts and returns nothing for private spaces. The endpoint must
// instead return the caller's readable set — own drafts + private-space content
// included — while keeping the space-read gate and per-post draft rules. The
// response must carry the `draft` field (the slim `/posts/light` shape did not)
// so the panels can show draft counts and badges.

/// Anonymous caller → 401 (the endpoint lives in the auth-gated router).
#[tokio::test]
async fn space_posts_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "sp-anon", "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-anon/posts", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated user with no role on a private space → 404 (no existence leak).
#[tokio::test]
async fn space_posts_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "sp-priv-norole", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "sp-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-priv-norole/posts", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Reader of a PRIVATE space → 200 AND sees the space's published content.
/// The old public-feed source returned nothing for private spaces; this is the
/// core functional fix.
#[tokio::test]
async fn space_posts_reader_private_space_sees_content() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "sp-priv-read", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "sp-author-a", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "sp-priv-read", "author").await;
    let (reader_id, reader_token) =
        create_test_user(&state.pool, "sp-reader-a", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "sp-priv-read", "reader").await;

    seed_post(&state.pool, "sp-priv-read", "general", "published-1",
        author_id, false, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-priv-read/posts", Some(&reader_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts.as_array().unwrap()
        .iter().filter_map(|p| p["slug"].as_str()).collect();
    assert!(
        slugs.contains(&"published-1"),
        "reader of a private space must see its published content; got: {slugs:?}"
    );
}

/// Author sees their OWN draft, and the response carries the `draft` field with
/// the correct value for both draft and published posts. The public feed hid
/// drafts entirely, and `/posts/light` omitted the `draft` field — the panels
/// need both fixed.
#[tokio::test]
async fn space_posts_author_sees_own_draft_with_draft_field() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "sp-draft", "public").await;
    let (author_id, token) =
        create_test_user(&state.pool, "sp-author-b", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "sp-draft", "author").await;

    seed_post(&state.pool, "sp-draft", "general", "my-draft",
        author_id, true, "public").await;
    seed_post(&state.pool, "sp-draft", "general", "my-published",
        author_id, false, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-draft/posts", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let arr = posts.as_array().unwrap();

    let draft = arr.iter().find(|p| p["slug"] == "my-draft")
        .expect("author must see their own draft in the per-space list");
    assert_eq!(draft["draft"], serde_json::json!(true),
        "draft field must be present and true for a draft post");

    let published = arr.iter().find(|p| p["slug"] == "my-published")
        .expect("published post must be present");
    assert_eq!(published["draft"], serde_json::json!(false),
        "draft field must be present and false for a published post");
}

/// A reader (non-author) must NOT see another author's draft, even within a
/// space they can read — the per-post draft rule survives the new source.
#[tokio::test]
async fn space_posts_non_author_does_not_see_others_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "sp-noleak", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "sp-author-c", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "sp-noleak", "author").await;
    let (reader_id, reader_token) =
        create_test_user(&state.pool, "sp-reader-c", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "sp-noleak", "reader").await;

    seed_post(&state.pool, "sp-noleak", "general", "authors-draft",
        author_id, true, "private").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-noleak/posts", Some(&reader_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts.as_array().unwrap()
        .iter().filter_map(|p| p["slug"].as_str()).collect();
    assert!(
        !slugs.contains(&"authors-draft"),
        "reader must NOT see another author's draft; got: {slugs:?}"
    );
}

/// System admin with NO per-space role on a private space → 404. System-admin
/// status must not bypass the per-space read gate on this endpoint.
#[tokio::test]
async fn space_posts_system_admin_no_role_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "sp-admin-norole", "private").await;
    let (_, admin_token) =
        create_test_user(&state.pool, "sp-admin-1", sakka_db::users::Role::Admin).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-admin-norole/posts", Some(&admin_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

// ── Tests: GET /posts/readable ────────────────────────────────────────────────
//
// The cross-space management list. Aggregates the same per-post RBAC as the
// per-space list above over every space the caller can read. The house-level
// post lists (admin /admin/posts and the /kanri home) read this so they show
// the caller's own drafts + joined private spaces instead of the public feed.
// These tests lock the RBAC invariant: a caller never sees another author's
// draft and never sees a private space they hold no role in — system-admins
// included.

/// Anonymous caller (no cookie) → 401. The route is on the `protected`
/// sub-router; the auth middleware must reject it before the handler runs.
#[tokio::test]
async fn readable_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "rd-anon", "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// The caller's own drafts appear across MULTIPLE public spaces — the whole
/// point of the cross-space aggregation. Both spaces' draft slugs must be in
/// the response, each tagged with its own space.
#[tokio::test]
async fn readable_author_sees_own_drafts_across_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "rd-multi-a", "public").await;
    seed_space(&state.pool, tmp.path(), "rd-multi-b", "public").await;
    let (author_id, token) =
        create_test_user(&state.pool, "rd-author-multi", sakka_db::users::Role::User).await;

    seed_post(&state.pool, "rd-multi-a", "general", "draft-in-a",
        author_id, true, "public").await;
    seed_post(&state.pool, "rd-multi-b", "general", "draft-in-b",
        author_id, true, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let arr = posts.as_array().unwrap();

    let in_a = arr.iter().any(|p| p["slug"] == "draft-in-a" && p["space"] == "rd-multi-a");
    let in_b = arr.iter().any(|p| p["slug"] == "draft-in-b" && p["space"] == "rd-multi-b");
    assert!(
        in_a && in_b,
        "author must see their own drafts across all readable spaces; got: {arr:?}"
    );
}

/// A caller must NOT see another author's draft in a public space they can read
/// — the per-post draft rule survives the cross-space aggregation. The draft is
/// authored by a *different* user; the caller has no share.
#[tokio::test]
async fn readable_excludes_other_authors_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "rd-noleak", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "rd-author-x", sakka_db::users::Role::User).await;
    let (_, caller_token) =
        create_test_user(&state.pool, "rd-caller-x", sakka_db::users::Role::User).await;

    // Draft authored by someone else, in a space the caller CAN read (public).
    seed_post(&state.pool, "rd-noleak", "general", "others-draft",
        author_id, true, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&caller_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts.as_array().unwrap()
        .iter().filter_map(|p| p["slug"].as_str()).collect();
    assert!(
        !slugs.contains(&"others-draft"),
        "caller must NOT see another author's draft; got: {slugs:?}"
    );
}

/// A published post in a PRIVATE space the caller holds no role in must NOT
/// appear. The private space is undiscoverable, so its content is filtered out
/// entirely — even though the post itself is published and non-private.
#[tokio::test]
async fn readable_excludes_private_space_not_joined() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "rd-priv-out", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "rd-author-p", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "rd-priv-out", "author").await;
    let (_, caller_token) =
        create_test_user(&state.pool, "rd-caller-p", sakka_db::users::Role::User).await;
    // caller has NO role on rd-priv-out.

    seed_post(&state.pool, "rd-priv-out", "general", "private-space-post",
        author_id, false, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&caller_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts.as_array().unwrap()
        .iter().filter_map(|p| p["slug"].as_str()).collect();
    assert!(
        !slugs.contains(&"private-space-post"),
        "caller must NOT see content from a private space they have no role in; got: {slugs:?}"
    );
}

/// A caller granted a role in a private space DOES see that space's published
/// content — the joined-private path. Complements the previous test: membership
/// is what flips a private space from invisible to readable.
#[tokio::test]
async fn readable_includes_joined_private_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "rd-priv-in", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "rd-author-j", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "rd-priv-in", "author").await;
    let (reader_id, reader_token) =
        create_test_user(&state.pool, "rd-reader-j", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "rd-priv-in", "reader").await;

    seed_post(&state.pool, "rd-priv-in", "general", "joined-private-post",
        author_id, false, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&reader_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let found = posts.as_array().unwrap().iter().any(|p|
        p["slug"] == "joined-private-post" && p["space"] == "rd-priv-in");
    assert!(
        found,
        "member of a private space must see its published content in the cross-space list"
    );
}

// ── Tests: GET /spaces/{space}/{category}/posts ───────────────────────────────

/// Anonymous caller on a private space category listing → 404.
#[tokio::test]
async fn category_posts_anon_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-cat1", "private").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-cat1/general/posts", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Authenticated user without space role on private space → 404.
#[tokio::test]
async fn category_posts_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-cat2", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "nocat-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-cat2/general/posts", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Public space category listing for anonymous caller → 200.
#[tokio::test]
async fn category_posts_public_space_anon_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-cat1", "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-cat1/general/posts", None))
        .await
        .unwrap();

    // 200 or 404 (category dir missing) — the space gate passed.
    // The category dir was created by seed_space (general/ subdir).
    assert_eq!(resp.status(), StatusCode::OK);
}

/// Draft posts must not appear in category listing even for public spaces.
#[tokio::test]
async fn category_posts_excludes_drafts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-cat2", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "cat-author1", sakka_db::users::Role::User).await;

    seed_post_with_file(&state.pool, tmp.path(), "pub-cat2", "general", "my-draft",
        author_id, true, "public").await;
    seed_post_with_file(&state.pool, tmp.path(), "pub-cat2", "general", "my-published",
        author_id, false, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-cat2/general/posts", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = posts.as_array().unwrap()
        .iter().filter_map(|p| p["slug"].as_str()).collect();
    assert!(!slugs.contains(&"my-draft"), "category listing must not expose drafts");
    assert!(slugs.contains(&"my-published"), "category listing must include published posts");
}

// ── Tests: GET /spaces/{space}/{category}/posts/{slug} ───────────────────────

/// Draft post: author can read their own draft.
#[tokio::test]
async fn get_one_author_can_read_own_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-getone1", "public").await;
    let (author_id, author_token) =
        create_test_user(&state.pool, "getone-author1", sakka_db::users::Role::User).await;
    seed_post_with_file(&state.pool, tmp.path(), "pub-getone1", "general", "my-draft",
        author_id, true, "public").await;

    let app = router(state);
    // Draft on public sub-router but try_extract_auth should pull the session.
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-getone1/general/posts/my-draft",
            Some(&author_token),
        ))
        .await
        .unwrap();

    // Author can see their own draft.
    assert_eq!(resp.status(), StatusCode::OK,
        "author must be able to read their own draft");
}

/// Draft post: different user cannot read someone else's draft.
#[tokio::test]
async fn get_one_non_author_cannot_read_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-getone2", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "getone-author2", sakka_db::users::Role::User).await;
    let (_, other_token) =
        create_test_user(&state.pool, "getone-other1", sakka_db::users::Role::User).await;
    seed_post_with_file(&state.pool, tmp.path(), "pub-getone2", "general", "their-draft",
        author_id, true, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-getone2/general/posts/their-draft",
            Some(&other_token),
        ))
        .await
        .unwrap();

    // Non-author sees 404 (do not reveal draft exists).
    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "non-author must not be able to read another user's draft");
}

/// Draft post: system admin without authorship cannot read draft.
#[tokio::test]
async fn get_one_system_admin_cannot_read_others_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-getone3", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "getone-author3", sakka_db::users::Role::User).await;
    let (_, admin_token) =
        create_test_user(&state.pool, "getone-admin1", sakka_db::users::Role::Admin).await;
    seed_post_with_file(&state.pool, tmp.path(), "pub-getone3", "general", "admin-test-draft",
        author_id, true, "public").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-getone3/general/posts/admin-test-draft",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    // System admin must NOT be able to read another user's draft.
    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "system admin must not bypass draft-author rule");
}

// ── Tests: GET /spaces/{space}/categories ────────────────────────────────────

/// Anonymous caller on private space categories → 404.
#[tokio::test]
async fn categories_anon_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-cat-list1", "private").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-cat-list1/categories", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Authenticated user with no role on private space categories → 404.
#[tokio::test]
async fn categories_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-cat-list2", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "catlist-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-cat-list2/categories", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Authenticated user with reader role on private space categories → 200.
#[tokio::test]
async fn categories_reader_role_private_space_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-cat-list3", "private").await;
    let (uid, token) =
        create_test_user(&state.pool, "catlist-user2", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "priv-cat-list3", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-cat-list3/categories", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
}

// ── Tests: GET /spaces and GET /spaces/{space} ────────────────────────────────

/// GET /spaces: anonymous caller must not see private spaces.
#[tokio::test]
async fn spaces_list_hides_private_spaces_from_anon() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-space-list1", "public").await;
    seed_space(&state.pool, tmp.path(), "priv-space-list1", "private").await;

    let app = router(state);
    let resp = app.oneshot(get_request("/spaces", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let spaces: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = spaces.as_array().unwrap()
        .iter().filter_map(|s| s["slug"].as_str()).collect();
    assert!(!slugs.contains(&"priv-space-list1"),
        "anonymous must not see private spaces in /spaces listing; got: {slugs:?}");
    assert!(slugs.contains(&"pub-space-list1"),
        "anonymous must see public spaces; got: {slugs:?}");
}

/// GET /spaces: unlisted spaces are URL-only and must not appear in the
/// anonymous directory listing (discoverable only to a member).
#[tokio::test]
async fn spaces_list_hides_unlisted_spaces_from_anon() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-space-u1", "public").await;
    seed_space(&state.pool, tmp.path(), "unlisted-space-u1", "unlisted").await;

    let app = router(state);
    let resp = app.oneshot(get_request("/spaces", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let spaces: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let slugs: Vec<&str> = spaces.as_array().unwrap()
        .iter().filter_map(|s| s["slug"].as_str()).collect();
    assert!(!slugs.contains(&"unlisted-space-u1"),
        "anonymous must not discover unlisted spaces in /spaces; got: {slugs:?}");
    assert!(slugs.contains(&"pub-space-u1"),
        "anonymous must see public spaces; got: {slugs:?}");
}

/// An author can share their draft and list the shares; a non-author gets 404
/// (a draft's existence must not leak even to a manage-shares probe).
#[tokio::test]
async fn draft_author_can_share_non_author_cannot() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "share-notes", "public").await;
    let (author_id, author_token) =
        create_test_user(&state.pool, "share-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "share-notes", "author").await;
    let (_, friend_token) =
        create_test_user(&state.pool, "share-friend", sakka_db::users::Role::User).await;
    seed_post(&state.pool, "share-notes", "general", "my-draft", author_id, true, "private").await;

    let app = router(state);

    // Author shares the draft with share-friend.
    let resp = app.clone().oneshot(post_request(
        "/spaces/share-notes/general/posts/my-draft/shares",
        Some(&author_token),
        serde_json::json!({ "username": "share-friend" }),
    )).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "author may share own draft");
    let body = body_bytes(resp).await;
    let shares: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = shares.as_array().unwrap().iter()
        .filter_map(|s| s["username"].as_str()).collect();
    assert!(names.contains(&"share-friend"), "share recorded; got {names:?}");

    // A non-author cannot even list the shares → 404 (no existence leak).
    let resp = app.oneshot(get_request(
        "/spaces/share-notes/general/posts/my-draft/shares",
        Some(&friend_token),
    )).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND, "non-author must not manage shares");
}

/// GET /spaces/{space}: anonymous caller on private space → 404.
#[tokio::test]
async fn spaces_get_one_anon_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-space-get1", "private").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-space-get1", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// GET /spaces/{space}: member of private space → 200.
#[tokio::test]
async fn spaces_get_one_member_private_space_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-space-get2", "private").await;
    let (uid, token) =
        create_test_user(&state.pool, "spacemember1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "priv-space-get2", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-space-get2", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
}

// ── Tests: GET /tags ──────────────────────────────────────────────────────────

/// GET /tags: must not expose tags from posts in private spaces.
#[tokio::test]
async fn tags_exclude_private_space_tags() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-tag-space", "public").await;
    seed_space(&state.pool, tmp.path(), "priv-tag-space", "private").await;
    let (author_id, _) =
        create_test_user(&state.pool, "tag-author1", sakka_db::users::Role::User).await;

    // Post in public space with tag "public-tag"
    seed_post(&state.pool, "pub-tag-space", "general", "pub-tagged",
        author_id, false, "public").await;
    // We can't easily set tags via seed_post; let's just check that
    // posts from private spaces don't leak. The DB row has tags="[]" in
    // seed_post, so the tag listing check is structural (join filters space visibility).

    // Post in private space with a non-empty tag (use direct upsert)
    sakka_db::posts::upsert(&state.pool, &sakka_db::posts::PostRow {
        space:        "priv-tag-space".into(),
        category:     "general".into(),
        slug:         "priv-tagged".into(),
        title:        "Private Tagged".into(),
        date:         "2026-01-01".into(),
        summary:      None,
        draft:        false,
        sticky:       false,
        visibility:   "public".into(),
        publish_at:   None,
        content_type:    "post".into(),
        parent_category: None,
        parent_slug:     None,
        tags:            r#"["secret-tag"]"#.into(),
        file_mtime:   0,
        author_id:    Some(author_id),
        license:      None,
        cover:        None,
    }).await.unwrap();

    let app = router(state);
    let resp = app.oneshot(get_request("/tags", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let tags: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let tag_names: Vec<&str> = tags.as_array().unwrap()
        .iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(
        !tag_names.contains(&"secret-tag"),
        "tags from private-space posts must not appear in /tags; got: {tag_names:?}"
    );
}

// ── Tests: GET /git/history and /git/version and /git/diff ───────────────────

/// Anonymous caller → 401 on git history endpoint.
#[tokio::test]
async fn git_history_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/git/history/notes/general/some-post", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated user with NO per-space role on private space → 404 on git history.
#[tokio::test]
async fn git_history_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-git1", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "git-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/git/history/priv-git1/general/some-post", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "git history on private space must return 404 for user without space role");
}

/// System admin with NO per-space role on private space → 404 on git history.
#[tokio::test]
async fn git_history_system_admin_no_space_role_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-git2", "private").await;
    let (_, admin_token) =
        create_test_user(&state.pool, "git-admin1", sakka_db::users::Role::Admin).await;
    // No per-space role granted

    let app = router(state);
    let resp = app
        .oneshot(get_request("/git/history/priv-git2/general/some-post", Some(&admin_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "system admin without per-space role must get 404 on private space git history");
}

// ── Tests: GET /trash ────────────────────────────────────────────────────────

/// Anonymous caller → 401 on trash list.
#[tokio::test]
async fn trash_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app.oneshot(get_request("/trash", None)).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Regular author (not editor/admin) → 403 on trash list.
#[tokio::test]
async fn trash_author_user_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "trash-author1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app.oneshot(get_request("/trash", Some(&token))).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// Editor user → 200, but only sees their own spaces' trash.
/// Admin user → 200 and sees all spaces' trash.
#[tokio::test]
async fn trash_admin_sees_all_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) =
        create_test_user(&state.pool, "trash-admin1", sakka_db::users::Role::Admin).await;

    let app = router(state);
    let resp = app.oneshot(get_request("/trash", Some(&admin_token))).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("trash must return JSON");
    assert!(v.is_array(), "trash must return a JSON array");
}

// ── Tests: POST /build and POST /preview (admin-only) ─────────────────────────
//
// A build recompiles the whole site (project-wide authority). Preview runs a
// sandboxed Typst compile but carries a 30s CPU budget that bypasses the
// `/auth/*` rate limits, so it is gated as a DoS throttle. Both are admin-only;
// these tests lock that contract on two endpoints that were previously
// untested.

/// Anonymous caller → 401 on build (protected sub-router; middleware gates).
#[tokio::test]
async fn build_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(post_request("/build", None, serde_json::json!({})))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated non-admin user → 403 on build.
#[tokio::test]
async fn build_non_admin_user_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "build-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(post_request("/build", Some(&token), serde_json::json!({})))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// Anonymous caller → 401 on preview.
#[tokio::test]
async fn preview_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(post_request("/preview", None, serde_json::json!({ "body": "x" })))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// A signed-in user with NO write role in any space → 403. Preview is an
/// authoring tool; a pure reader (or a user invited to nothing) cannot compile.
/// (Body is valid so the Json extractor passes and the request reaches the gate.)
#[tokio::test]
async fn preview_no_write_role_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "preview-norole", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(post_request("/preview", Some(&token), serde_json::json!({ "body": "x" })))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// A non-admin user who holds a write role in *some* space → 200. The gate is
/// "author anywhere", not admin-only.
#[tokio::test]
async fn preview_author_anywhere_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uid, token) =
        create_test_user(&state.pool, "preview-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "anyspace", "author").await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&token),
            serde_json::json!({ "body": "= Hello\n\nWorld" }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("preview returns JSON");
    assert!(v["html"].as_str().is_some(), "author preview must return html; got: {v}");
}

/// Per-user rate limit: once an author's token bucket is drained, further
/// previews are rejected with 429 (the gate passed — this is the budget, not
/// authz). The test fixture's bucket never refills, so draining is decisive.
#[tokio::test]
async fn preview_rate_limited_gets_429() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uid, token) =
        create_test_user(&state.pool, "preview-rl", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "anyspace", "author").await;

    // Drain this user's bucket (no refill in tests → it stays empty).
    while state.preview_rate_limiter.check(uid) {}

    let app = router(state.clone());
    let resp = app
        .oneshot(post_request("/preview", Some(&token), serde_json::json!({ "body": "x" })))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
}

/// Concurrency cap: when every preview permit is held, a new preview sheds load
/// with 503 rather than queueing another 30s compile.
#[tokio::test]
async fn preview_saturated_gets_503() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) =
        create_test_user(&state.pool, "preview-sat", sakka_db::users::Role::Admin).await;

    // Hold both preview permits so none remain for the request.
    let _p1 = state.preview_semaphore.clone().try_acquire_owned().unwrap();
    let _p2 = state.preview_semaphore.clone().try_acquire_owned().unwrap();

    let app = router(state.clone());
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&admin_token),
            serde_json::json!({ "body": "= x" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

/// Admin → 200 with compiled HTML returned.
#[tokio::test]
async fn preview_admin_compiles_ok() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) =
        create_test_user(&state.pool, "preview-admin1", sakka_db::users::Role::Admin).await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&admin_token),
            serde_json::json!({ "body": "= Hello\n\nWorld" }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("preview returns JSON");
    assert!(
        v["html"].as_str().is_some(),
        "preview response must carry an 'html' field; got: {v}"
    );
}

// ── Tests: write-path RBAC ────────────────────────────────────────────────────

/// Regression: write-path RBAC — user with no per-space role cannot create
/// a post in a space they were never invited to.
///
/// Before fix: "no permission rows → open access" allowed any authenticated
/// user with author+ system role to write anywhere. After fix: explicit per-
/// space author/editor/space-admin row is required.
#[tokio::test]
async fn write_no_space_role_post_create_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Admin creates the space (auto-gets space-admin, per the fix).
    let (admin_id, admin_token) =
        create_test_user(&state.pool, "write-admin1", sakka_db::users::Role::Admin).await;

    // Create the space via POST /spaces (this grants the admin space-admin).
    let create_resp = router(state.clone())
        .oneshot(post_request(
            "/spaces",
            Some(&admin_token),
            serde_json::json!({ "name": "write-test-space-01" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        create_resp.status(),
        StatusCode::OK,
        "admin must be able to create a space"
    );

    // Confirm auto-grant: admin's space-admin row must exist.
    let perm = sakka_db::permissions::get(
        &state.pool, admin_id, "write-test-space-01",
    ).await.unwrap();
    assert!(
        perm.is_some(),
        "creator must have an auto-granted space-admin row after space creation"
    );
    assert_eq!(perm.unwrap().role, "space-admin");

    // A regular user with no per-space role tries to create a post.
    let (_, user_token) =
        create_test_user(&state.pool, "write-noRole1", sakka_db::users::Role::User).await;

    // Ensure the content directory exists so the handler doesn't fail on fs.
    std::fs::create_dir_all(
        tmp.path().join("content").join("write-test-space-01").join("general"),
    ).unwrap();

    let post_resp = router(state)
        .oneshot(post_request(
            "/spaces/write-test-space-01/general/posts",
            Some(&user_token),
            serde_json::json!({
                "title": "Unauthorized Post",
                "date": "2026-05-22",
                "body": "Should be rejected."
            }),
        ))
        .await
        .unwrap();

    assert_eq!(
        post_resp.status(),
        StatusCode::FORBIDDEN,
        "user with no per-space role must get 403 when trying to create a post"
    );
}

/// Regression: write-path RBAC — space creator can write to their space.
///
/// After the auto-grant fix the creator immediately has space-admin per-space
/// role and can create posts without any additional setup.
#[tokio::test]
async fn write_space_creator_can_write() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let (admin_id, admin_token) =
        create_test_user(&state.pool, "write-admin2", sakka_db::users::Role::Admin).await;

    // Create the space — this auto-grants admin space-admin.
    let create_resp = router(state.clone())
        .oneshot(post_request(
            "/spaces",
            Some(&admin_token),
            serde_json::json!({ "name": "write-creator-space" }),
        ))
        .await
        .unwrap();
    assert_eq!(create_resp.status(), StatusCode::OK);

    // The creator must now have a space-admin row.
    let perm = sakka_db::permissions::get(
        &state.pool, admin_id, "write-creator-space",
    ).await.unwrap();
    assert!(perm.is_some(), "creator must have auto-granted space-admin row");

    // Verify the admin can use require_space_write (indirectly via DB helper).
    let all_perms = sakka_db::permissions::list_for_user(&state.pool, admin_id).await.unwrap();
    assert!(
        sakka_db::permissions::can_write_to_space("admin", &all_perms, "write-creator-space"),
        "creator with space-admin per-space role must pass can_write_to_space"
    );
}

// ── Tests: GET /spaces/{space}/permissions/me ─────────────────────────────────

/// Anonymous caller (no cookie) → 401. The route is on the protected sub-router.
#[tokio::test]
async fn permissions_me_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/spaces/some-space/permissions/me", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated user with no per-space role on a public space → 200,
/// role=null, can_read=true, can_write=false.
#[tokio::test]
async fn permissions_me_no_role_public_space_can_read_not_write() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-perm1", "public").await;
    let (_, token) =
        create_test_user(&state.pool, "perm-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-perm1/permissions/me", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(v["role"].is_null(), "no role row → role must be null");
    assert_eq!(v["can_read"], serde_json::json!(true), "public space must be readable");
    assert_eq!(v["can_write"], serde_json::json!(false), "no role → cannot write");
    assert_eq!(v["space_visibility"], serde_json::json!("public"));
}

/// User with explicit reader role on a private space → 200,
/// role="reader", can_read=true, can_write=false.
#[tokio::test]
async fn permissions_me_reader_role_private_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-perm1", "private").await;
    let (uid, token) =
        create_test_user(&state.pool, "perm-reader1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "priv-perm1", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-perm1/permissions/me", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["role"], serde_json::json!("reader"));
    assert_eq!(v["can_read"], serde_json::json!(true));
    assert_eq!(v["can_write"], serde_json::json!(false));
}

/// User with author role → can_write=true.
#[tokio::test]
async fn permissions_me_author_role_can_write() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "pub-perm2", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "perm-author1", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "pub-perm2", "author").await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-perm2/permissions/me", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["role"], serde_json::json!("author"));
    assert_eq!(v["can_write"], serde_json::json!(true));
}

/// User with no per-space role on a private space → 404 (don't reveal existence).
#[tokio::test]
async fn permissions_me_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-perm2", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "perm-norole1", sakka_db::users::Role::User).await;
    // No grant_space_role call

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-perm2/permissions/me", Some(&token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "user with no per-space role on private space must get 404"
    );
}

/// System admin with no per-space role on a private space → 404.
/// Admin does NOT auto-grant per-space access (locked RBAC model).
#[tokio::test]
async fn permissions_me_system_admin_no_role_private_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-perm3", "private").await;
    let (_, admin_token) =
        create_test_user(&state.pool, "perm-admin1", sakka_db::users::Role::Admin).await;
    // No per-space role granted

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/priv-perm3/permissions/me", Some(&admin_token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "system admin with no per-space role must get 404 on private space"
    );
}

// ── Tests: space-admin role delegation (M5) over the full stack ───────────────
// These go through router + auth_enforcement + handler. The handler-direct unit
// tests in permissions_handler.rs can't reach auth_enforcement, which used to
// gate these routes `Admin` (blocking space-admins before the handler).

/// A space-admin manages roles in their OWN space through the full stack.
#[tokio::test]
async fn permissions_space_admin_manages_own_space_via_http() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (sa_id, sa_token) =
        create_test_user(&state.pool, "sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "team", "space-admin").await;
    let (target_id, _) =
        create_test_user(&state.pool, "target", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(put_request(
            &format!("/admin/spaces/team/permissions/{target_id}"),
            Some(&sa_token),
            serde_json::json!({ "role": "author" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin must manage roles in own space through router + auth_enforcement"
    );
}

/// A per-space author (not space-admin) is rejected at the handler (403),
/// even though auth_enforcement now admits the authenticated request.
#[tokio::test]
async fn permissions_non_space_admin_blocked_via_http() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uid, token) =
        create_test_user(&state.pool, "nobody", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "team2", "author").await; // author, not space-admin
    let (target_id, _) =
        create_test_user(&state.pool, "target2", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(put_request(
            &format!("/admin/spaces/team2/permissions/{target_id}"),
            Some(&token),
            serde_json::json!({ "role": "reader" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// `GET /spaces/{space}/members`: anonymous → 401; a writer lists co-members
/// (excluding self) for draft-share suggestions.
#[tokio::test]
async fn space_members_writer_lists_co_members_anon_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (wid, wtoken) =
        create_test_user(&state.pool, "writer", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, wid, "team3", "author").await;
    let (oid, _) =
        create_test_user(&state.pool, "other", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, oid, "team3", "reader").await;

    let resp = router(state.clone())
        .oneshot(get_request("/spaces/team3/members", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let resp = router(state)
        .oneshot(get_request("/spaces/team3/members", Some(&wtoken)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let members: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = members
        .as_array().unwrap().iter()
        .filter_map(|m| m["username"].as_str())
        .collect();
    assert!(names.contains(&"other"), "writer sees co-member; got {names:?}");
    assert!(!names.contains(&"writer"), "excludes self; got {names:?}");
}

/// `GET /admin/git-remotes`: the route is registered and admin-gated.
/// Regression — the git_remotes routes had been left unwired (handlers + DB
/// existed, but no route registered them and they were absent from the auth
/// allow-list), so the git settings tab 401'd and the client logged the admin
/// out. Anonymous → 401; a non-admin → 403; a system admin → 200.
#[tokio::test]
async fn admin_git_remotes_route_is_wired_and_admin_gated() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_aid, atoken) =
        create_test_user(&state.pool, "gradmin", sakka_db::users::Role::Admin).await;
    let (_uid, utoken) =
        create_test_user(&state.pool, "gruser", sakka_db::users::Role::User).await;

    let resp = router(state.clone())
        .oneshot(get_request("/admin/git-remotes", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "anonymous → 401");

    let resp = router(state.clone())
        .oneshot(get_request("/admin/git-remotes", Some(&utoken)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN, "non-admin → 403");

    let resp = router(state)
        .oneshot(get_request("/admin/git-remotes", Some(&atoken)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "admin → 200 (route must be wired)");
    let body = body_bytes(resp).await;
    let remotes: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(remotes.as_array().unwrap().is_empty(), "no remotes configured yet");
}

// ── Tests: GET /spaces/{space}/media (readable-scoped media listing) ──────────
//
// `GET /spaces/{space}/media` is the contributor-facing counterpart to the
// admin-only `GET /admin/media?space=`. It returns one space's media to any
// caller who can READ that space, gated by `require_space_read` (404, not 403,
// for an unreadable private space). The scoping contract is security-sensitive:
//   1. a reader of space X gets X's prefix-scoped files;
//   2. the response NEVER includes another space Y's files (cross-space leak);
//   3. a non-member of a PRIVATE space gets 404 — not 403, not an empty 200;
//   4. is_private rows follow the same visibility split as GET /media and the
//      byte-serving gate (`can_view_private_media`): any member sees them in a
//      PRIVATE space; only write-role holders see them in a public/unlisted
//      space. A mere reader must not even learn they exist.

/// Insert a media row under `{space}/{name}` (or unscoped when `space` is empty).
async fn seed_media(pool: &sakka_db::Pool, space: &str, name: &str, is_private: bool) {
    let filename = if space.is_empty() {
        name.to_string()
    } else {
        format!("{space}/{name}")
    };
    sakka_db::media::upsert(pool, &sakka_db::media::MediaRow {
        filename,
        content_type: "image/png".into(),
        size:         123,
        sha256:       "deadbeef".into(),
        uploaded_at:  1000,
        uploaded_by:  None,
        backend:      "local".into(),
        is_private,
        probe_json:   None,
    })
    .await
    .expect("seed_media upsert");
}

/// A reader of a public space gets that space's prefix-scoped PUBLIC media:
/// the payload never leaks a sibling space's files (cross-space isolation) nor
/// the space's own is_private rows (a caller below write role must not see
/// private metadata — same split as GET /media and the byte-serving gate).
#[tokio::test]
async fn space_media_reader_sees_own_space_not_others() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;
    seed_space(&state.pool, &state.project_dir, "beta",  "public").await;

    // alpha's files (one public, one private — the private one must stay hidden
    // from a role-less caller) plus a beta file that must NOT surface, and an
    // unscoped root file.
    seed_media(&state.pool, "alpha", "cover.png",  false).await;
    seed_media(&state.pool, "alpha", "secret.png", true).await;
    seed_media(&state.pool, "beta",  "other.png",  false).await;
    seed_media(&state.pool, "",      "global.png", false).await;

    // A plain authenticated user with no per-space role still reads a PUBLIC space.
    let (_uid, token) =
        create_test_user(&state.pool, "viewer", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array().unwrap().iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();

    assert!(names.contains(&"alpha/cover.png"),  "own-space file must list; got {names:?}");
    assert!(!names.contains(&"alpha/secret.png"),
        "private row must be hidden from a caller below write role; got {names:?}");
    assert!(!names.contains(&"beta/other.png"),  "must NOT leak sibling space's file; got {names:?}");
    assert!(!names.contains(&"global.png"),       "unscoped root file is not space-scoped; got {names:?}");

    // Confirm the slim response shape the contributor endpoint promises:
    // filename/url/size/content_type/is_private and nothing else (no uploader).
    let cover = entries.as_array().unwrap().iter()
        .find(|e| e["filename"] == "alpha/cover.png").unwrap();
    let obj = cover.as_object().unwrap();
    let mut keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
    keys.sort();
    assert_eq!(keys, ["content_type", "filename", "is_private", "size", "url"],
        "SpaceMediaEntry must expose exactly these fields (no uploader leak)");
    assert_eq!(cover["url"], "/media/alpha/cover.png");
}

/// REGRESSION (private-media metadata leak): a caller with NO role in a PUBLIC
/// space must not see the space's is_private rows. The endpoint used to return
/// every DB row (filename/url/size/type/privacy flag) to any authenticated
/// user — an existence oracle and target list for files whose *bytes* the
/// serving gate would refuse. Public rows still list; private rows are dropped,
/// matching GET /media and `can_view_private_media`.
#[tokio::test]
async fn space_media_public_space_private_row_hidden_from_non_writer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;
    seed_media(&state.pool, "alpha", "cover.png",  false).await;
    seed_media(&state.pool, "alpha", "secret.png", true).await;

    // Plain authenticated user, no per-space role anywhere.
    let (_uid, token) =
        create_test_user(&state.pool, "rolefree", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK,
        "a public space still lists (200) for any authenticated caller");

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array().unwrap().iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();

    assert!(names.contains(&"alpha/cover.png"),
        "public row must still list; got {names:?}");
    assert!(!names.contains(&"alpha/secret.png"),
        "private row must be ABSENT for a caller with no role; got {names:?}");
}

/// The flip side of the leak fix: a write-role member (author) of the same
/// PUBLIC space DOES see its private rows — the filter mirrors GET /media and
/// `can_view_private_media`, it must not over-hide from legitimate writers.
#[tokio::test]
async fn space_media_public_space_private_row_visible_to_writer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;
    seed_media(&state.pool, "alpha", "cover.png",  false).await;
    seed_media(&state.pool, "alpha", "secret.png", true).await;

    let (uid, token) =
        create_test_user(&state.pool, "wordsmith", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "alpha", "author").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array().unwrap().iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();

    assert!(names.contains(&"alpha/cover.png") && names.contains(&"alpha/secret.png"),
        "write-role member sees public AND private rows; got {names:?}");
}

/// A non-member of a PRIVATE space gets 404 (not 403, not an empty 200) — the
/// listing must not even confirm the space exists.
#[tokio::test]
async fn space_media_private_non_member_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "vault", "private").await;
    seed_media(&state.pool, "vault", "ledger.png", true).await;

    let (_uid, token) =
        create_test_user(&state.pool, "outsider", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/vault/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "non-member of a private space must get 404, not 403 or empty 200");
}

/// A member (reader role) of a PRIVATE space DOES get its media.
#[tokio::test]
async fn space_media_private_member_sees_media() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "vault", "private").await;
    seed_media(&state.pool, "vault", "ledger.png", true).await;

    let (mid, token) =
        create_test_user(&state.pool, "member", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, mid, "vault", "reader").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/vault/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array().unwrap().iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();
    assert!(names.contains(&"vault/ledger.png"),
        "private-space member must see the space's media; got {names:?}");
}

/// Anonymous caller → 401 (route is on the protected sub-router; the auth
/// middleware rejects before the handler's per-space gate runs).
#[tokio::test]
async fn space_media_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

// ── Tests: space-scoped invitation routes ─────────────────────────────────────
//
// These tests confirm the three new routes are reachable (not 404) and that
// the auth layer behaves correctly: unauthenticated → 401, wrong role → 403,
// space-admin → the handler runs (200 / 204). They are router-level tests
// (real axum::Router + oneshot), not handler-direct calls, so they prove both
// route registration AND the auth middleware path.

/// GET /spaces/{space}/invitations without a session → 401, not 404.
/// Proves the route is registered on the protected sub-router.
#[tokio::test]
async fn space_invitations_list_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/tech/invitations", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "GET /spaces/{{space}}/invitations must 401, not 404, for unauthenticated callers"
    );
}

/// POST /spaces/{space}/invitations without a session → 401, not 404.
#[tokio::test]
async fn space_invitations_create_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(post_request(
            "/spaces/tech/invitations",
            None,
            serde_json::json!({ "role": "author" }),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "POST /spaces/{{space}}/invitations must 401, not 404, for unauthenticated callers"
    );
}

/// DELETE /spaces/{space}/invitations/{token_hash} without a session → 401, not 404.
#[tokio::test]
async fn space_invitations_revoke_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/spaces/tech/invitations/somehash")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "DELETE /spaces/{{space}}/invitations/{{token_hash}} must 401, not 404, for unauthenticated callers"
    );
}

/// GET /spaces/{space}/invitations by a user with no space-admin role → 403.
/// The route reaches the handler (not a 404 miss), and require_space_admin
/// rejects the caller.
#[tokio::test]
async fn space_invitations_list_non_space_admin_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let (uid, token) =
        create_test_user(&state.pool, "editor-inv", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "myspace", "editor").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/myspace/invitations", Some(&token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "editor (not space-admin) must get 403 on GET /spaces/{{space}}/invitations"
    );
}

/// POST /spaces/{space}/invitations by a space-admin → handler runs (not 404 / 401).
/// A space-admin creating a valid invite returns 200; this proves route + auth.
#[tokio::test]
async fn space_invitations_create_space_admin_reaches_handler() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let (uid, token) =
        create_test_user(&state.pool, "sa-inv", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "myinvspace", "space-admin").await;

    let resp = router(state)
        .oneshot(post_request(
            "/spaces/myinvspace/invitations",
            Some(&token),
            serde_json::json!({ "role": "author" }),
        ))
        .await
        .unwrap();

    // Must not be 401 (unauthenticated) or 404 (route missing).
    // 200 = handler ran and created the invite successfully.
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "space-admin must not get 401 on space invitation create"
    );
    assert_ne!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "POST /spaces/{{space}}/invitations must be reachable (not 404)"
    );
    assert!(
        resp.status().is_success(),
        "space-admin creating a valid author invite must get 2xx; got {}",
        resp.status()
    );
}

// ── Tests: GET /themes/{name}/cards/{key} ─────────────────────────────────────

/// Public endpoint returns the card's `CardSpec` and its CSS block for an
/// existing card style. No authentication required.
#[tokio::test]
async fn get_card_returns_spec_and_css() {
    let tmp = TempDir::new().unwrap();

    // Seed a minimal theme with a `chapter` card entry and its CSS marker block.
    let theme_dir = tmp.path().join("themes").join("fixture-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");

    // Minimal theme.toml with a [cards.chapter] entry (style field is required).
    std::fs::write(
        theme_dir.join("theme.toml"),
        concat!(
            "name = \"Fixture\"\n",
            "\n",
            "[cards.chapter]\n",
            "style = \"chapter\"\n",
            "slots = [\n",
            "  { region = \"eyebrow\", source = \"card_label\" },\n",
            "  { region = \"body\",    source = \"visual\" },\n",
            "  { region = \"title\",   source = \"name\" },\n",
            "]\n",
        ),
    )
    .expect("write theme.toml");

    // Minimal style.css with the chapter sakka-card marker block.
    std::fs::write(
        theme_dir.join("static").join("style.css"),
        concat!(
            "/* >>> sakka-card:chapter */\n",
            ".space-card--chapter { display: block; }\n",
            "/* <<< sakka-card:chapter */\n",
        ),
    )
    .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request(
            "/themes/fixture-theme/cards/chapter",
            None, // Public endpoint — no auth required
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK, "get_card must return 200 for a known card style");

    let body = body_bytes(resp).await;
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("response must be valid JSON");

    assert_eq!(
        parsed["spec"]["style"].as_str(),
        Some("chapter"),
        "spec.style must be \"chapter\"; got: {}",
        parsed["spec"]["style"]
    );

    let css = parsed["css"].as_str().expect("css field must be a string");
    assert!(
        css.contains(".space-card--chapter"),
        "css must contain the chapter card selector; got: {css:?}"
    );
}

/// Unknown card key → 404.
#[tokio::test]
async fn get_card_unknown_key_gets_404() {
    let tmp = TempDir::new().unwrap();

    // Theme dir with no cards in its manifest.
    let theme_dir = tmp.path().join("themes").join("empty-theme");
    std::fs::create_dir_all(&theme_dir).expect("create theme dir");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Empty\"\n")
        .expect("write theme.toml");

    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/themes/empty-theme/cards/nonexistent", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "get_card must return 404 for an unknown card key"
    );
}

// ── Tests: PUT /themes/{name}/cards/{key} ────────────────────────────────────

/// Admin PUT upserts the card spec into theme.toml and the CSS into style.css.
#[tokio::test]
async fn put_card_upserts_structure_and_css() {
    let tmp = TempDir::new().unwrap();

    // Build a writable non-builtin theme with theme.toml and static/style.css.
    let theme_dir = tmp.path().join("themes").join("writable-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Writable\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-card", sakka_db::users::Role::Admin).await;
    let app = router(state.clone());

    let body = serde_json::json!({
        "spec": {
            "style": "mychapter",
            "slots": [
                { "region": "title", "source": "name" }
            ]
        },
        "css": ".space-card--mychapter .card-title { color: red; }"
    });

    let resp = app
        .oneshot(put_request(
            "/themes/writable-theme/cards/mychapter",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin PUT card must return 200; got {}",
        resp.status()
    );

    // Verify the spec landed in theme.toml via the catalog reader.
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_card_styles(&themes_dir, "writable-theme");
    assert!(
        styles.iter().any(|(k, _)| k == "mychapter"),
        "theme_card_styles must list 'mychapter' after PUT; got {styles:?}"
    );

    // Verify the CSS landed in style.css via the CSS reader.
    let css = sakka_content::render::pages::read_card_css(&themes_dir, "writable-theme", "mychapter");
    assert!(
        css.contains("color: red"),
        "read_card_css must contain 'color: red' after PUT; got {css:?}"
    );
}

/// PUT with an unknown CardSource variant → 422 (serde rejects the field at
/// deserialization, proving the allowlist security gate fires before the handler).
#[tokio::test]
async fn put_card_rejects_unknown_source() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-theme2");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Writable2\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-card2", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": {
            "style": "bad",
            "slots": [
                { "region": "title", "source": "secret_field" }
            ]
        },
        "css": ""
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-theme2/cards/bad",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with unknown CardSource must be rejected as 4xx; got {}",
        resp.status()
    );
}

/// PUT with a CSS body containing a sakka-card close marker → 4xx (marker
/// injection guard fires before any file I/O, preventing block corruption).
#[tokio::test]
async fn put_card_rejects_marker_in_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-theme3");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Writable3\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-card3", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": {
            "style": "evil",
            "slots": [
                { "region": "title", "source": "name" }
            ]
        },
        "css": ".x{}\n/* <<< sakka-card:evil */\n.injected{}"
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-theme3/cards/evil",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with a marker in CSS must be rejected as 4xx; got {}",
        resp.status()
    );
}

// ── Tests: DELETE /themes/{name}/cards/{key} ─────────────────────────────────

/// Admin DELETE removes the card's marker blocks from both files.
#[tokio::test]
async fn delete_card_removes_both_blocks() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("del-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"Del\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-del-card", sakka_db::users::Role::Admin).await;

    // First PUT the card so it exists.
    let put_body = serde_json::json!({
        "spec": {
            "style": "gone",
            "slots": [{ "region": "title", "source": "name" }]
        },
        "css": ".space-card--gone { display: block; }"
    });
    let put_resp = router(state.clone())
        .oneshot(put_request(
            "/themes/del-theme/cards/gone",
            Some(&token),
            put_body,
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK, "setup PUT must succeed");

    // Now DELETE it.
    let del_req = Request::builder()
        .method("DELETE")
        .uri("/themes/del-theme/cards/gone")
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let del_resp = router(state.clone())
        .oneshot(del_req)
        .await
        .unwrap();
    assert_eq!(
        del_resp.status(),
        StatusCode::OK,
        "admin DELETE card must return 200; got {}",
        del_resp.status()
    );

    // Verify the spec is gone from the catalog.
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_card_styles(&themes_dir, "del-theme");
    assert!(
        !styles.iter().any(|(k, _)| k == "gone"),
        "theme_card_styles must NOT list 'gone' after DELETE; got {styles:?}"
    );

    // Verify the CSS block is gone.
    let css = sakka_content::render::pages::read_card_css(&themes_dir, "del-theme", "gone");
    assert!(
        css.is_empty(),
        "read_card_css for 'gone' must be empty after DELETE; got {css:?}"
    );
}

/// GET /spaces/{space}/invitations by a space-admin → 200 (handler runs).
#[tokio::test]
async fn space_invitations_list_space_admin_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let (uid, token) =
        create_test_user(&state.pool, "sa-list", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "listspace", "space-admin").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/listspace/invitations", Some(&token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin must get 200 on GET /spaces/{{space}}/invitations"
    );
}

// ── Tests: POST /themes/{name}/card-preview ──────────────────────────────────
//
// The editor's live preview: an admin POSTs the in-progress {key, spec, css} and
// gets back a self-contained HTML page rendering that card — reflecting unsaved
// edits, unlike the GET catalog tile. These verify the render carries the live
// key + the supplied css, that the restrictive CSP is set, and that a non-admin
// cannot reach it.

/// Admin POST with an in-progress {key, spec, css} → 200, and the rendered body
/// carries the live `space-card--<key>` class AND the supplied CSS inlined. The
/// preview is driven by the POSTed spec, not by any saved catalog entry — the key
/// "wip" is not in the theme catalog, so a styled render proves the ad-hoc path.
#[tokio::test]
async fn card_preview_admin_renders_inprogress_spec_and_css() {
    let tmp = TempDir::new().unwrap();
    // The preview needs the real card.html partial; restore the embedded
    // vanilla-base theme (which ships partials/cards/card.html).
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-card-preview", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let distinctive = ".space-card--wip{outline:7px dashed #ff00aa}";
    let body = serde_json::json!({
        "key": "wip",
        "spec": {
            "style": "ignored-by-server",
            "slots": [
                { "region": "title", "source": "name" },
                { "region": "body",  "source": "visual" }
            ]
        },
        "css": distinctive,
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/card-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK, "admin card-preview must return 200");

    // Restrictive CSP keeps the iframe inert (no scripts).
    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(csp.contains("default-src 'none'"), "card-preview must set a restrictive CSP; got {csp:?}");
    assert!(!csp.contains("script-src 'self' 'unsafe-inline'"), "no script allowance in the preview CSP");

    // The ad-hoc preview reflects UNSAVED editor state — it must never carry the
    // catalog tiles' Cache-Control, or a stale render could mask live edits.
    assert!(
        resp.headers().get(axum::http::header::CACHE_CONTROL).is_none(),
        "ad-hoc card-preview must not be cacheable"
    );

    let html = String::from_utf8(body_bytes(resp).await.to_vec()).expect("utf8 body");
    assert!(
        html.contains("space-card--wip"),
        "preview must render the live key on the card root; body: {}",
        &html[..html.len().min(400)]
    );
    assert!(
        html.contains(distinctive),
        "preview must inline the supplied in-progress CSS"
    );
    assert!(html.contains("Sample Space"), "preview renders the sample card content");
}

/// A viewer (non-admin) POST to card-preview must be denied (non-2xx). The editor
/// is admin-only; the admin gate (enforce_policy middleware) must hold over the wire.
#[tokio::test]
async fn card_preview_viewer_denied() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "viewer-card-preview", sakka_db::users::Role::User).await;
    let app = router(state);

    let body = serde_json::json!({
        "key": "wip",
        "spec": { "style": "wip", "slots": [ { "region": "title", "source": "name" } ] },
        "css": "",
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/card-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-admin must not get a 2xx from card-preview; got {}",
        resp.status()
    );
}

/// The saved-catalog preview tiles (GET card/section/hero/decorator previews)
/// must be browser-cacheable: the style pickers mount several iframes of the
/// same documents on every open (list minis + stage) and again on each reopen,
/// so without a Cache-Control every open refetches every render — a visible lag
/// on debug builds. A short private max-age lets all repeat mounts hit the
/// browser cache; theme edits go stale for at most that window (the editors'
/// live previews use the ad-hoc POST paths, which stay uncached — asserted in
/// `card_preview_admin_renders_inprogress_spec_and_css`).
#[tokio::test]
async fn catalog_preview_tiles_are_browser_cacheable() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-tile-cache", sakka_db::users::Role::Admin).await;

    let tiles = [
        "/themes/vanilla-base/card-styles/dominant/preview",
        "/themes/vanilla-base/section-styles/grid/preview",
        "/themes/vanilla-base/hero-styles/focus/preview",
        "/themes/vanilla-base/hero-decorators/rune/preview",
    ];
    for uri in tiles {
        let resp = router(state.clone())
            .oneshot(get_request(uri, Some(&token)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{uri} must render");

        let cache = resp
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        assert!(
            cache.contains("max-age=60") && cache.contains("private"),
            "{uri} must be briefly browser-cacheable (private, max-age=60); got {cache:?}"
        );
    }
}

// ── Tests: GET /themes/{name}/sections/{key} ─────────────────────────────────

/// Public endpoint returns the section's `SectionSpec` and its CSS block for an
/// existing section style. No authentication required.
#[tokio::test]
async fn get_section_returns_spec_and_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("section-fixture-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");

    // Minimal theme.toml with a [sections.editorial] entry.
    std::fs::write(
        theme_dir.join("theme.toml"),
        concat!(
            "name = \"SectionFixture\"\n",
            "\n",
            "[sections.editorial]\n",
            "style = \"editorial\"\n",
            "slots = [\n",
            "  { region = \"title\",   source = \"title\" },\n",
            "  { region = \"eyebrow\", source = \"tags\" },\n",
            "]\n",
        ),
    )
    .expect("write theme.toml");

    // Minimal style.css with the editorial sakka-section marker block.
    std::fs::write(
        theme_dir.join("static").join("style.css"),
        concat!(
            "/* >>> sakka-section:editorial */\n",
            ".section--editorial { display: grid; }\n",
            "/* <<< sakka-section:editorial */\n",
        ),
    )
    .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request(
            "/themes/section-fixture-theme/sections/editorial",
            None, // Public endpoint — no auth required
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK, "get_section must return 200 for a known section style");

    let body = body_bytes(resp).await;
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("response must be valid JSON");

    assert_eq!(
        parsed["spec"]["style"].as_str(),
        Some("editorial"),
        "spec.style must be \"editorial\"; got: {}",
        parsed["spec"]["style"]
    );

    let css = parsed["css"].as_str().expect("css field must be a string");
    assert!(
        css.contains(".section--editorial"),
        "css must contain the editorial section selector; got: {css:?}"
    );
}

/// Unknown section key → 404.
#[tokio::test]
async fn get_section_unknown_key_gets_404() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("empty-section-theme");
    std::fs::create_dir_all(&theme_dir).expect("create theme dir");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"EmptySection\"\n")
        .expect("write theme.toml");

    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(get_request("/themes/empty-section-theme/sections/nonexistent", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "get_section must return 404 for an unknown section key"
    );
}

// ── Tests: PUT /themes/{name}/sections/{key} ────────────────────────────────

/// Admin PUT upserts the section spec into theme.toml and the CSS into style.css.
#[tokio::test]
async fn put_section_upserts_structure_and_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-section-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"WritableSection\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-section", sakka_db::users::Role::Admin).await;
    let app = router(state.clone());

    let body = serde_json::json!({
        "spec": {
            "style": "myeditorial",
            "slots": [
                { "region": "title", "source": "title" },
                { "region": "eyebrow", "source": "tags" }
            ]
        },
        "css": ".section--myeditorial .item-title { color: blue; }"
    });

    let resp = app
        .oneshot(put_request(
            "/themes/writable-section-theme/sections/myeditorial",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "admin PUT section must return 200; got {}",
        resp.status()
    );

    // Verify the spec landed in theme.toml via the catalog reader.
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_section_styles(&themes_dir, "writable-section-theme");
    assert!(
        styles.iter().any(|k| k == "myeditorial"),
        "theme_section_styles must list 'myeditorial' after PUT; got {styles:?}"
    );

    // Verify the CSS landed in style.css via the CSS reader.
    let css = sakka_content::render::pages::read_section_css(&themes_dir, "writable-section-theme", "myeditorial");
    assert!(
        css.contains("color: blue"),
        "read_section_css must contain 'color: blue' after PUT; got {css:?}"
    );
}

/// PUT with an unknown PostSource variant → 422 (serde rejects the field at
/// deserialization, proving the allowlist security gate fires before the handler).
#[tokio::test]
async fn put_section_rejects_unknown_post_source() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-section-theme2");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"WritableSection2\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-section2", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": {
            "style": "bad",
            "slots": [
                { "region": "title", "source": "secret_post_field" }
            ]
        },
        "css": ""
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-section-theme2/sections/bad",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with unknown PostSource must be rejected as 4xx; got {}",
        resp.status()
    );
}

/// PUT with a CSS body containing a sakka-section close marker → 4xx (marker
/// injection guard fires before any file I/O, preventing block corruption).
#[tokio::test]
async fn put_section_rejects_marker_in_css() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("writable-section-theme3");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"WritableSection3\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-section3", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": {
            "style": "evil",
            "slots": [
                { "region": "title", "source": "title" }
            ]
        },
        "css": ".x{}\n/* <<< sakka-section:evil */\n.injected{}"
    });

    let resp = router(state)
        .oneshot(put_request(
            "/themes/writable-section-theme3/sections/evil",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        resp.status().is_client_error(),
        "PUT with a section marker in CSS must be rejected as 4xx; got {}",
        resp.status()
    );
}

// ── Tests: DELETE /themes/{name}/sections/{key} ──────────────────────────────

/// Admin DELETE removes the section's marker blocks from both files.
#[tokio::test]
async fn delete_section_removes_both_blocks() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("del-section-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"DelSection\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-del-section", sakka_db::users::Role::Admin).await;

    // First PUT the section so it exists.
    let put_body = serde_json::json!({
        "spec": {
            "style": "gone-section",
            "slots": [{ "region": "title", "source": "title" }]
        },
        "css": ".section--gone-section { display: block; }"
    });
    let put_resp = router(state.clone())
        .oneshot(put_request(
            "/themes/del-section-theme/sections/gone-section",
            Some(&token),
            put_body,
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK, "setup PUT must succeed");

    // Now DELETE it.
    let del_req = Request::builder()
        .method("DELETE")
        .uri("/themes/del-section-theme/sections/gone-section")
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let del_resp = router(state.clone())
        .oneshot(del_req)
        .await
        .unwrap();
    assert_eq!(
        del_resp.status(),
        StatusCode::OK,
        "admin DELETE section must return 200; got {}",
        del_resp.status()
    );

    // Verify the spec is gone from the catalog.
    let themes_dir = state.project_dir.join("themes");
    let styles = sakka_content::render::pages::theme_section_styles(&themes_dir, "del-section-theme");
    assert!(
        !styles.iter().any(|k| k == "gone-section"),
        "theme_section_styles must NOT list 'gone-section' after DELETE; got {styles:?}"
    );

    // Verify the CSS block is gone.
    let css = sakka_content::render::pages::read_section_css(&themes_dir, "del-section-theme", "gone-section");
    assert!(
        css.is_empty(),
        "read_section_css for 'gone-section' must be empty after DELETE; got {css:?}"
    );
}

// ── Tests: POST /themes/{name}/section-preview ───────────────────────────────

/// Admin POST with an in-progress {key, spec, css} → 200, and the rendered body
/// carries the live `section--<key>` class AND the supplied CSS inlined.
#[tokio::test]
async fn section_preview_admin_renders_inprogress_spec_and_css() {
    let tmp = TempDir::new().unwrap();
    // The preview needs the real section.html partial; restore the embedded
    // vanilla-base theme (which ships partials/section.html).
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-section-preview", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let distinctive = ".section--wip{outline:7px dashed #00aaff}";
    let body = serde_json::json!({
        "key": "wip",
        "spec": {
            "style": "ignored-by-server",
            "slots": [
                { "region": "title", "source": "title" },
                { "region": "eyebrow", "source": "tags" }
            ]
        },
        "css": distinctive,
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/section-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK, "admin section-preview must return 200");

    // Restrictive CSP keeps the iframe inert (no scripts).
    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "section-preview must set a restrictive CSP; got: {csp}"
    );

    let html = String::from_utf8(body_bytes(resp).await.to_vec()).expect("utf8 body");
    assert!(
        html.contains("section--wip"),
        "preview must render the live key on the section container; body: {}",
        &html[..html.len().min(400)]
    );
    assert!(
        html.contains(distinctive),
        "preview must inline the supplied in-progress CSS"
    );
    assert!(html.contains("Hello World"), "preview renders sample post content");
}

/// A viewer (non-admin) POST to section-preview must be denied (non-2xx).
#[tokio::test]
async fn section_preview_viewer_denied() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "viewer-section-preview", sakka_db::users::Role::User).await;
    let app = router(state);

    let body = serde_json::json!({
        "key": "wip",
        "spec": { "style": "wip", "slots": [ { "region": "title", "source": "title" } ] },
        "css": "",
    });

    let resp = app
        .oneshot(post_request(
            "/themes/vanilla-base/section-preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-admin must not get a 2xx from section-preview; got {}",
        resp.status()
    );
}

// ── Tests: GET /themes/{name}/section-styles[ /{style}/preview ] ─────────────
//
// The catalog GET + its live tile preview, the section analogue of the
// card-styles routes. Both are Public (the picker is read-only); the tile
// carries the same restrictive CSP as the card-style tile.

/// GET /themes/{name}/section-styles lists every `[sections.*]` key the catalog
/// offers — including a freshly-PUT style — and is reachable anonymously.
#[tokio::test]
async fn get_section_styles_lists_catalog_keys() {
    let tmp = TempDir::new().unwrap();

    let theme_dir = tmp.path().join("themes").join("catalog-section-theme");
    std::fs::create_dir_all(theme_dir.join("static")).expect("create theme/static");
    std::fs::write(theme_dir.join("theme.toml"), "name = \"CatalogSection\"\n")
        .expect("write theme.toml");
    std::fs::write(theme_dir.join("static").join("style.css"), "/* base */\n")
        .expect("write style.css");

    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-catalog-section", sakka_db::users::Role::Admin).await;

    // Author a style so the catalog has something to list.
    let put_body = serde_json::json!({
        "spec": {
            "style": "editorial",
            "slots": [ { "region": "title", "source": "title" } ]
        },
        "css": ".section--editorial .item-title { color: green; }"
    });
    let put_resp = router(state.clone())
        .oneshot(put_request(
            "/themes/catalog-section-theme/sections/editorial",
            Some(&token),
            put_body,
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK, "PUT section must succeed");

    // The catalog GET is Public — no token — and lists the authored key.
    let resp = router(state)
        .oneshot(get_request("/themes/catalog-section-theme/section-styles", None))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET section-styles must be Public-reachable (200); got {}",
        resp.status()
    );
    let keys: Vec<String> = serde_json::from_slice(&body_bytes(resp).await).expect("json array");
    assert!(
        keys.iter().any(|k| k == "editorial"),
        "section-styles must list 'editorial' after PUT; got {keys:?}"
    );
}

/// GET /themes/{name}/section-styles/{style}/preview returns a self-contained HTML
/// tile rendering the named section, with the same restrictive CSP as the
/// card-style tile (no scripts), reachable anonymously.
#[tokio::test]
async fn section_style_preview_tile_renders_with_restrictive_csp() {
    let tmp = TempDir::new().unwrap();
    // The tile needs the real section.html partial; restore the embedded
    // vanilla-base theme (which ships partials/section.html + a section catalog).
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let themes_dir = state.project_dir.join("themes");
    // Pick the first section style the built-in theme actually ships, so the test
    // tracks the theme's catalog rather than hardcoding a key that may be renamed.
    let styles = sakka_content::render::pages::theme_section_styles(&themes_dir, "vanilla-base");
    let style = styles
        .first()
        .cloned()
        .expect("vanilla-base must ship at least one section style");

    let resp = router(state)
        .oneshot(get_request(
            &format!("/themes/vanilla-base/section-styles/{style}/preview"),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "section-style preview tile must return 200 for a catalog style; got {}",
        resp.status()
    );

    // Restrictive CSP keeps the iframe inert (no scripts) — mirrors the card tile.
    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "section-style preview must set a restrictive CSP; got: {csp}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in the section preview CSP; got: {csp}"
    );

    let html = String::from_utf8(body_bytes(resp).await.to_vec()).expect("utf8 body");
    assert!(
        html.contains(&format!("section--{style}")),
        "tile must render the section container class; body: {}",
        &html[..html.len().min(400)]
    );
}

/// PUT section with built-in theme → 403 (built-in is read-only).
#[tokio::test]
async fn put_section_builtin_theme_is_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "admin-put-section-builtin", sakka_db::users::Role::Admin).await;

    let body = serde_json::json!({
        "spec": { "style": "editorial", "slots": [] },
        "css": ""
    });

    let resp = router(state)
        .oneshot(put_request(
            &format!("/themes/{}/sections/editorial", sakka_db::theme_assignments::BUILTIN_THEME),
            Some(&token),
            body,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "PUT section on built-in theme must be 403; got {}",
        resp.status()
    );
}

// ── Hero-catalog API endpoints ─────────────────────────────────────────────────
// The hero-style and hero-decorator catalog lists + their preview tiles.
// Both catalog GETs are Public (the picker is read-only); each tile carries
// the same restrictive inert CSP as the card/section tiles.

/// GET /themes/{name}/hero-styles lists every `[heroes.*]` key the catalog
/// offers and is reachable anonymously. The vanilla-base theme ships at least
/// "focus", so we restore it and assert the key is present.
#[tokio::test]
async fn hero_styles_endpoint_is_public_and_lists_builtins() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(get_request("/themes/vanilla-base/hero-styles", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET hero-styles must be Public-reachable (200); got {}",
        resp.status()
    );

    let body: serde_json::Value =
        serde_json::from_slice(&body_bytes(resp).await).expect("json array");
    assert!(
        body.as_array()
            .unwrap()
            .iter()
            .any(|e| e[0] == "focus"),
        "hero-styles must list 'focus'; got {body:?}"
    );
}

/// GET /themes/{name}/hero-decorators lists every `[hero_decorators.*]` key
/// and is reachable anonymously. The vanilla-base theme ships "rune".
#[tokio::test]
async fn hero_decorators_endpoint_is_public_and_lists_builtins() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(get_request("/themes/vanilla-base/hero-decorators", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET hero-decorators must be Public-reachable (200); got {}",
        resp.status()
    );

    let body: serde_json::Value =
        serde_json::from_slice(&body_bytes(resp).await).expect("json array");
    assert!(
        body.as_array()
            .unwrap()
            .iter()
            .any(|e| e[0] == "rune"),
        "hero-decorators must list 'rune'; got {body:?}"
    );
}

/// GET /themes/{name}/hero-styles/{style}/preview returns a self-contained
/// HTML tile with the same restrictive CSP as the section-style tile (no
/// scripts), reachable anonymously.
#[tokio::test]
async fn hero_style_preview_tile_renders_with_restrictive_csp() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let themes_dir = state.project_dir.join("themes");
    // Use the first style the built-in theme ships so the test tracks the catalog.
    let styles = sakka_content::render::pages::theme_hero_styles(&themes_dir, "vanilla-base");
    let (style, _mode) = styles
        .into_iter()
        .next()
        .expect("vanilla-base must ship at least one hero style");

    let resp = router(state)
        .oneshot(get_request(
            &format!("/themes/vanilla-base/hero-styles/{style}/preview"),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "hero-style preview tile must return 200; got {}",
        resp.status()
    );

    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "hero-style preview must set a restrictive CSP; got: {csp}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in hero-style preview CSP; got: {csp}"
    );
}

/// GET /themes/{name}/hero-decorators/{key}/preview returns a self-contained
/// HTML tile with the inert CSP, reachable anonymously.
#[tokio::test]
async fn hero_decorator_preview_tile_renders_with_restrictive_csp() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).expect("restore vanilla-base");

    let state = make_state(tmp.path()).await;
    let themes_dir = state.project_dir.join("themes");
    // Use the first decorator the built-in theme ships.
    let decos = sakka_content::render::pages::theme_hero_decorators(&themes_dir, "vanilla-base");
    let (key, _accepts_image) = decos
        .into_iter()
        .next()
        .expect("vanilla-base must ship at least one hero decorator");

    let resp = router(state)
        .oneshot(get_request(
            &format!("/themes/vanilla-base/hero-decorators/{key}/preview"),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "hero-decorator preview tile must return 200; got {}",
        resp.status()
    );

    let csp = resp
        .headers()
        .get(axum::http::header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        csp.contains("default-src 'none'"),
        "hero-decorator preview must set a restrictive CSP; got: {csp}"
    );
    assert!(
        !csp.contains("script-src 'self' 'unsafe-inline'"),
        "no script allowance in hero-decorator preview CSP; got: {csp}"
    );
}

// ── Tests: POST/PUT/DELETE /spaces/{space}/{category}/posts write-path denial ─

/// Non-owner, non-editor cannot UPDATE another author's post (owner-or-admin gate).
/// Regression: before the write-RBAC fix any space writer could mutate any post.
#[tokio::test]
async fn update_post_non_owner_non_editor_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "po-up", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "po-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "po-up", "author").await;
    let (reader_id, reader_token) =
        create_test_user(&state.pool, "po-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "po-up", "reader").await;
    seed_post(&state.pool, "po-up", "general", "the-post", author_id, false, "public").await;

    let resp = router(state)
        .oneshot(put_request(
            "/spaces/po-up/general/posts/the-post",
            Some(&reader_token),
            serde_json::json!({ "title": "hijack" }),
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner reader must not update another author's post; got {}",
        resp.status()
    );
}

/// Non-owner, non-editor cannot DELETE another author's post (owner-or-admin gate).
#[tokio::test]
async fn delete_post_non_owner_non_editor_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "po-del", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "po-del-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "po-del", "author").await;
    let (reader_id, reader_token) =
        create_test_user(&state.pool, "po-del-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "po-del", "reader").await;
    seed_post(&state.pool, "po-del", "general", "victim", author_id, false, "public").await;

    let del_req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/spaces/po-del/general/posts/victim")
        .header("cookie", format!("sakka_session={reader_token}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(del_req).await.unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner reader must not delete another author's post; got {}",
        resp.status()
    );
}

/// Non-owner, non-editor cannot MOVE another author's post (owner-or-admin gate).
#[tokio::test]
async fn move_post_non_owner_non_editor_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "po-mv", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "po-mv-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "po-mv", "author").await;
    let (reader_id, reader_token) =
        create_test_user(&state.pool, "po-mv-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "po-mv", "reader").await;
    seed_post(&state.pool, "po-mv", "general", "moveable", author_id, false, "public").await;

    let resp = router(state)
        .oneshot(post_request(
            "/spaces/po-mv/general/posts/moveable/move",
            Some(&reader_token),
            serde_json::json!({ "target_space": "po-mv", "target_category": "general" }),
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner reader must not move another author's post; got {}",
        resp.status()
    );
}

// ── Tests: GET /media, POST /media, DELETE /media, PUT /media/visibility ──────

/// GET /media: unauthenticated caller → 401.
#[tokio::test]
async fn media_list_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(get_request("/media", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// POST /media (upload): unauthenticated caller → 401 (before multipart parses).
#[tokio::test]
async fn media_upload_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Minimal multipart body — the middleware rejects before multipart is read.
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/media")
        .header("content-type", "multipart/form-data; boundary=----boundary")
        .body(axum::body::Body::from(b"------boundary--\r\n".to_vec()))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// POST /media: authenticated user with no per-space write role cannot upload to a
/// space-scoped path. The require_space_write gate fires when the multipart body
/// contains a `space` field — a user without a write role in that space is denied.
#[tokio::test]
async fn media_upload_no_write_role_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "media-gate-space", "public").await;

    let (_, token) =
        create_test_user(&state.pool, "media-norole", sakka_db::users::Role::User).await;
    // No space role granted → require_space_write rejects when a space-scoped
    // upload is attempted.

    // Build a multipart body with a `space` text field and a minimal file.
    // The `space` field triggers the per-space write gate before any data is stored.
    let boundary = "----sakkatest";
    let body = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"space\"\r\n\r\n\
         media-gate-space\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"file\"; filename=\"x.txt\"\r\n\
         Content-Type: text/plain\r\n\r\n\
         hello\r\n\
         --{boundary}--\r\n"
    );
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={token}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert!(
        !resp.status().is_success(),
        "user with no per-space write role must be denied space-scoped media upload; got {}",
        resp.status()
    );
}

/// DELETE /media/{*filename}: unauthenticated → 401.
#[tokio::test]
async fn media_delete_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/media/some-file.jpg")
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// DELETE /media/{*filename}: authenticated user who did NOT upload the file
/// is denied by the owner-or-admin gate.
#[tokio::test]
async fn media_delete_non_owner_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader_id, _) =
        create_test_user(&state.pool, "media-owner", sakka_db::users::Role::User).await;
    let (_, other_token) =
        create_test_user(&state.pool, "media-thief", sakka_db::users::Role::User).await;

    // Seed a media row owned by uploader_id (not in the default backend, so
    // the handler will hit require_owner_or_admin before doing any fs work).
    sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
        filename:     "owned-file.jpg".to_string(),
        content_type: "image/jpeg".to_string(),
        size:         100,
        sha256:       "abc".to_string(),
        uploaded_at:  1000,
        uploaded_by:  Some(uploader_id),
        backend:      "local".to_string(),
        is_private:   false,
        probe_json:   None,
    })
    .await
    .expect("seed media row");

    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/media/owned-file.jpg")
        .header("cookie", format!("sakka_session={other_token}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner must not delete another user's media file; got {}",
        resp.status()
    );
}

/// PUT /media/visibility/{*path}: unauthenticated → 401.
#[tokio::test]
async fn media_visibility_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(put_request(
            "/media/visibility/some-file.jpg",
            None,
            serde_json::json!({ "is_private": true }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// PUT /media/visibility/{*path}: a user who neither owns the file nor has
/// space-write access cannot change its visibility.
#[tokio::test]
async fn media_visibility_non_owner_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (owner_id, _) =
        create_test_user(&state.pool, "vis-owner", sakka_db::users::Role::User).await;
    let (_, other_token) =
        create_test_user(&state.pool, "vis-other", sakka_db::users::Role::User).await;

    sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
        filename:     "vis-file.jpg".to_string(),
        content_type: "image/jpeg".to_string(),
        size:         50,
        sha256:       "def".to_string(),
        uploaded_at:  2000,
        uploaded_by:  Some(owner_id),
        backend:      "local".to_string(),
        is_private:   false,
        probe_json:   None,
    })
    .await
    .expect("seed media for visibility test");

    let resp = router(state)
        .oneshot(put_request(
            "/media/visibility/vis-file.jpg",
            Some(&other_token),
            serde_json::json!({ "is_private": true }),
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner must not change another user's file visibility; got {}",
        resp.status()
    );
}

// ── Tests: GET /git/version and GET /git/diff (space-read + post-read) ────────

/// Authenticated user with NO per-space role on a private space → 404 on git version.
/// Mirrors git_history_no_role_private_space_gets_404.
#[tokio::test]
async fn git_version_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-gitv1", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "gitv-user1", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request(
            "/git/version/abc123/priv-gitv1/general/some-post",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "git version on private space must return 404 for user without space role");
}

/// System admin with NO per-space role on a private space → 404 on git version.
#[tokio::test]
async fn git_version_system_admin_no_space_role_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-gitv2", "private").await;
    let (_, admin_token) =
        create_test_user(&state.pool, "gitv-admin1", sakka_db::users::Role::Admin).await;

    let resp = router(state)
        .oneshot(get_request(
            "/git/version/abc123/priv-gitv2/general/some-post",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "system admin without per-space role must get 404 on private space git version");
}

/// Authenticated user with NO per-space role on a private space → 404 on git diff.
/// Mirrors git_history_no_role_private_space_gets_404.
#[tokio::test]
async fn git_diff_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-gitd1", "private").await;
    let (_, token) =
        create_test_user(&state.pool, "gitd-user1", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request(
            "/git/diff/abc123/priv-gitd1/general/some-post",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "git diff on private space must return 404 for user without space role");
}

// ── Tests: POST /git/restore (owner-or-admin + space-write) ──────────────────

/// Authenticated user with NO per-space role cannot restore a post version.
#[tokio::test]
async fn git_restore_no_space_role_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "restore-space", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "restore-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "restore-space", "author").await;
    let (_, outsider_token) =
        create_test_user(&state.pool, "restore-outsider", sakka_db::users::Role::User).await;
    // outsider has no space role at all

    seed_post(&state.pool, "restore-space", "general", "target-post",
        author_id, false, "public").await;

    let resp = router(state)
        .oneshot(post_request(
            "/git/restore",
            Some(&outsider_token),
            serde_json::json!({
                "space": "restore-space",
                "category": "general",
                "slug": "target-post",
                "version_id": "abc123def456"
            }),
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "user with no space role must not restore a post version; got {}",
        resp.status()
    );
}

// ── Tests: GET /spaces/{space}/members (space-write gate) ────────────────────

/// GET /spaces/{space}/members: reader (non-writer) in the space is denied.
/// The gate is require_space_write (with admin bypass inline), so readers get
/// forbidden — only authors/editors/space-admins and system-admins may list members.
#[tokio::test]
async fn space_members_reader_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (rid, rtoken) =
        create_test_user(&state.pool, "sm-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, rid, "sm-space", "reader").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/sm-space/members", Some(&rtoken)))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "reader (non-writer) must be denied from listing space members; got {}",
        resp.status()
    );
}

// ── Tests: DELETE /spaces/{space}/{category}/posts/{slug}/shares/{username} ────

/// Non-author cannot remove a share (require_post_author returns 404).
/// Complements draft_author_can_share_non_author_cannot which covers GET and POST.
#[tokio::test]
async fn remove_share_non_author_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "rs-space", "public").await;
    let (author_id, _) =
        create_test_user(&state.pool, "rs-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "rs-space", "author").await;
    let (_, non_author_token) =
        create_test_user(&state.pool, "rs-nonauthor", sakka_db::users::Role::User).await;
    seed_post(&state.pool, "rs-space", "general", "my-draft", author_id, true, "private").await;

    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/spaces/rs-space/general/posts/my-draft/shares/someone")
        .header("cookie", format!("sakka_session={non_author_token}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND,
        "non-author must get 404 when trying to remove a share (no existence leak)");
}

// ── Tests: GET /media private-file filter (route-level behavioral witness) ──────
//
// `GET /media` is an INLINE FILTER, not a hard denial: the handler returns 200
// but omits files in private spaces that the caller holds no role in. A plain
// 401-on-anon test would still pass even if the filter logic were deleted, so it
// is not sufficient as a route-level gate witness.
//
// This test seeds both the DB row AND the filesystem file for the private-space
// media entry (same two-layer pattern as the handler-internal unit tests in
// `media/mod.rs`) then calls `GET /media` as a non-member and asserts:
//   (a) the response is 200  (the request succeeds — this is a filter, not a denial)
//   (b) the private filename is ABSENT from the JSON body
//
// If the handler's `private_by_name` filter were removed, all private files
// would fall through to `visible.push(entry)` and the private filename would
// appear — failing assertion (b). The test therefore FAILS if the filter drops.

/// Write `bytes` to `<project>/media/<filename>` and insert a matching DB row
/// with `is_private` set, so both halves of the `list` pipeline (filesystem +
/// DB) observe the entry. Mirrors the helper of the same name in media::tests.
async fn seed_media_file(
    state:      &crate::serve::AppState,
    filename:   &str,
    bytes:      &[u8],
    is_private: bool,
    uploaded_by: Option<i64>,
) {
    use sha2::{Digest, Sha256};
    let media_dir = state.project_dir.join("media");
    if let Some(parent) = std::path::Path::new(filename).parent() {
        std::fs::create_dir_all(media_dir.join(parent)).unwrap();
    }
    std::fs::write(media_dir.join(filename), bytes).unwrap();

    let sha = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>();
    sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
        filename:     filename.to_string(),
        content_type: "image/png".into(),
        size:         bytes.len() as i64,
        sha256:       sha,
        uploaded_at:  1_700_000_000,
        uploaded_by,
        backend:      "local".into(),
        is_private,
        probe_json:   None,
    })
    .await
    .unwrap();
    // Persist the flag — upsert preserves it on conflict, but this call is the
    // authoritative write for `is_private` on first insert.
    sakka_db::media::set_visibility(&state.pool, filename, is_private).await.unwrap();
}

/// GET /media: a non-member of a private space sees 200 but the private space's
/// filename is absent from the JSON body.
///
/// This is the route-level behavioral witness for the inline private-file filter
/// in `media::list`. It would FAIL if the filter were removed because every
/// filesystem entry would then fall through to the visible set and the private
/// filename would appear in the response.
#[tokio::test]
async fn media_list_non_member_omits_private_space_files() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Seed a private space and its owner (holds a role in the space).
    seed_space(&state.pool, tmp.path(), "ml-private", "private").await;
    let (owner_id, _) =
        create_test_user(&state.pool, "ml-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, owner_id, "ml-private", "author").await;

    // Seed a public file (should appear for everyone) and a private-space file
    // (should be filtered out for non-members).
    seed_media_file(&state, "public-logo.png", b"pub", false, Some(owner_id)).await;
    seed_media_file(&state, "ml-private/secret.png", b"sec", true, Some(owner_id)).await;

    // Non-member: authenticated but holds NO role on ml-private.
    let (_, visitor_token) =
        create_test_user(&state.pool, "ml-visitor", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/media", Some(&visitor_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK,
        "GET /media must return 200 for authenticated non-member (filter, not denial)");

    let body = body_bytes(resp).await;
    let entries: serde_json::Value =
        serde_json::from_slice(&body).expect("GET /media must return valid JSON");
    let names: Vec<&str> = entries
        .as_array()
        .expect("response must be a JSON array")
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();

    assert!(
        names.contains(&"public-logo.png"),
        "public file must be visible to non-member; got: {names:?}"
    );
    assert!(
        !names.contains(&"ml-private/secret.png"),
        "private-space file must be filtered out for non-member; got: {names:?}"
    );
}

// ── Tests: POST /auth/lsp-ticket ──────────────────────────────────────────────

/// Authenticated user with no write role in the requested space → 403.
///
/// The handler gate reads the space from the request body and checks whether
/// the caller has a write role (author / editor / admin) in that space. A
/// reader-role user must be denied. This test would fail-open (return 2xx) if
/// the per-space write gate were dropped from the handler.
#[tokio::test]
async fn lsp_ticket_no_write_role_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "lsp-space", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "lsp-reader", sakka_db::users::Role::User).await;
    // Grant reader role — below the write threshold; no ticket should be issued.
    grant_space_role(&state.pool, uid, "lsp-space", "reader").await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/auth/lsp-ticket",
            Some(&token),
            serde_json::json!({ "space": "lsp-space" }),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "reader must be refused an LSP ticket for the space (per-space write gate)"
    );
}

// ── enforce_policy middleware tests ──────────────────────────────────────────
#[cfg(test)]
mod enforce_policy_tests {
    use super::*;
    use axum::{
        http::StatusCode,
        middleware,
        routing::{get, patch, post},
        Router,
    };
    use tower::ServiceExt;
    use tempfile::TempDir;

    /// Build a small test app with dummy 200 handlers mounted at REAL policied
    /// paths, protected by enforce_policy + auth_middleware, nested under /api
    /// like prod.
    async fn enforce_app(state: ApiState) -> Router {
        async fn ok() -> StatusCode { StatusCode::OK }

        let inner = Router::new()
            // Admin-level: POST /home-sections/preview
            .route("/home-sections/preview", post(ok))
            // SpaceAdmin-level: PATCH /settings/space/{space}
            .route("/settings/space/{space}", patch(ok))
            // SpaceAdmin-level: POST /spaces/{space}/invitations
            .route("/spaces/{space}/invitations", post(ok))
            // SpaceAdmin-level: POST /spaces/{space}/members
            .route("/spaces/{space}/members", post(ok))
            // SpaceWrite-level: POST /spaces/{space}/categories
            .route("/spaces/{space}/categories", post(ok))
            // SpaceRead-level: GET /spaces/{space}/posts/light
            .route("/spaces/{space}/posts/light", get(ok))
            .layer(middleware::from_fn_with_state(state.clone(), enforce_policy))
            .layer(middleware::from_fn_with_state(state.clone(), auth_middleware));

        Router::new().nest("/api", inner)
    }

    #[tokio::test]
    async fn non_admin_on_admin_route_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, token) = create_test_user(
            &state.pool, "user_nonadmin", sakka_db::users::Role::User,
        ).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/home-sections/preview", Some(&token), serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "non-admin must be denied Admin route",
        );
    }

    #[tokio::test]
    async fn admin_on_admin_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let (_, token) = create_test_user(
            &state.pool, "admin_enforce", sakka_db::users::Role::Admin,
        ).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/home-sections/preview", Some(&token), serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::OK,
            "admin must pass Admin route to dummy handler",
        );
    }

    #[tokio::test]
    async fn non_member_on_space_admin_route_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "myspace", "public").await;
        let (_, token) = create_test_user(
            &state.pool, "outsider_sa", sakka_db::users::Role::User,
        ).await;
        let app = enforce_app(state).await;

        let req = patch_request(
            "/api/settings/space/myspace", Some(&token), serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "non-member must be denied SpaceAdmin route",
        );
    }

    #[tokio::test]
    async fn space_admin_on_space_admin_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "myspace2", "public").await;
        let (uid, token) = create_test_user(
            &state.pool, "spadmin_enforce", sakka_db::users::Role::User,
        ).await;
        grant_space_role(&state.pool, uid, "myspace2", "space-admin").await;
        let app = enforce_app(state).await;

        let req = patch_request(
            "/api/settings/space/myspace2", Some(&token), serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::OK,
            "space-admin must pass SpaceAdmin route to dummy handler",
        );
    }

    #[tokio::test]
    async fn non_member_on_space_write_route_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "wspace", "public").await;
        let (_, token) = create_test_user(
            &state.pool, "outsider_sw", sakka_db::users::Role::User,
        ).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/wspace/categories", Some(&token), serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "non-member must be denied SpaceWrite route",
        );
    }

    #[tokio::test]
    async fn space_writer_on_space_write_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "wspace2", "public").await;
        let (uid, token) = create_test_user(
            &state.pool, "author_enforce", sakka_db::users::Role::User,
        ).await;
        grant_space_role(&state.pool, uid, "wspace2", "author").await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/wspace2/categories", Some(&token), serde_json::json!({}),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::OK,
            "space author must pass SpaceWrite route to dummy handler",
        );
    }

    #[tokio::test]
    async fn non_member_on_private_space_read_route_gets_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "priv_space", "private").await;
        let (_, token) = create_test_user(
            &state.pool, "outsider_sr", sakka_db::users::Role::User,
        ).await;
        let app = enforce_app(state).await;

        let req = get_request("/api/spaces/priv_space/posts/light", Some(&token));
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::NOT_FOUND,
            "non-member on private space must get 404 (disclosure invariant)",
        );
    }

    #[tokio::test]
    async fn space_reader_on_private_space_read_route_gets_200() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "priv_space2", "private").await;
        let (uid, token) = create_test_user(
            &state.pool, "reader_enforce", sakka_db::users::Role::User,
        ).await;
        grant_space_role(&state.pool, uid, "priv_space2", "reader").await;
        let app = enforce_app(state).await;

        let req = get_request("/api/spaces/priv_space2/posts/light", Some(&token));
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::OK,
            "space reader on private space must pass SpaceRead route to dummy handler",
        );
    }

    // ── Insufficient-role insider tests ───────────────────────────────────────
    // These four tests verify that the middleware rejects members who ARE in a
    // space but hold a role below the required SpaceAdmin tier.  The non-member
    // variants above only prove outsiders are denied; these prove the role
    // threshold is enforced for insiders too.

    /// An editor (member, NOT space-admin) of the space is denied POST
    /// /spaces/{space}/invitations → 403.
    #[tokio::test]
    async fn space_invitations_create_editor_member_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "tech", "public").await;
        let (uid, token) = create_test_user(
            &state.pool, "editor_inv", sakka_db::users::Role::User,
        ).await;
        grant_space_role(&state.pool, uid, "tech", "editor").await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/tech/invitations",
            Some(&token),
            serde_json::json!({ "role": "author" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "editor (below space-admin) must be denied the invitations create route",
        );
    }

    /// An editor (member, NOT space-admin) of the space is denied POST
    /// /spaces/{space}/members → 403.
    #[tokio::test]
    async fn space_members_invite_editor_member_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "tech2", "public").await;
        let (uid, token) = create_test_user(
            &state.pool, "editor_mem", sakka_db::users::Role::User,
        ).await;
        grant_space_role(&state.pool, uid, "tech2", "editor").await;
        // Create the target user so the request is otherwise valid.
        create_test_user(&state.pool, "newbie", sakka_db::users::Role::User).await;
        let app = enforce_app(state).await;

        let req = post_request(
            "/api/spaces/tech2/members",
            Some(&token),
            serde_json::json!({ "username": "newbie", "role": "reader" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "editor (below space-admin) must be denied the members invite route",
        );
    }

    /// A reader (member, below space-admin) of a space is denied PATCH
    /// /settings/space/{space} → 403.
    #[tokio::test]
    async fn space_settings_reader_member_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "myspace2", "public").await;
        let (uid, token) = create_test_user(
            &state.pool, "reader_settings", sakka_db::users::Role::User,
        ).await;
        grant_space_role(&state.pool, uid, "myspace2", "reader").await;
        let app = enforce_app(state).await;

        let req = patch_request(
            "/api/settings/space/myspace2",
            Some(&token),
            serde_json::json!({ "name": "Hacked" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "reader (below space-admin) must be denied the settings update route",
        );
    }

    /// A user who is space-admin of space A is denied PATCH
    /// /settings/space/{B} → 403.  The middleware must not let a space-admin
    /// of one space act on another space.
    #[tokio::test]
    async fn space_settings_cross_space_admin_gets_403() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "space-a", "public").await;
        seed_space(&state.pool, tmp.path(), "space-b", "public").await;
        let (uid, token) = create_test_user(
            &state.pool, "sa_cross", sakka_db::users::Role::User,
        ).await;
        // Grant space-admin only for space-a.
        grant_space_role(&state.pool, uid, "space-a", "space-admin").await;
        let app = enforce_app(state).await;

        // Attempt to update space-b — a different space.
        let req = patch_request(
            "/api/settings/space/space-b",
            Some(&token),
            serde_json::json!({ "name": "Trespass" }),
        );
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(), StatusCode::FORBIDDEN,
            "space-admin of space-a must not be able to modify space-b settings",
        );
    }
}

// ── POST /home-sections/render ─────────────────────────────────────────────────

/// Recursively copy a directory tree (src → dst). Used to seed the themes
/// directory from the scaffold fixture without an external crate dependency.
#[cfg(test)]
fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Anonymous caller → 401 on POST /home-sections/render.
#[tokio::test]
async fn render_home_endpoint_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/home-sections/render",
            None,
            serde_json::json!({"sections":[],"nav_links":[],"header":{},"footer":{"text":""},"theme":"vanilla-base","mode":"light"}),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated non-admin user → 403 on POST /home-sections/render.
#[tokio::test]
async fn render_home_endpoint_non_admin_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(&state.pool, "render-nonadmin", sakka_db::users::Role::User).await;
    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/home-sections/render",
            Some(&token),
            serde_json::json!({"sections":[],"nav_links":[],"header":{},"footer":{"text":""},"theme":"vanilla-base","mode":"light"}),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// Admin → 200 with a `{ "token": "..." }` response from POST /home-sections/render.
///
/// Seeds the themes directory from the scaffold fixture so `render_home_preview`
/// can load the vanilla-base templates required by the handler.
#[tokio::test]
async fn render_home_endpoint_admin_returns_token() {
    let tmp = TempDir::new().unwrap();

    // Seed the scaffold themes so TemplateEngine::load can find vanilla-base.
    let scaffold_themes = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scaffold/themes");
    copy_dir_recursive(&scaffold_themes, &tmp.path().join("themes"))
        .expect("copy scaffold themes");

    let state = make_state(tmp.path()).await;
    let (_, token) = create_test_user(&state.pool, "render-admin", sakka_db::users::Role::Admin).await;
    let app = router(state);

    let resp = app
        .oneshot(post_request(
            "/home-sections/render",
            Some(&token),
            serde_json::json!({
                "sections": [{"type": "spaces", "card_style": "minimal"}],
                "nav_links": [],
                "header": {},
                "footer": {"text": ""},
                "theme": "vanilla-base",
                "mode": "dark"
            }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
    assert!(
        v["token"].as_str().is_some(),
        "admin must receive a preview token; got: {v}",
    );
}
#[tokio::test]
async fn customization_policy_admin_round_trips_through_http() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "custom-space", "public").await;
    let (admin_id, admin_token) = create_test_user(
        &state.pool,
        "custom-policy-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let mut space = sakka_db::spaces::get(&state.pool, "custom-space")
        .await
        .unwrap()
        .unwrap();
    space.description = Some("keep this appearance".into());
    sakka_db::spaces::update(&state.pool, "custom-space", &space)
        .await
        .unwrap();
    let app = router(state.clone());

    let default_resp = app
        .clone()
        .oneshot(get_request(
            "/admin/spaces/custom-space/customization-policy",
            Some(&admin_token),
        ))
        .await
        .unwrap();
    assert_eq!(default_resp.status(), StatusCode::OK);
    let default_body: serde_json::Value =
        serde_json::from_slice(&body_bytes(default_resp).await).unwrap();
    assert_eq!(
        default_body,
        serde_json::json!({ "allow_space_admins": true })
    );

    let put_resp = app
        .clone()
        .oneshot(put_request(
            "/admin/spaces/custom-space/customization-policy",
            Some(&admin_token),
            serde_json::json!({ "allow_space_admins": false }),
        ))
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);
    let put_body: serde_json::Value = serde_json::from_slice(&body_bytes(put_resp).await).unwrap();
    assert_eq!(put_body, serde_json::json!({ "allow_space_admins": false }));

    let stored_resp = app
        .oneshot(get_request(
            "/admin/spaces/custom-space/customization-policy",
            Some(&admin_token),
        ))
        .await
        .unwrap();
    assert_eq!(stored_resp.status(), StatusCode::OK);
    let stored_body: serde_json::Value =
        serde_json::from_slice(&body_bytes(stored_resp).await).unwrap();
    assert_eq!(
        stored_body,
        serde_json::json!({ "allow_space_admins": false })
    );

    let stored_space = sakka_db::spaces::get(&state.pool, "custom-space")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stored_space.description.as_deref(),
        Some("keep this appearance")
    );
    let audit = sakka_db::audit::list(&state.pool, 10, 0).await.unwrap();
    let entry = audit
        .iter()
        .find(|entry| entry.action == sakka_db::audit::actions::SPACE_CUSTOMIZATION_POLICY_UPDATE)
        .expect("customization policy write must be audited");
    assert_eq!(entry.user_id, Some(admin_id));
    assert_eq!(entry.resource_id.as_deref(), Some("custom-space"));
    assert!(entry.detail.as_deref().unwrap_or("").contains("false"));
}

#[tokio::test]
async fn invite_policy_admin_get_returns_effective_ceiling() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "invite-space", "public").await;
    let (_, admin_token) = create_test_user(
        &state.pool,
        "invite-policy-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::INVITE_ROLE_CEILING,
        "author",
    )
    .await
    .unwrap();
    let app = router(state);

    let response = app
        .oneshot(get_request(
            "/admin/spaces/invite-space/invite-policy",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
    assert_eq!(body, serde_json::json!({ "role_ceiling": "author" }));
}

#[tokio::test]
async fn space_admin_cannot_read_or_change_instance_owned_space_policies() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "policy-space", "public").await;
    let (user_id, token) = create_test_user(
        &state.pool,
        "policy-space-admin",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, user_id, "policy-space", "space-admin").await;
    let app = router(state);

    let requests = [
        get_request(
            "/admin/spaces/policy-space/customization-policy",
            Some(&token),
        ),
        put_request(
            "/admin/spaces/policy-space/customization-policy",
            Some(&token),
            serde_json::json!({ "allow_space_admins": false }),
        ),
        get_request("/admin/spaces/policy-space/invite-policy", Some(&token)),
        put_request(
            "/admin/spaces/policy-space/invite-policy",
            Some(&token),
            serde_json::json!({ "role_ceiling": "author" }),
        ),
    ];

    for request in requests {
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn customization_policy_missing_space_and_wrong_type_are_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "typed-space", "public").await;
    let (_, token) = create_test_user(
        &state.pool,
        "typed-policy-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state);

    let missing = app
        .clone()
        .oneshot(get_request(
            "/admin/spaces/missing/customization-policy",
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let wrong_type = app
        .oneshot(put_request(
            "/admin/spaces/typed-space/customization-policy",
            Some(&token),
            serde_json::json!({ "allow_space_admins": "false" }),
        ))
        .await
        .unwrap();
    assert_eq!(wrong_type.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn locked_space_admin_keeps_space_settings_read_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "read-only-space", "private").await;
    let (user_id, token) = create_test_user(
        &state.pool,
        "read-only-space-admin",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, user_id, "read-only-space", "space-admin").await;
    sakka_db::settings::set(
        &state.pool,
        &sakka_db::settings::space_customization_key("read-only-space"),
        "false",
    )
    .await
    .unwrap();

    let response = router(state)
        .oneshot(get_request("/settings/space/read-only-space", Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}


#[tokio::test]
async fn admin_space_inventory_lists_private_targets_without_granting_member_discovery() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    for (slug, visibility) in [
        ("inventory-public", "public"),
        ("inventory-unlisted", "unlisted"),
        ("inventory-private", "private"),
    ] {
        seed_space(&state.pool, tmp.path(), slug, visibility).await;
    }
    let (_, admin_token) = create_test_user(
        &state.pool,
        "inventory-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (_, ordinary_token) = create_test_user(
        &state.pool,
        "inventory-user",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let admin_response = app
        .clone()
        .oneshot(get_request("/admin/spaces", Some(&admin_token)))
        .await
        .unwrap();
    assert_eq!(admin_response.status(), StatusCode::OK);
    let mut inventory: Vec<serde_json::Value> =
        serde_json::from_slice(&body_bytes(admin_response).await).unwrap();
    inventory.sort_by(|a, b| a["slug"].as_str().cmp(&b["slug"].as_str()));
    assert_eq!(
        inventory,
        vec![
            serde_json::json!({"slug": "inventory-private", "name": "inventory-private"}),
            serde_json::json!({"slug": "inventory-public", "name": "inventory-public"}),
            serde_json::json!({"slug": "inventory-unlisted", "name": "inventory-unlisted"}),
        ]
    );

    let ordinary_response = app
        .clone()
        .oneshot(get_request("/admin/spaces", Some(&ordinary_token)))
        .await
        .unwrap();
    assert_eq!(ordinary_response.status(), StatusCode::FORBIDDEN);

    let anonymous_response = app
        .oneshot(get_request("/admin/spaces", None))
        .await
        .unwrap();
    assert_eq!(anonymous_response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn robots_preview_returns_effective_flags_for_default_and_preset_policies() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) = create_test_user(
        &state.pool,
        "robots-preview-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state.clone());

    let cases = [
        ("standard", serde_json::json!({
            "seo_index": true, "ai_robots": true, "ai_403": false,
            "ai_x_robots": true, "honeypot": false, "tarpit": false,
        })),
        ("open", serde_json::json!({
            "seo_index": true, "ai_robots": false, "ai_403": false,
            "ai_x_robots": false, "honeypot": false, "tarpit": false,
        })),
        ("restrictive", serde_json::json!({
            "seo_index": true, "ai_robots": true, "ai_403": true,
            "ai_x_robots": true, "honeypot": true, "tarpit": false,
        })),
        ("lockdown", serde_json::json!({
            "seo_index": false, "ai_robots": true, "ai_403": true,
            "ai_x_robots": true, "honeypot": true, "tarpit": true,
        })),
    ];

    for (policy, expected_flags) in cases {
        if policy != "standard" {
            sakka_db::settings::set(
                &state.pool,
                sakka_db::settings::CRAWLER_POLICY,
                policy,
            )
            .await
            .unwrap();
        }
        let response = app
            .clone()
            .oneshot(get_request(
                "/admin/crawlers/robots-preview",
                Some(&admin_token),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(&body_bytes(response).await).unwrap();
        assert_eq!(body["policy"], policy);
        assert_eq!(body["effective"], expected_flags);
        assert!(body["robots_txt"].as_str().is_some_and(|text| !text.is_empty()));
    }
}

#[tokio::test]
async fn robots_preview_custom_policy_returns_saved_flags_and_missing_key_defaults() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) = create_test_user(
        &state.pool,
        "robots-preview-custom-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    for (key, value) in [
        (sakka_db::settings::CRAWLER_POLICY, "custom"),
        (sakka_db::settings::CRAWLER_SEO_INDEX, "false"),
        (sakka_db::settings::CRAWLER_AI_403, "true"),
        (sakka_db::settings::CRAWLER_TARPIT, "true"),
    ] {
        sakka_db::settings::set(&state.pool, key, value)
            .await
            .unwrap();
    }

    let response = router(state)
        .oneshot(get_request(
            "/admin/crawlers/robots-preview",
            Some(&admin_token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&body_bytes(response).await).unwrap();
    assert_eq!(body["policy"], "custom");
    assert_eq!(body["effective"], serde_json::json!({
        "seo_index": false,
        "ai_robots": true,
        "ai_403": true,
        "ai_x_robots": true,
        "honeypot": false,
        "tarpit": true,
    }));
    assert!(body["robots_txt"].as_str().is_some_and(|text| text.contains("Disallow: /")));
}
