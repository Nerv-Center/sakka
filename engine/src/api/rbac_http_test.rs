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
use mamori::rate_limit::TokenBucket;
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

// ── Test helpers ──────────────────────────────────────────────────────────────

/// Argon2 hashes of the global API token [`make_state`] sets and of the
/// password [`create_test_user`] gives every account, computed once per test
/// process instead of once per state or account: Argon2 is slow by design,
/// and every state and account hashes the same two strings.
static TOKEN_HASH: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| auth::hash_password("rbac-test-token").expect("hash"));
static PASSWORD_HASH: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| auth::hash_password("test-password-xyz").expect("hash"));

/// An explicitly assigned operator for executable-theme and instance-code tests.
async fn create_test_operator(pool: &sakka_db::Pool, username: &str) -> (i64, String) {
    let (id, token) = create_test_user(pool, username, sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(pool, id).await.unwrap();
    (id, token)
}

/// Build an `AppState` backed by a fully migrated in-memory SQLite DB.
/// `api_token_hash` is set so the auth middleware enforces authentication
/// (no dev-mode bypass). Rate limits are high enough not to interfere.
///
/// Also writes a minimal `sakka.toml` into `tmp` so that handlers calling
/// `SiteConfig::load` don't fail with a 500 due to a missing config file.
pub(super) async fn make_state(tmp: &std::path::Path) -> Arc<crate::serve::AppState> {
    let pool = sakka_db::test_support::pool().await;
    let firewall_pool = sakka_db::test_support::firewall_pool().await;
    make_state_on(tmp, pool, firewall_pool)
}

/// [`make_state`] over the given databases.
pub(super) fn make_state_on(
    tmp: &std::path::Path,
    pool: sakka_db::Pool,
    firewall_pool: sakka_db::Pool,
) -> Arc<crate::serve::AppState> {
    // Write a minimal sakka.toml so SiteConfig::load doesn't fail.
    std::fs::write(
        tmp.join("sakka.toml"),
        b"title = \"RBAC Test\"\nbase_url = \"http://localhost:8080\"\n",
    )
    .expect("write sakka.toml");
    // Create a content dir so ContentGraph::load doesn't fail on missing dir.
    std::fs::create_dir_all(tmp.join("content")).expect("create content dir");
    Arc::new(state_over(tmp, pool, firewall_pool, TOKEN_HASH.clone()))
}

/// The state [`make_state`] builds, over databases and a project directory
/// that already exist, with `token_hash` as the global API token's hash.
pub(super) fn state_over(
    tmp: &std::path::Path,
    pool: sakka_db::Pool,
    firewall_pool: sakka_db::Pool,
    token_hash: String,
) -> crate::serve::AppState {
    crate::serve::AppState {
        api_token_hash: Some(token_hash),
        // No-refill bucket (burst 50) so a test can drain it and assert 429
        // deterministically.
        preview_rate_limiter: TokenBucket::new(50, 0.0),
        ..crate::serve::test_app_state_over(tmp, pool, firewall_pool)
    }
}

/// Create a user with `role` and return `(user_id, raw_session_token)`.
/// The raw token is used as `sakka_session=<token>` in the Cookie header.
pub(super) async fn create_test_user(
    pool: &sakka_db::Pool,
    username: &str,
    role: sakka_db::users::Role,
) -> (i64, String) {
    let id = sakka_db::users::create(pool, username, &PASSWORD_HASH, role)
        .await
        .expect("create user");
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604_800)
        .await
        .expect("create session");
    (id, token)
}

/// Build a POST request with a JSON body, optionally with a session cookie.
pub(super) fn post_request(
    uri: &str,
    token: Option<&str>,
    body: serde_json::Value,
) -> Request<Body> {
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
    let mut builder = Request::builder().method("GET").uri(uri);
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
    pool: &sakka_db::Pool,
    project_dir: &std::path::Path,
    slug: &str,
    visibility: &str,
) {
    // DB row
    sakka_db::spaces::insert(
        pool,
        &sakka_db::spaces::SpaceRow {
            slug: slug.to_string(),
            name: slug.to_string(),
            description: None,
            theme: None,
            space_type: "blog".to_string(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: visibility.parse().unwrap(),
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
    pool: &sakka_db::Pool,
    user_id: i64,
    space_slug: &str,
    role: &str,
) {
    sakka_db::permissions::set(pool, user_id, space_slug, role)
        .await
        .expect("grant_space_role");
}

/// Build a PUT request with a JSON body, optionally with a session cookie.
pub(super) fn put_request(
    uri: &str,
    token: Option<&str>,
    body: serde_json::Value,
) -> Request<Body> {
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
pub(super) fn patch_request(
    uri: &str,
    token: Option<&str>,
    body: serde_json::Value,
) -> Request<Body> {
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
    pool: &sakka_db::Pool,
    space: &str,
    category: &str,
    slug: &str,
    author_id: i64,
    draft: bool,
    visibility: &str,
) {
    // Ensure the space exists (INSERT OR IGNORE equivalent via spaces::insert).
    let _ = sakka_db::spaces::insert(
        pool,
        &sakka_db::spaces::SpaceRow {
            slug: space.to_string(),
            name: space.to_string(),
            description: None,
            theme: None,
            space_type: "blog".to_string(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: visibility.parse().unwrap(),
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
    .await; // ignore conflict — space may already exist from seed_space()

    // Ensure the category exists.
    let _ = sakka_db::categories::insert(
        pool,
        &sakka_db::categories::CategoryRow {
            space: space.to_string(),
            slug: category.to_string(),
            name: category.to_string(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await; // ignore conflict

    sakka_db::posts::upsert(
        pool,
        &sakka_db::posts::PostRow {
            space: space.to_string(),
            category: category.to_string(),
            slug: slug.to_string(),
            title: slug.to_string(),
            date: "2026-01-01".to_string(),
            summary: None,
            draft,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::parse(visibility)
                .expect("test visibility"),
            publish_at: None,
            content_type: "note".to_string(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".to_string(),
            file_mtime: 0,
            author_id: Some(author_id),
            license: None,
            cover: None,
        },
    )
    .await
    .expect("seed_post");
}

/// Seed both a DB post row AND a minimal `.typ` file on disk so the content
/// graph can find the post. Use this for tests that verify post visibility
/// in `list_lightweight` responses (not just auth-gate status codes).
pub(super) async fn seed_post_with_file(
    pool: &sakka_db::Pool,
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
    author_id: i64,
    draft: bool,
    visibility: &str,
) {
    // DB row (reuse seed_post logic)
    seed_post(pool, space, category, slug, author_id, draft, visibility).await;

    // Filesystem .typ file so ContentGraph::load picks it up.
    // Uses the TOML frontmatter format between --- delimiters.
    let draft_str = if draft { "true" } else { "false" };
    let category_dir = project_dir.join("content").join(space).join(category);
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

mod admin_controls;
mod authorless_posts;
mod build_preview;
mod card_tests;
mod draft_share_revocation;
mod enforce_policy_tests;
mod history_access;
mod invitation_tests;
mod management_lists;
mod media_access;
mod media_route_clash;
mod membership;
mod post_lists;
mod post_writes;
mod section_tests;
mod space_content;
mod space_invitations;
