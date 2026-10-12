use super::*;
use crate::api::auth::AuthUser;
use tempfile::TempDir;

pub(crate) async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::init_in_memory().await.unwrap();
    Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
}

/// Create a .typ file on disk and a matching DB record owned by `user_id`.
pub(crate) fn create_post_on_disk(
    project_dir: &std::path::Path,
    space: &str, category: &str, slug: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        "---\ntitle = \"Test Post\"\ndate = \"2026-01-01\"\n---\n= Test",
    ).unwrap();
}

pub(crate) async fn create_post_in_db(pool: &sakka_db::Pool, space: &str, category: &str, slug: &str, user_id: i64) {
    sakka_db::posts::upsert(pool, &sakka_db::posts::PostRow {
        space: space.into(), category: category.into(), slug: slug.into(),
        title: "Test Post".into(), date: "2026-01-01".into(),
        summary: None, draft: false, sticky: false,
        visibility: "public".into(), publish_at: None,
        content_type: "post".into(), parent_category: None, parent_slug: None,
        tags: "[]".into(), file_mtime: 0,
        author_id: Some(user_id), license: None, cover: None,
    }).await.unwrap();
}

/// Prove that `update` does NOT enforce space write permissions.
///
/// An author restricted to space "allowed" calls the update handler
/// on their own post in space "restricted". The handler should return
/// 403 Forbidden but instead proceeds past the auth check (it fails
/// later on rebuild, not on authorization).
#[tokio::test]
async fn update_bypasses_space_write_permission() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author1", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    // Restrict user to "allowed" space only
    sakka_db::permissions::set(&state.pool, user_id, "allowed", "author").await.unwrap();

    // Create the post on disk + DB, owned by this user
    create_post_on_disk(tmp.path(), "restricted", "general", "my-post");
    create_post_in_db(&state.pool, "restricted", "general", "my-post", user_id).await;

    let user = AuthUser { id: user_id, username: "author1".into(), role: "author".into() };

    // Call the actual update handler
    let result = update(
        State(state),
        Extension(user),
        Path(("restricted".into(), "general".into(), "my-post".into())),
        Json(UpdatePost {
            title: Some("Hacked Title".into()),
            slug: None, tags: None, summary: None, draft: None,
            body: None, note: None, date: None, publish_at: None,
            visibility: None, sticky: None, parent_category: None, parent_slug: None,
            license: None, cover: None,
        }),
    ).await;

    #[allow(clippy::err_expect)] // Ok type doesn't impl Debug
    let err = result.err().expect("should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
        "update must return 403 for restricted space, got {}", err.0);
}

/// Prove that `move_post` does NOT enforce space write permissions
/// on the target space.
///
/// An author moves their own post from "allowed" to "restricted".
/// The handler should return 403 for the target space but doesn't.
#[tokio::test]
async fn move_post_bypasses_target_space_write_permission() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author2", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "allowed", "author").await.unwrap();

    // Post in "allowed" (source) — user has permission here
    create_post_on_disk(tmp.path(), "allowed", "general", "moveme");
    create_post_in_db(&state.pool, "allowed", "general", "moveme", user_id).await;

    // Target space "restricted" exists on disk but user has no permission
    let target_dir = tmp.path().join("content").join("restricted").join("general");
    std::fs::create_dir_all(&target_dir).unwrap();

    let user = AuthUser { id: user_id, username: "author2".into(), role: "author".into() };

    let result = move_post(
        State(state),
        Extension(user),
        Path(("allowed".into(), "general".into(), "moveme".into())),
        Json(MovePost {
            target_space: "restricted".into(),
            target_category: "general".into(),
        }),
    ).await;

    #[allow(clippy::err_expect)] // Ok type doesn't impl Debug
    let err = result.err().expect("should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
        "move_post must return 403 for restricted target space, got {}", err.0);
}

/// Prove that `delete` does NOT enforce space write permissions.
///
/// An author deletes their own post in a space they're denied
/// access to. Handler should return 403 but doesn't.
#[tokio::test]
async fn delete_bypasses_space_write_permission() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author3", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "allowed", "author").await.unwrap();

    create_post_on_disk(tmp.path(), "restricted", "general", "doomed");
    create_post_in_db(&state.pool, "restricted", "general", "doomed", user_id).await;

    // Create .trash dir (delete handler moves files there)
    std::fs::create_dir_all(tmp.path().join(".trash")).unwrap();

    let user = AuthUser { id: user_id, username: "author3".into(), role: "author".into() };

    let result = delete(
        State(state),
        Extension(user),
        Path(("restricted".into(), "general".into(), "doomed".into())),
    ).await;

    #[allow(clippy::err_expect)] // Ok type doesn't impl Debug
    let err = result.err().expect("should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
        "delete must return 403 for restricted space, got {}", err.0);
}

// -----------------------------------------------------------------------
// Per-post access control integration tests
// -----------------------------------------------------------------------

/// Insert a space row into the DB so that `require_space_read` can resolve it.
/// Tests that call `get_one` on a space MUST call this first (or `create_private_space_in_db`).
pub(crate) async fn create_public_space_in_db(pool: &sakka_db::Pool, slug: &str) {
    let _ = sakka_db::spaces::insert(pool, &sakka_db::spaces::SpaceRow {
        slug: slug.into(), name: slug.into(), description: None, theme: None,
        space_type: "blog".into(), layout: None, sections_json: None,
        cover: None, cover_remix_id: None,
        visibility: "public".into(), default_visibility: None,
        default_license: None, sort_order: 0, backend_name: None, git_remote: None,
        cover_video: None, card_label: None, accent_color: None,
        card_source: None, card_animation: None,
    }).await;
}

/// FIX A regression: post-create must read the DEFAULT post visibility from
/// the authoritative DB `spaces` row, not the hand-authored `_space.toml`.
///
/// The DB row says default_visibility='unlisted' and NO `_space.toml` exists.
/// A create with no explicit visibility must default to 'unlisted'.
/// (Before the fix, the absent TOML fell back to 'public'.)
#[tokio::test]
async fn create_uses_db_default_visibility_not_space_toml() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_vis",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "blog", "author").await.unwrap();

    // Space row with an 'unlisted' default — and deliberately no _space.toml.
    let _ = sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
        slug: "blog".into(), name: "Blog".into(), description: None, theme: None,
        space_type: "blog".into(), layout: None, sections_json: None,
        cover: None, cover_remix_id: None,
        visibility: "public".into(), default_visibility: Some("unlisted".into()),
        default_license: None, sort_order: 0, backend_name: None, git_remote: None,
        cover_video: None, card_label: None, accent_color: None,
        card_source: None, card_animation: None,
    }).await;

    // The category directory must exist (create() checks cat_dir.exists()).
    std::fs::create_dir_all(
        tmp.path().join("content").join("blog").join("general"),
    ).unwrap();

    // AuthUser.role is the system-level role ("user"/"admin"), not the
    // space-level role. require_content_creator accepts "user" | "admin".
    let user = AuthUser { id: user_id, username: "author_vis".into(), role: "user".into() };

    let result = create(
        State(state.clone()),
        Extension(user),
        Path(("blog".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: None, tags: None, summary: None, draft: Some(true),
            body: "= Hi".into(), publish_at: None,
            visibility: None,    // no explicit visibility → inherit the space default
            sticky: None, parent_category: None, parent_slug: None,
            license: None, cover: None,
        }),
    ).await;

    let info = result.expect("create should succeed").0;
    assert_eq!(
        info.visibility, "unlisted",
        "new post must inherit the DB space default_visibility, got '{}'", info.visibility,
    );
}

/// FIX A regression (instance cascade): when the space has NO default_visibility
/// but the instance setting `site.default_visibility` is set, the post should
/// inherit the instance default.
#[tokio::test]
async fn create_falls_back_to_instance_default_visibility() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_vis2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "blog", "author").await.unwrap();

    // Space row with NO default_visibility — instance default should win.
    let _ = sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
        slug: "blog".into(), name: "Blog".into(), description: None, theme: None,
        space_type: "blog".into(), layout: None, sections_json: None,
        cover: None, cover_remix_id: None,
        visibility: "public".into(), default_visibility: None,
        default_license: None, sort_order: 0, backend_name: None, git_remote: None,
        cover_video: None, card_label: None, accent_color: None,
        card_source: None, card_animation: None,
    }).await;

    // Set the instance default visibility to "unlisted".
    sakka_db::settings::set(
        &state.pool, sakka_db::settings::SITE_DEFAULT_VISIBILITY, "unlisted",
    ).await.unwrap();

    std::fs::create_dir_all(
        tmp.path().join("content").join("blog").join("general"),
    ).unwrap();

    let user = AuthUser { id: user_id, username: "author_vis2".into(), role: "user".into() };

    let result = create(
        State(state.clone()),
        Extension(user),
        Path(("blog".into(), "general".into())),
        Json(CreatePost {
            title: "Hello2".into(),
            slug: None, tags: None, summary: None, draft: Some(true),
            body: "= Hi2".into(), publish_at: None,
            visibility: None,    // no explicit visibility → inherit instance default
            sticky: None, parent_category: None, parent_slug: None,
            license: None, cover: None,
        }),
    ).await;

    let info = result.expect("create should succeed").0;
    assert_eq!(
        info.visibility, "unlisted",
        "new post must inherit the instance default_visibility when space has none, got '{}'",
        info.visibility,
    );
}

/// Insert a DB record for a post without an author (no FK constraint).
async fn create_post_in_db_no_author(
    pool: &sakka_db::Pool, space: &str, category: &str, slug: &str,
) {
    sakka_db::posts::upsert(pool, &sakka_db::posts::PostRow {
        space: space.into(), category: category.into(), slug: slug.into(),
        title: "Test Post".into(), date: "2026-01-01".into(),
        summary: None, draft: false, sticky: false,
        visibility: "private".into(), publish_at: None,
        content_type: "post".into(), parent_category: None, parent_slug: None,
        tags: "[]".into(), file_mtime: 0,
        author_id: None, license: None, cover: None,
    }).await.unwrap();
}

fn create_private_post_on_disk(
    project_dir: &std::path::Path,
    space: &str, category: &str, slug: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        "---\ntitle = \"Private Post\"\ndate = \"2026-01-01\"\nvisibility = \"private\"\n---\n= Secret Content",
    ).unwrap();
}

#[tokio::test]
async fn public_post_serves_without_auth() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_post_on_disk(tmp.path(), "blog", "general", "hello");

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "hello".into())),
        HeaderMap::new(),
        Query(PostAccessQuery { token: None }),
    ).await;

    assert!(result.is_ok(), "public post should serve without auth");
    assert_eq!(result.unwrap().info.slug, "hello");
}

#[tokio::test]
async fn private_post_denied_without_auth() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        Query(PostAccessQuery { token: None }),
    ).await;

    // Published private post (`visibility=private`, `draft=false`) with no auth/token → 403.
    // The 404-masking rule applies to private *spaces* (don't reveal space exists);
    // for published private posts within accessible spaces, 403 is correct (post exists,
    // caller needs access). Draft posts return 404 (don't reveal the draft's existence).
    #[allow(clippy::err_expect)]
    let err = result.err().expect("private post without auth should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
}

/// Regression: admin must NOT bypass draft/private-post access.
/// Per the locked RBAC model: "even system admins cannot see other users' drafts."
/// The old `check_private_access` function had an admin/editor bypass that violated
/// this rule. This test verifies the bypass is gone.
#[tokio::test]
async fn admin_must_not_bypass_private_post_without_authorship() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    // Create admin user (NOT the post author — no author_id in DB for this post)
    let user_id = sakka_db::users::create(
        &state.pool, "admin1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    // Seed post on disk (visibility=private) but with no author_id in DB
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    // Set up session
    let raw_token = "test-admin-session-token";
    let token_hash = auth::sha256_hex(raw_token);
    state.session_cache.insert(
        token_hash,
        AuthUser { id: user_id, username: "admin1".into(), role: "admin".into() },
    ).await;

    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        headers,
        Query(PostAccessQuery { token: None }),
    ).await;

    // Admin is not the author and has no bitfield grant → access denied (403).
    // The key invariant: admin role alone does NOT grant access to other users' private posts.
    // (The old check_private_access had a bypass here; this confirms it is gone.)
    // Note: for published private posts (draft=false), we return 403 not 404 — the post
    // exists in a public space, the caller just lacks the explicit access grant.
    let err = result.err().expect(
        "admin must NOT bypass private-post check when not the author (locked RBAC model)"
    );
    assert_eq!(
        err.0, axum::http::StatusCode::FORBIDDEN,
        "Expected 403 for admin without bitfield grant on private post, got {}",
        err.0
    );
}

#[tokio::test]
async fn bitfield_grant_allows_private_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");

    // Create DB record for the post (needed for bit_index)
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    // Create viewer user (author role, no admin bypass)
    let user_id = sakka_db::users::create(
        &state.pool, "viewer1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    // Assign bit_index to post and grant user access
    let bit_idx = sakka_db::post_access::ensure_bit_index(
        &state.pool, "blog", "general", "secret",
    ).await.unwrap();
    sakka_db::post_access::grant(&state.pool, user_id, bit_idx).await.unwrap();

    // Set up session in cache
    let raw_token = "test-viewer-session-token";
    let token_hash = auth::sha256_hex(raw_token);
    state.session_cache.insert(
        token_hash,
        AuthUser { id: user_id, username: "viewer1".into(), role: "author".into() },
    ).await;

    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        headers,
        Query(PostAccessQuery { token: None }),
    ).await;

    assert!(result.is_ok(), "bitfield grant should allow private post access");
}

#[tokio::test]
async fn bitfield_revoke_denies_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    let user_id = sakka_db::users::create(
        &state.pool, "viewer2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    // Grant then revoke
    let bit_idx = sakka_db::post_access::ensure_bit_index(
        &state.pool, "blog", "general", "secret",
    ).await.unwrap();
    sakka_db::post_access::grant(&state.pool, user_id, bit_idx).await.unwrap();
    sakka_db::post_access::revoke(&state.pool, user_id, bit_idx).await.unwrap();

    // Set up session
    let raw_token = "test-viewer2-session-token";
    let token_hash = auth::sha256_hex(raw_token);
    state.session_cache.insert(
        token_hash,
        AuthUser { id: user_id, username: "viewer2".into(), role: "author".into() },
    ).await;

    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        headers,
        Query(PostAccessQuery { token: None }),
    ).await;

    #[allow(clippy::err_expect)]
    let err = result.err().expect("revoked bitfield should deny access");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn share_token_allows_private_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    // Ensure a share nonce exists
    let nonce = sakka_db::post_access::ensure_share_nonce(
        &state.pool, "blog", "general", "secret",
    ).await.unwrap();

    // api_token_hash is None, so the secret falls back to default
    let secret = b"test-share-secret";
    let post_path = "blog/general/secret";
    // Far-future expiry
    let expires_at = u64::MAX;
    let token = sakka_auth::share_token::create_share_token(
        secret, post_path, &nonce, expires_at,
    );

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        Query(PostAccessQuery { token: Some(token) }),
    ).await;

    assert!(result.is_ok(), "valid share token should allow private post access");
}

#[tokio::test]
async fn expired_share_token_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    let nonce = sakka_db::post_access::ensure_share_nonce(
        &state.pool, "blog", "general", "secret",
    ).await.unwrap();

    let secret = b"test-share-secret";
    let post_path = "blog/general/secret";
    // Already expired (Unix epoch)
    let token = sakka_auth::share_token::create_share_token(
        secret, post_path, &nonce, 0,
    );

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        Query(PostAccessQuery { token: Some(token) }),
    ).await;

    #[allow(clippy::err_expect)]
    let err = result.err().expect("expired share token should be denied");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rotated_nonce_revokes_share_token() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    // Create a token with the original nonce
    let nonce = sakka_db::post_access::ensure_share_nonce(
        &state.pool, "blog", "general", "secret",
    ).await.unwrap();

    let secret = b"test-share-secret";
    let post_path = "blog/general/secret";
    let token = sakka_auth::share_token::create_share_token(
        secret, post_path, &nonce, u64::MAX,
    );

    // Rotate the nonce (invalidates the token)
    sakka_db::post_access::rotate_share_nonce(
        &state.pool, "blog", "general", "secret",
    ).await.unwrap();

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        Query(PostAccessQuery { token: Some(token) }),
    ).await;

    #[allow(clippy::err_expect)]
    let err = result.err().expect("rotated nonce should revoke share token");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
}

// -----------------------------------------------------------------------
// Backlinks endpoint integration tests
// -----------------------------------------------------------------------

/// Write a minimal `sakka.toml` so `SiteConfig::load` succeeds.
fn create_minimal_site_config(project_dir: &std::path::Path) {
    std::fs::write(
        project_dir.join("sakka.toml"),
        "title = \"Test Site\"\nbase_url = \"http://localhost\"\n",
    ).unwrap();
}

/// Insert a space row into the DB with the given visibility.
/// Required so `require_space_read` can resolve the space.
async fn create_space_in_db(
    pool:       &sakka_db::Pool,
    slug:       &str,
    visibility: &str,
) {
    sakka_db::spaces::insert(pool, &sakka_db::spaces::SpaceRow {
        slug:              slug.into(),
        name:              slug.into(),
        description:       None,
        theme:             None,
        space_type:        "notes".into(),
        layout:            None,
        sections_json:     None,
        cover:             None,
        cover_remix_id:    None,
        visibility:        visibility.into(),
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
    }).await.unwrap();
}

/// Insert a `space_permissions` row so a user has access to a private space.
async fn grant_space_role(
    pool:       &sakka_db::Pool,
    user_id:    i64,
    space_slug: &str,
    role:       &str,
) {
    sakka_db::permissions::set(pool, user_id, space_slug, role).await.unwrap();
}

/// Write a .typ file with a custom body (for wikilink testing).
fn create_note_on_disk(
    project_dir: &std::path::Path,
    space: &str, category: &str, slug: &str, title: &str, body: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\n---\n{body}"),
    ).unwrap();
}

/// GET /spaces/:space/posts/:slug/backlinks with three notes: A, B→A, C→A+B.
/// Verifies that B and C appear as backlinks of A, with correct snippets,
/// sorted by slug, and that querying a non-existent post returns 404.
#[tokio::test]
async fn backlinks_returns_correct_results() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Note A — the target
    create_note_on_disk(
        tmp.path(), "notes", "general", "a",
        "Note A",
        "This is note A, the target note.",
    );
    // Note B — links to A with plain wikilink
    create_note_on_disk(
        tmp.path(), "notes", "general", "b",
        "Note B",
        "B refers to [[a]] in this line.",
    );
    // Note C — links to A with display text AND to B
    create_note_on_disk(
        tmp.path(), "notes", "general", "c",
        "Note C",
        "C links to [[a|see A]] and also to [[b]].",
    );

    // Query backlinks for A
    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let result = list_backlinks(
        State(state.clone()),
        Extension(auth),
        Path(("notes".into(), "a".into())),
    ).await;
    let Json(backlinks) = result.expect("should succeed");

    // Expect B and C (sorted by slug: b, c)
    assert_eq!(backlinks.len(), 2, "A should have 2 backlinks: {:?}",
        backlinks.iter().map(|b| &b.slug).collect::<Vec<_>>());
    assert_eq!(backlinks[0].slug, "b");
    assert_eq!(backlinks[1].slug, "c");

    // B's snippet should contain the wikilink reference
    let b_snippet = backlinks[0].context_snippet.as_deref().unwrap_or("");
    assert!(
        b_snippet.contains("[[a]]"),
        "B's snippet should contain [[a]]: {b_snippet}"
    );

    // C's snippet should contain the wikilink reference (with display text)
    let c_snippet = backlinks[1].context_snippet.as_deref().unwrap_or("");
    assert!(
        c_snippet.contains("[[a|see A]]"),
        "C's snippet should contain [[a|see A]]: {c_snippet}"
    );

    // Verify category_slug is populated
    assert_eq!(backlinks[0].category_slug, "general");
    assert_eq!(backlinks[1].category_slug, "general");
}

/// Querying backlinks for a post that doesn't exist returns 404.
#[tokio::test]
async fn backlinks_404_for_nonexistent_post() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Create the space + another post so the graph loads, but don't
    // create the "ghost" post.
    create_note_on_disk(
        tmp.path(), "notes", "general", "other",
        "Other", "Some content here.",
    );

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let result = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "ghost".into())),
    ).await;

    let err = result.err().expect("should return an error for missing post");
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

/// Listing a category that doesn't exist returns an empty list, not 404 —
/// optional features (e.g. note `_templates`) probe categories that may not
/// exist; that should be a clean empty result, not a console-noisy 404.
#[tokio::test]
async fn list_returns_empty_for_nonexistent_category() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    let result = list(
        State(state),
        Path(("notes".into(), "_templates".into())),
        HeaderMap::new(),
    ).await;

    let Json(posts) = result.expect("nonexistent category should be 200 []");
    assert!(posts.is_empty(), "nonexistent category should yield no posts");
}

/// Verify backlinks ordering is stable (sorted by slug ascending).
#[tokio::test]
async fn backlinks_ordering_is_stable() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_on_disk(tmp.path(), "notes", "general", "target",
        "Target", "The target note.");
    // Create backlinks with slugs out of alphabetical order as directories
    create_note_on_disk(tmp.path(), "notes", "general", "zzz-last",
        "ZZZ Last", "Links to [[target]].");
    create_note_on_disk(tmp.path(), "notes", "general", "aaa-first",
        "AAA First", "Also links to [[target]].");
    create_note_on_disk(tmp.path(), "notes", "general", "mmm-mid",
        "MMM Mid", "Middle reference to [[target]].");

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "target".into())),
    ).await.expect("should succeed");

    assert_eq!(backlinks.len(), 3);
    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert_eq!(slugs, vec!["aaa-first", "mmm-mid", "zzz-last"],
        "backlinks must be sorted by slug ascending: {:?}", slugs);
}

// -----------------------------------------------------------------------
// list_lightweight endpoint integration tests
// -----------------------------------------------------------------------

/// Create a .typ file on disk with a specific date for ordering tests.
fn create_note_with_date(
    project_dir: &std::path::Path,
    space: &str, category: &str, slug: &str, title: &str, date: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"{date}\"\ncontent_type = \"note\"\n---\nBody of {title}."),
    ).unwrap();
}

/// Basic listing: 3 posts in a space → all 3 returned with correct fields,
/// ordered by updated_at DESC (which for fresh files is fs mtime; for this
/// test we write files sequentially and accept any valid ordering of fields).
#[tokio::test]
async fn list_lightweight_returns_all_posts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_with_date(tmp.path(), "notes", "general", "alpha",  "Alpha Note",  "2026-01-01");
    create_note_with_date(tmp.path(), "notes", "general", "beta",   "Beta Note",   "2026-02-01");
    create_note_with_date(tmp.path(), "notes", "general", "gamma",  "Gamma Note",  "2026-03-01");

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("should succeed");

    assert_eq!(posts.len(), 3, "should return all 3 posts, got: {:?}",
        posts.iter().map(|p| &p.slug).collect::<Vec<_>>());

    // Every entry must have the required fields populated.
    for p in &posts {
        assert!(!p.slug.is_empty(), "slug must not be empty");
        assert!(!p.title.is_empty(), "title must not be empty");
        assert!(!p.category_slug.is_empty(), "category_slug must not be empty");
        assert!(p.updated_at > 0, "updated_at must be a positive epoch value");
    }

    // category_slug must equal "general" for all entries.
    assert!(posts.iter().all(|p| p.category_slug == "general"),
        "all posts are in category 'general'");

    // Must be sorted by updated_at DESC.
    let timestamps: Vec<i64> = posts.iter().map(|p| p.updated_at).collect();
    for i in 0..timestamps.len() - 1 {
        assert!(
            timestamps[i] >= timestamps[i + 1],
            "posts must be ordered updated_at DESC: {:?}", timestamps
        );
    }
}

/// Limit is honoured: create 4 posts, request limit=2 → 2 most-recent returned.
#[tokio::test]
async fn list_lightweight_limit_honoured() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Write files with small sleeps between them so mtime differs and the
    // ordering is deterministic even on fast filesystems.  Fallback: if the
    // fs has 1-second mtime granularity the dates differ, which is fine.
    create_note_with_date(tmp.path(), "notes", "gen", "p1", "Post 1", "2026-01-01");
    create_note_with_date(tmp.path(), "notes", "gen", "p2", "Post 2", "2026-02-01");
    create_note_with_date(tmp.path(), "notes", "gen", "p3", "Post 3", "2026-03-01");
    create_note_with_date(tmp.path(), "notes", "gen", "p4", "Post 4", "2026-04-01");

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: Some(2) }),
    ).await.expect("should succeed");

    assert_eq!(posts.len(), 2,
        "limit=2 should return exactly 2 posts, got {}", posts.len());
}

/// Limit clamping: a limit larger than LIST_LIGHT_MAX is silently clamped.
/// With fewer than 500 posts the cap doesn't truncate the actual results,
/// but we verify the handler doesn't reject the request.
#[tokio::test]
async fn list_lightweight_limit_clamped() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // 3 posts — well below the 500-entry cap.
    create_note_with_date(tmp.path(), "notes", "gen", "x1", "X1", "2026-01-10");
    create_note_with_date(tmp.path(), "notes", "gen", "x2", "X2", "2026-01-20");
    create_note_with_date(tmp.path(), "notes", "gen", "x3", "X3", "2026-01-30");

    // Request limit=10000 — must be clamped to 500 without error.
    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let result = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: Some(10_000) }),
    ).await;
    let Json(posts) = result.expect("oversized limit should not return an error");

    // We only have 3 posts, so all 3 are returned (below the 500 cap).
    assert!(posts.len() <= LIST_LIGHT_MAX,
        "response must not exceed LIST_LIGHT_MAX={LIST_LIGHT_MAX}");
    assert_eq!(posts.len(), 3,
        "all 3 posts should be returned when count < cap");
}

/// A request for a space that doesn't exist returns 404.
#[tokio::test]
async fn list_lightweight_404_for_unknown_space() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let result = list_lightweight(
        State(state),
        Extension(auth),
        Path("nonexistent-space".into()),
        Query(ListLightParams { limit: None }),
    ).await;

    let err = result.err().expect("unknown space should return an error");
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

// -----------------------------------------------------------------------
// Security: auth required + draft/private filtering
// -----------------------------------------------------------------------

/// Helper: write a .typ file with `draft = true` in the frontmatter.
fn create_draft_note_on_disk(
    project_dir: &std::path::Path,
    space: &str, category: &str, slug: &str, title: &str, body: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\n{body}"),
    ).unwrap();
}

/// Helper: write a .typ file with `visibility = "private"`.
fn create_private_note_on_disk(
    project_dir: &std::path::Path,
    space: &str, category: &str, slug: &str, title: &str, body: &str,
) {
    let dir = project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\nvisibility = \"private\"\n---\n{body}"),
    ).unwrap();
}

/// A draft note linking to a published note must NOT appear in backlinks.
///
/// This prevents leaking the existence/title/snippet of an unpublished note
/// to callers who query the target's backlinks.
#[tokio::test]
async fn list_backlinks_omits_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    // Published target note
    create_note_on_disk(tmp.path(), "notes", "general", "target",
        "Target Note", "The target.");
    // Draft note that links to the target — must be filtered from backlinks
    create_draft_note_on_disk(tmp.path(), "notes", "general", "draft-linker",
        "Draft Linker", "Draft links to [[target]] here.");
    // Published note that also links — should appear normally
    create_note_on_disk(tmp.path(), "notes", "general", "pub-linker",
        "Published Linker", "Also links to [[target]].");

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "target".into())),
    ).await.expect("should succeed");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(
        !slugs.contains(&"draft-linker"),
        "draft note must not appear in backlinks, got: {slugs:?}"
    );
    assert!(
        slugs.contains(&"pub-linker"),
        "published linker must appear in backlinks, got: {slugs:?}"
    );
    assert_eq!(backlinks.len(), 1,
        "only 1 published backlink expected, got {}: {slugs:?}", backlinks.len());
}

/// Private notes must not appear in backlinks or the light listing.
///
/// A private note linking to a published note must be excluded from
/// the backlinks response, same as drafts.
#[tokio::test]
async fn list_backlinks_omits_private() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_on_disk(tmp.path(), "notes", "general", "target2",
        "Target 2", "Another target note.");
    create_private_note_on_disk(tmp.path(), "notes", "general", "priv-linker",
        "Private Linker", "Private note links to [[target2]].");

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(auth),
        Path(("notes".into(), "target2".into())),
    ).await.expect("should succeed");

    assert!(
        backlinks.is_empty(),
        "private linker must not appear in backlinks, got: {:?}",
        backlinks.iter().map(|b| &b.slug).collect::<Vec<_>>()
    );
}

/// list_lightweight must not return draft posts.
///
/// Space with 2 published notes + 1 draft → only 2 returned.
#[tokio::test]
async fn list_lightweight_omits_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "notes", "public").await;

    create_note_with_date(tmp.path(), "notes", "general", "pub1", "Published 1", "2026-01-01");
    create_note_with_date(tmp.path(), "notes", "general", "pub2", "Published 2", "2026-02-01");
    // Draft note — must not appear in response
    create_draft_note_on_disk(tmp.path(), "notes", "general", "draft-note",
        "Draft Note", "This is a draft.");

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("notes".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert_eq!(posts.len(), 2,
        "only 2 published posts expected, draft must be filtered, got {}: {slugs:?}",
        posts.len());
    assert!(!slugs.contains(&"draft-note"),
        "draft-note must not appear in light listing: {slugs:?}");
}

/// Wire-format regression: the lightweight list MUST emit `parent_category`
/// and `parent_slug` from frontmatter so the frontend wiki hierarchy
/// (`useSpaceNotesCache` → `useWikiHierarchy`) can derive the tree.
/// Closes the silent-drift gap where the TS PostLight type had the fields
/// but the engine still emitted the old shape.
///
/// The handler sources these fields from `content_data.frontmatter` (disk),
/// not from the DB row, so the test writes real .typ files with the
/// frontmatter keys present.
#[tokio::test]
async fn list_lightweight_emits_parent_fields() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "docs", "public").await;

    // Parent: top-level page (no parent_* in frontmatter).
    let parent_dir = tmp.path().join("content").join("docs").join("reference");
    std::fs::create_dir_all(&parent_dir).unwrap();
    std::fs::write(
        parent_dir.join("api.typ"),
        "---\ntitle = \"API\"\ndate = \"2026-01-01\"\n---\n= API",
    ).unwrap();

    // Child: lives in a different category, points back at the parent.
    let child_dir = tmp.path().join("content").join("docs").join("guides");
    std::fs::create_dir_all(&child_dir).unwrap();
    std::fs::write(
        child_dir.join("sessions.typ"),
        "---\ntitle = \"Sessions\"\ndate = \"2026-02-01\"\n\
         parent_category = \"reference\"\nparent_slug = \"api\"\n\
         ---\n= Sessions",
    ).unwrap();

    // Mirror the DB rows so the rebuild path is happy (the handler doesn't
    // read these for parent fields, but other code paths inspect DB rows).
    seed_post_with_parent(&state.pool, "docs", "reference", "api", None, None).await;
    seed_post_with_parent(&state.pool, "docs", "guides", "sessions",
        Some("reference"), Some("api")).await;

    let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(auth),
        Path("docs".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("list should succeed");

    let parent = posts.iter().find(|p| p.slug == "api")
        .expect("parent post 'api' must be in response");
    let child  = posts.iter().find(|p| p.slug == "sessions")
        .expect("child post 'sessions' must be in response");

    // Child carries its frontmatter parent pointers verbatim.
    assert_eq!(child.parent_category.as_deref(), Some("reference"),
        "child.parent_category must round-trip from frontmatter");
    assert_eq!(child.parent_slug.as_deref(), Some("api"),
        "child.parent_slug must round-trip from frontmatter");

    // Top-level parent reports both fields as None.
    assert_eq!(parent.parent_category, None,
        "top-level parent must have parent_category = None");
    assert_eq!(parent.parent_slug, None,
        "top-level parent must have parent_slug = None");
}

// -----------------------------------------------------------------------
// RBAC enforcement tests — list_lightweight
// Pattern-setting tests for the locked RBAC model (2026-05-21).
// -----------------------------------------------------------------------

/// Helper: write a .typ file with draft=true, owned by user_id in DB.
async fn create_draft_with_author(
    state:    &Arc<AppState>,
    space:    &str, category: &str, slug: &str, title: &str,
    user_id:  i64,
) {
    let dir = state.project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nBody."),
    ).unwrap();
    sakka_db::posts::upsert(&state.pool, &sakka_db::posts::PostRow {
        space: space.into(), category: category.into(), slug: slug.into(),
        title: title.into(), date: "2026-01-01".into(),
        summary: None, draft: true, sticky: false,
        visibility: "private".into(), publish_at: None,
        content_type: "note".into(), parent_category: None, parent_slug: None,
        tags: "[]".into(), file_mtime: 0,
        author_id: Some(user_id), license: None, cover: None,
    }).await.unwrap();
}

/// Helper: write a published .typ file, owned by user_id in DB.
async fn create_published_with_author(
    state:   &Arc<AppState>,
    space:   &str, category: &str, slug: &str, title: &str,
    user_id: i64,
) {
    let dir = state.project_dir.join("content").join(space).join(category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{slug}.typ")),
        format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\n---\nBody."),
    ).unwrap();
    sakka_db::posts::upsert(&state.pool, &sakka_db::posts::PostRow {
        space: space.into(), category: category.into(), slug: slug.into(),
        title: title.into(), date: "2026-01-01".into(),
        summary: None, draft: false, sticky: false,
        visibility: "public".into(), publish_at: None,
        content_type: "note".into(), parent_category: None, parent_slug: None,
        tags: "[]".into(), file_mtime: 0,
        author_id: Some(user_id), license: None, cover: None,
    }).await.unwrap();
}

/// Helper: create a user in the DB.
async fn make_user(pool: &sakka_db::Pool, username: &str) -> i64 {
    sakka_db::users::create(
        pool, username,
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap()
}

/// rbac_light_1: Any authenticated user on a public space → succeeds,
/// returns only non-draft posts.
#[tokio::test]
async fn rbac_light_public_space_returns_published_only() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "pub-space", "public").await;

    let author_id = make_user(&state.pool, "author").await;
    create_published_with_author(&state, "pub-space", "general", "pub-post", "Published", author_id).await;
    create_draft_with_author(&state, "pub-space", "general", "my-draft", "Draft", author_id).await;

    // A different user (no space role) queries the public space.
    let other_id = make_user(&state.pool, "other").await;
    let user = AuthUser { id: other_id, username: "other".into(), role: "author".into() };
    let Json(posts) = list_lightweight(
        State(state.clone()),
        Extension(user),
        Path("pub-space".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("public space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(slugs.contains(&"pub-post"), "published post must appear: {slugs:?}");
    assert!(!slugs.contains(&"my-draft"),
        "other user must not see author's draft: {slugs:?}");
}

/// rbac_light_3: User with `reader` role on a private space → succeeds,
/// sees published posts but NOT other users' drafts.
#[tokio::test]
async fn rbac_light_private_space_reader_sees_published_not_others_drafts() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "gated", "private").await;

    let author_id = make_user(&state.pool, "the-author").await;
    let reader_id = make_user(&state.pool, "reader-user").await;
    grant_space_role(&state.pool, reader_id, "gated", "reader").await;

    create_published_with_author(&state, "gated", "notes", "pub-gated", "Published", author_id).await;
    create_draft_with_author(&state, "gated", "notes", "draft-gated", "Secret Draft", author_id).await;

    let user = AuthUser { id: reader_id, username: "reader-user".into(), role: "author".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("gated".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("reader in private space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(slugs.contains(&"pub-gated"), "published post must appear: {slugs:?}");
    assert!(!slugs.contains(&"draft-gated"),
        "reader must not see author's draft: {slugs:?}");
}

/// rbac_light_4: Author of a draft sees their own draft.
#[tokio::test]
async fn rbac_light_author_sees_own_draft() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "my-space", "public").await;

    let author_id = make_user(&state.pool, "the-writer").await;
    create_draft_with_author(&state, "my-space", "gen", "own-draft", "My Draft", author_id).await;

    let user = AuthUser { id: author_id, username: "the-writer".into(), role: "author".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("my-space".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("author should see own drafts");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(slugs.contains(&"own-draft"),
        "author must see their own draft: {slugs:?}");
}

/// rbac_light_5: Another user (editor role in space) must NOT see
/// an unshared draft even with editor per-space role.
#[tokio::test]
async fn rbac_light_editor_cannot_see_other_users_unshared_draft() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "collab", "private").await;

    let author_id = make_user(&state.pool, "author-x").await;
    let editor_id = make_user(&state.pool, "editor-y").await;
    grant_space_role(&state.pool, author_id, "collab", "author").await;
    grant_space_role(&state.pool, editor_id, "collab", "editor").await;

    create_draft_with_author(&state, "collab", "notes", "secret-draft", "Secret", author_id).await;

    let user = AuthUser { id: editor_id, username: "editor-y".into(), role: "author".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("collab".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("editor in private space should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(!slugs.contains(&"secret-draft"),
        "editor must NOT see another user's unshared draft: {slugs:?}");
}

/// rbac_light_6: User with whom a draft is shared → sees that draft.
#[tokio::test]
async fn rbac_light_shared_draft_visible_to_shared_user() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "share-space", "public").await;

    let author_id = make_user(&state.pool, "sharer").await;
    let friend_id = make_user(&state.pool, "friend").await;

    create_draft_with_author(&state, "share-space", "notes", "shared-draft", "Shared Draft", author_id).await;

    // Share the draft with the friend.
    sakka_db::post_shares::add(&state.pool, "share-space", "notes", "shared-draft", friend_id)
        .await.unwrap();

    let user = AuthUser { id: friend_id, username: "friend".into(), role: "author".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(user),
        Path("share-space".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("shared user should succeed");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(slugs.contains(&"shared-draft"),
        "user with explicit share must see the draft: {slugs:?}");
}

/// rbac_light_8: System admin WITH reader per-space role → succeeds,
/// but sees only their own drafts (NOT other users' drafts).
#[tokio::test]
async fn rbac_light_system_admin_with_space_role_sees_own_drafts_not_others() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "admin-space", "private").await;

    let author_id = make_user(&state.pool, "regular-author").await;
    let admin_id = make_user(&state.pool, "admin-with-role").await;
    grant_space_role(&state.pool, admin_id, "admin-space", "reader").await;

    create_draft_with_author(&state, "admin-space", "notes", "other-draft", "Other Draft", author_id).await;

    let admin = AuthUser { id: admin_id, username: "admin-with-role".into(), role: "admin".into() };
    let Json(posts) = list_lightweight(
        State(state),
        Extension(admin),
        Path("admin-space".into()),
        Query(ListLightParams { limit: None }),
    ).await.expect("admin with space role should access private space");

    let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
    assert!(!slugs.contains(&"other-draft"),
        "system admin must NOT see other users' drafts: {slugs:?}");
}

// -----------------------------------------------------------------------
// RBAC enforcement tests — list_backlinks
// -----------------------------------------------------------------------

/// rbac_backlinks_2: Public space, draft linker is author's own → author sees it.
#[tokio::test]
async fn rbac_backlinks_author_sees_own_draft_linker() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-pub", "public").await;

    let author_id = make_user(&state.pool, "bl-author").await;

    create_note_on_disk(tmp.path(), "bl-pub", "gen", "target",
        "Target", "The target note.");
    create_draft_with_author(&state, "bl-pub", "gen", "draft-linker",
        "Draft Linker", author_id).await;
    // Also write the draft file with a wikilink to target
    {
        let dir = state.project_dir.join("content").join("bl-pub").join("gen");
        std::fs::write(
            dir.join("draft-linker.typ"),
            "---\ntitle = \"Draft Linker\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target]].",
        ).unwrap();
    }

    let user = AuthUser { id: author_id, username: "bl-author".into(), role: "author".into() };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-pub".into(), "target".into())),
    ).await.expect("author should see own draft linker in backlinks");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(slugs.contains(&"draft-linker"),
        "author must see their own draft in backlinks: {slugs:?}");
}

/// rbac_backlinks_3: Public space, draft linker is NOT shared → other user
/// does not see it in backlinks.
#[tokio::test]
async fn rbac_backlinks_other_user_cannot_see_unshared_draft_linker() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-pub2", "public").await;

    let author_id = make_user(&state.pool, "bl-author2").await;
    let reader_id = make_user(&state.pool, "bl-reader").await;

    create_note_on_disk(tmp.path(), "bl-pub2", "gen", "target3",
        "Target 3", "Target note.");
    create_draft_with_author(&state, "bl-pub2", "gen", "hidden-draft",
        "Hidden Draft", author_id).await;
    {
        let dir = state.project_dir.join("content").join("bl-pub2").join("gen");
        std::fs::write(
            dir.join("hidden-draft.typ"),
            "---\ntitle = \"Hidden Draft\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target3]].",
        ).unwrap();
    }

    let user = AuthUser { id: reader_id, username: "bl-reader".into(), role: "author".into() };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-pub2".into(), "target3".into())),
    ).await.expect("public space should be accessible");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(!slugs.contains(&"hidden-draft"),
        "other user must not see unshared draft in backlinks: {slugs:?}");
}

/// rbac_backlinks_4: Draft shared with user → user sees it in backlinks.
#[tokio::test]
async fn rbac_backlinks_shared_draft_linker_visible() {
    let tmp = TempDir::new().unwrap();
    create_minimal_site_config(tmp.path());
    let state = make_state(tmp.path()).await;
    create_space_in_db(&state.pool, "bl-share", "public").await;

    let author_id = make_user(&state.pool, "bl-sharer").await;
    let friend_id = make_user(&state.pool, "bl-friend").await;

    create_note_on_disk(tmp.path(), "bl-share", "gen", "target4",
        "Target 4", "Target note.");
    create_draft_with_author(&state, "bl-share", "gen", "shared-draft-link",
        "Shared Draft Link", author_id).await;
    {
        let dir = state.project_dir.join("content").join("bl-share").join("gen");
        std::fs::write(
            dir.join("shared-draft-link.typ"),
            "---\ntitle = \"Shared Draft Link\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\nLinks to [[target4]].",
        ).unwrap();
    }
    sakka_db::post_shares::add(&state.pool, "bl-share", "gen", "shared-draft-link", friend_id)
        .await.unwrap();

    let user = AuthUser { id: friend_id, username: "bl-friend".into(), role: "author".into() };
    let Json(backlinks) = list_backlinks(
        State(state),
        Extension(user),
        Path(("bl-share".into(), "target4".into())),
    ).await.expect("public space accessible");

    let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
    assert!(slugs.contains(&"shared-draft-link"),
        "user with share must see draft linker in backlinks: {slugs:?}");
}

// ── validate_parent_assignment ─────────────────────────────────────────

/// Seed a DB post row *with* a parent pointer so that walk_ancestors can
/// follow the chain during cycle-detection tests.
async fn seed_post_with_parent(
    pool: &sakka_db::Pool,
    space: &str,
    category: &str,
    slug: &str,
    parent_category: Option<&str>,
    parent_slug: Option<&str>,
) {
    sakka_db::posts::upsert(pool, &sakka_db::posts::PostRow {
        space:           space.into(),
        category:        category.into(),
        slug:            slug.into(),
        title:           slug.into(),
        date:            "2026-01-01".into(),
        summary:         None,
        draft:           false,
        sticky:          false,
        visibility:      "public".into(),
        publish_at:      None,
        content_type:    "post".into(),
        parent_category: parent_category.map(str::to_owned),
        parent_slug:     parent_slug.map(str::to_owned),
        tags:            "[]".into(),
        file_mtime:      0,
        author_id:       None,
        license:         None,
        cover:           None,
    }).await.unwrap();
}

/// Both parent fields None → no error (top-level page).
#[tokio::test]
async fn parent_none_none_is_valid() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result = validate_parent_assignment(
        &state, "docs", "general", "my-page", None, None,
    ).await;
    assert!(result.is_ok(), "top-level page should be valid");
}

/// Supplying only parent_category (no slug) → 400.
#[tokio::test]
async fn parent_category_only_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result = validate_parent_assignment(
        &state, "docs", "general", "my-page", Some("guides"), None,
    ).await;
    let err = result.err().expect("mixed parent fields should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// Supplying only parent_slug (no category) → 400.
#[tokio::test]
async fn parent_slug_only_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result = validate_parent_assignment(
        &state, "docs", "general", "my-page", None, Some("intro"),
    ).await;
    let err = result.err().expect("mixed parent fields should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// A post cannot list itself as its own parent → 400.
#[tokio::test]
async fn self_reference_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let result = validate_parent_assignment(
        &state,
        "docs", "general", "my-page",
        Some("general"), Some("my-page"),
    ).await;
    let err = result.err().expect("self-reference should be rejected");
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
}

/// Same slug, different category → NOT a self-reference; should fail for
/// a different reason (parent doesn't exist on disk) — but crucially must
/// NOT be treated as a self-reference.
#[tokio::test]
async fn same_slug_different_category_is_not_self_ref() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Parent is in "other" category (file absent); expect 404, not 400.
    let result = validate_parent_assignment(
        &state,
        "docs", "general", "api",
        Some("other"), Some("api"),
    ).await;
    let err = result.err().expect("missing parent should produce an error");
    assert_eq!(
        err.0, axum::http::StatusCode::NOT_FOUND,
        "cross-category same-slug must produce 404 (not 400 self-ref)"
    );
}

/// Parent file absent on disk → 404.
#[tokio::test]
async fn missing_parent_file_is_not_found() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // No file created for (docs/guides/intro.typ)
    let result = validate_parent_assignment(
        &state,
        "docs", "general", "child",
        Some("guides"), Some("intro"),
    ).await;
    let err = result.err().expect("absent parent should produce 404");
    assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
}

/// Parent exists on disk (same category) → no error.
#[tokio::test]
async fn valid_parent_same_category_is_accepted() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Seed parent file on disk; no DB row needed for non-cycle checks.
    create_post_on_disk(tmp.path(), "docs", "general", "parent");
    let result = validate_parent_assignment(
        &state,
        "docs", "general", "child",
        Some("general"), Some("parent"),
    ).await;
    assert!(result.is_ok(), "valid same-category parent should be accepted");
}

/// Parent exists on disk in a different category → no error.
#[tokio::test]
async fn valid_parent_different_category_is_accepted() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_post_on_disk(tmp.path(), "docs", "guides", "intro");
    let result = validate_parent_assignment(
        &state,
        "docs", "general", "child",
        Some("guides"), Some("intro"),
    ).await;
    assert!(result.is_ok(), "valid cross-category parent should be accepted");
}

/// Cycle detection: during CREATE the new post has no DB row yet, so it
/// cannot appear in any existing ancestry chain.  walk_ancestors(parent)
/// will walk upward through existing rows and stop at a missing node.
///
/// This test documents the behavior: a would-be cycle that includes the
/// new slug is NOT detected at create time because the new post is absent
/// from the DB.  The check is structurally a no-op for `create` (it
/// matters for `update`/reparenting where the post already has a DB row).
///
/// Setup: grandparent.parent = parent (existing chain), grandparent also
/// has a dangling pointer to "child" via a second path — but walk from
/// "parent" stops at grandparent's real parent, not through child.
///
/// Concrete case: parent → grandparent (top-level, no further parent).
/// walk_ancestors("parent") = [grandparent, parent] — no child entry.
/// Result: Ok(()) — no cycle detected, because child doesn't exist in DB.
#[tokio::test]
async fn cycle_check_noop_on_create_same_category() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "general", "parent");
    create_post_on_disk(tmp.path(), "docs", "general", "grandparent");

    // DB: parent → grandparent (top-level)
    seed_post_with_parent(&state.pool, "docs", "general", "parent",
        Some("general"), Some("grandparent")).await;
    seed_post_with_parent(&state.pool, "docs", "general", "grandparent",
        None, None).await;

    // "child" doesn't exist in DB yet.  walk_ancestors("parent") returns
    // [grandparent, parent] — never reaches child.
    let result = validate_parent_assignment(
        &state,
        "docs", "general", "child",
        Some("general"), Some("parent"),
    ).await;
    assert!(
        result.is_ok(),
        "new post cannot be in any existing ancestor chain; no cycle detected"
    );
}

/// Same structural observation for cross-category: a new post in
/// reference/api whose would-be parent lives in guides/intro cannot
/// be detected as a cycle at create time.
#[tokio::test]
async fn cycle_check_noop_on_create_cross_category() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "guides", "intro");
    create_post_on_disk(tmp.path(), "docs", "guides", "overview");

    // DB: guides/intro → guides/overview (top-level)
    seed_post_with_parent(&state.pool, "docs", "guides", "intro",
        Some("guides"), Some("overview")).await;
    seed_post_with_parent(&state.pool, "docs", "guides", "overview",
        None, None).await;

    // "reference/api" doesn't exist in DB.  walk_ancestors("guides/intro")
    // = [guides/overview, guides/intro] — no reference/api entry.
    let result = validate_parent_assignment(
        &state,
        "docs", "reference", "api",
        Some("guides"), Some("intro"),
    ).await;
    assert!(
        result.is_ok(),
        "new post cannot be in any existing ancestor chain; no cycle detected"
    );
}

/// Confirm that the cycle check CAN fire when the new post's (category,
/// slug) already appears as a DB row (e.g. from a prior upsert or a
/// future update scenario).  This verifies the comparison logic is correct
/// and covers the update-reparenting use case.
///
/// DB state: would-be-parent's ancestors include (general, existing-child).
/// Simulates reparenting an existing node rather than creating a new one.
#[tokio::test]
async fn cycle_check_fires_when_slug_exists_in_db() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "general", "parent");
    create_post_on_disk(tmp.path(), "docs", "general", "grandparent");

    // DB: parent → grandparent → existing-child (the "new" slug already has a row)
    seed_post_with_parent(&state.pool, "docs", "general", "parent",
        Some("general"), Some("grandparent")).await;
    seed_post_with_parent(&state.pool, "docs", "general", "grandparent",
        Some("general"), Some("existing-child")).await;
    // "existing-child" has its own DB row (already in the tree)
    seed_post_with_parent(&state.pool, "docs", "general", "existing-child",
        None, None).await;

    let result = validate_parent_assignment(
        &state,
        "docs", "general", "existing-child",
        Some("general"), Some("parent"),
    ).await;
    let err = result.err().expect("cycle through existing DB row must be rejected");
    assert_eq!(
        err.0, axum::http::StatusCode::CONFLICT,
        "cycle must return 409 when slug already in DB ancestry, got {}", err.0
    );
}

/// Cross-category variant of the above: cycle fires when the slug already
/// has a DB row and appears in the ancestor chain via a different category.
#[tokio::test]
async fn cycle_check_fires_cross_category_when_slug_exists_in_db() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    create_post_on_disk(tmp.path(), "docs", "guides", "intro");
    create_post_on_disk(tmp.path(), "docs", "guides", "overview");

    // DB: guides/intro → guides/overview → reference/existing-api
    seed_post_with_parent(&state.pool, "docs", "guides", "intro",
        Some("guides"), Some("overview")).await;
    seed_post_with_parent(&state.pool, "docs", "guides", "overview",
        Some("reference"), Some("existing-api")).await;
    seed_post_with_parent(&state.pool, "docs", "reference", "existing-api",
        None, None).await;

    let result = validate_parent_assignment(
        &state,
        "docs", "reference", "existing-api",
        Some("guides"), Some("intro"),
    ).await;
    let err = result.err().expect("cross-category cycle must be rejected");
    assert_eq!(
        err.0, axum::http::StatusCode::CONFLICT,
        "cross-category cycle must return 409, got {}", err.0
    );
}

/// Regression canary: two distinct posts that share a slug across different
/// categories must NOT trigger a false-positive cycle error.
///
/// The cycle check MUST compare (category, slug) PAIRS — slug-only comparison
/// would false-positive here and block a perfectly legal parent assignment.
///
/// Scenario:
///   - (reference, api)   — a real post
///   - (guides, api)      — a separate post that happens to share the slug
///   - (reference, sessions) with parent (reference, api)
///     so the ancestry chain contains (reference, api)
///
/// Assigning (guides, api)'s parent to (reference, sessions) is legal:
///   walk sessions → api; chain has (reference, api).
///   Slug-only: "api" found → false cycle rejection.
///   Pair comparison: (reference, api) ≠ (guides, api) → correctly accepted.
#[tokio::test]
async fn cycle_check_does_not_false_positive_on_cross_category_slug_collision() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // (reference, api) — real post, root
    seed_post_with_parent(&state.pool, "docs", "reference", "api",
        None, None).await;
    // (guides, api) — distinct post, same slug, different category
    seed_post_with_parent(&state.pool, "docs", "guides", "api",
        None, None).await;
    // (reference, sessions) — its parent is (reference, api)
    seed_post_with_parent(&state.pool, "docs", "reference", "sessions",
        Some("reference"), Some("api")).await;

    // The parent post (reference, sessions) must exist on disk for the
    // parent-exists check to pass.
    create_post_on_disk(tmp.path(), "docs", "reference", "sessions");

    // Assign (guides, api)'s parent to (reference, sessions).
    // The ancestry walk: sessions → api (both in "reference").
    // Chain contains (reference, api). We are assigning (guides, api).
    // Pair (reference, api) ≠ (guides, api) → no cycle → must be Ok.
    let result = validate_parent_assignment(
        &state,
        "docs",
        "guides",          // category of the post being updated
        "api",             // slug of the post being updated
        Some("reference"), // desired parent_category
        Some("sessions"),  // desired parent_slug
    ).await;

    assert!(
        result.is_ok(),
        "slug collision across categories must NOT produce a false cycle; got: {:?}",
        result.err()
    );
}

// ── update handler: parent validation + slug-rename cascade ──────────────

/// Updating a post to point at a nonexistent parent must be rejected (404).
///
/// Exercises the validate_parent_assignment call that was wired into the
/// update handler in Task 7.
#[tokio::test]
async fn update_validates_parent_change() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_upd1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed P1 (no parent).
    create_post_on_disk(tmp.path(), "docs", "general", "p1");
    create_post_in_db(&state.pool, "docs", "general", "p1", user_id).await;

    // Call update: set parent to a nonexistent post (ghost/missing).
    // The .typ file for ghost/missing does NOT exist on disk.
    let auth_user = AuthUser { id: user_id, username: "author_upd1".into(), role: "admin".into() };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "p1".into())),
        Json(UpdatePost {
            parent_category: Some("general".into()),
            parent_slug:     Some("missing".into()),
            ..Default::default()
        }),
    ).await;

    let err = result.err().expect("pointing at nonexistent parent must be rejected");
    assert_eq!(
        err.0, axum::http::StatusCode::NOT_FOUND,
        "nonexistent parent must produce 404, got {}", err.0
    );
}

/// Reparenting A → B when B's ancestor chain already contains A must be
/// rejected as a cycle.
///
/// This is the REAL cycle scenario for `update`: walk_ancestors(B) returns
/// [A, B] because B's parent is A.  Setting A's parent to B would mean
/// walk_ancestors(B) finds (category, A) → cycle detected (409).
#[tokio::test]
async fn update_rejects_cycle_when_reparenting() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_upd2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed A (top-level) and B (parent = A) on disk and in DB.
    create_post_on_disk(tmp.path(), "docs", "general", "node-a");
    create_post_on_disk(tmp.path(), "docs", "general", "node-b");
    create_post_in_db(&state.pool, "docs", "general", "node-a", user_id).await;
    // B already has parent = A in the DB so walk_ancestors("node-b") = ["node-a"].
    seed_post_with_parent(
        &state.pool, "docs", "general", "node-b",
        Some("general"), Some("node-a"),
    ).await;

    // Try to update A so its parent points to B.
    // walk_ancestors("node-b") reaches ["node-a"], which is the post being
    // updated → cycle.
    let auth_user = AuthUser { id: user_id, username: "author_upd2".into(), role: "admin".into() };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "node-a".into())),
        Json(UpdatePost {
            parent_category: Some("general".into()),
            parent_slug:     Some("node-b".into()),
            ..Default::default()
        }),
    ).await;

    let err = result.err().expect("cycle reparenting must be rejected");
    assert_eq!(
        err.0, axum::http::StatusCode::CONFLICT,
        "cycle must produce 409, got {}", err.0
    );
}

/// Renaming a post's slug must cascade to any children whose parent_slug
/// pointed at the old slug.
///
/// Setup: api (top-level) + auth (child of api).
/// Action: rename api → api-v2.
/// Expected: auth.parent_slug == "api-v2" in the DB.
#[tokio::test]
async fn update_cascades_slug_rename_to_children() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_upd3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed api (top-level) and auth (child of api).
    create_post_on_disk(tmp.path(), "docs", "reference", "api");
    create_post_on_disk(tmp.path(), "docs", "reference", "auth");
    create_post_in_db(&state.pool, "docs", "reference", "api", user_id).await;
    seed_post_with_parent(
        &state.pool, "docs", "reference", "auth",
        Some("reference"), Some("api"),
    ).await;

    // Rename api → api-v2 via the update handler.
    let auth_user = AuthUser { id: user_id, username: "author_upd3".into(), role: "admin".into() };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "reference".into(), "api".into())),
        Json(UpdatePost {
            slug: Some("api-v2".into()),
            ..Default::default()
        }),
    ).await;
    assert!(result.is_ok(), "slug rename must succeed: {:?}", result.err());

    // Verify cascade: children_of("api-v2") must now include "auth", which
    // means auth's parent_slug was retargeted from "api" → "api-v2".
    let children = sakka_db::posts::children_of(
        &state.pool, "docs", "reference", "api-v2",
    ).await.expect("children_of must succeed");
    assert!(
        children.iter().any(|r| r.slug == "auth"),
        "auth must appear as a child of api-v2 after cascade; got {:?}",
        children.iter().map(|r| &r.slug).collect::<Vec<_>>()
    );
}

/// Attempting to set a post's parent to itself via `update` must be
/// rejected as a self-reference (400).
///
/// This covers the self-reference branch of validate_parent_assignment in
/// the update path — the branch is identical to create but is now reached
/// via a PATCH on an existing post.
#[tokio::test]
async fn update_self_reference_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_upd4",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed post X (top-level, no parent).
    create_post_on_disk(tmp.path(), "docs", "general", "post-x");
    create_post_in_db(&state.pool, "docs", "general", "post-x", user_id).await;

    // Try to set X's parent to X itself.
    let auth_user = AuthUser { id: user_id, username: "author_upd4".into(), role: "admin".into() };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "post-x".into())),
        Json(UpdatePost {
            parent_category: Some("general".into()),
            parent_slug:     Some("post-x".into()),
            ..Default::default()
        }),
    ).await;

    let err = result.err().expect("self-reference via update must be rejected");
    assert_eq!(
        err.0, axum::http::StatusCode::BAD_REQUEST,
        "self-reference must produce 400, got {}", err.0
    );
}

/// Renaming a post's slug AND setting its parent to the new slug in the
/// same request must be rejected as a self-reference (400).
///
/// Regression test: previously `validate_parent_assignment` was called
/// with the OLD slug, so the self-reference check `(pc == category && ps
/// == slug)` compared the would-be parent ("bar") against the existing
/// slug ("foo") and missed the case.  With the fix, the new-slug
/// computation is hoisted above the validation block and the check sees
/// the would-be final identity ("bar" == "bar") → 400.
#[tokio::test]
async fn update_self_reference_via_simultaneous_rename_rejected() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_upd5",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed foo (top-level, no parent) in category "notes".
    create_post_on_disk(tmp.path(), "docs", "notes", "foo");
    create_post_in_db(&state.pool, "docs", "notes", "foo", user_id).await;

    // PATCH foo: rename slug to "bar" AND set parent to (notes, bar).
    // After the hoist this must be detected as a self-reference because
    // the validation now sees the would-be new slug ("bar").
    let auth_user = AuthUser { id: user_id, username: "author_upd5".into(), role: "admin".into() };
    let result = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "notes".into(), "foo".into())),
        Json(UpdatePost {
            slug:            Some("bar".into()),
            parent_category: Some("notes".into()),
            parent_slug:     Some("bar".into()),
            ..Default::default()
        }),
    ).await;

    let err = result
        .err()
        .expect("rename-to-self + parent-to-new-self must be rejected");
    assert_eq!(
        err.0, axum::http::StatusCode::BAD_REQUEST,
        "self-reference via simultaneous rename must produce 400, got {}", err.0
    );
}

/// Hard-deleting a parent from .trash/ must orphan its children — clear
/// their `parent_category` + `parent_slug` so they render as top-level.
/// Soft-trash (the first delete call) must NOT touch the children's refs
/// so that a restore could re-attach the subtree.
///
/// Flow:
/// 1. Seed parent + child (child.parent_slug = "parent_post").
/// 2. Soft-delete parent via posts::delete — moves file to .trash/,
///    removes parent's DB row, BUT child's parent_slug must stay set.
/// 3. Hard-delete parent via trash::destroy — purges the file and calls
///    orphan_children, child's parent_* must now be NULL.
#[tokio::test]
async fn trash_destroy_orphans_children() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "trash_orphan_admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed parent (top-level) + child (parent = parent_post).
    create_post_on_disk(tmp.path(), "docs", "general", "parent_post");
    create_post_on_disk(tmp.path(), "docs", "general", "child_post");
    create_post_in_db(&state.pool, "docs", "general", "parent_post", user_id).await;
    seed_post_with_parent(
        &state.pool, "docs", "general", "child_post",
        Some("general"), Some("parent_post"),
    ).await;

    let auth_user = AuthUser {
        id: user_id,
        username: "trash_orphan_admin".into(),
        role: "admin".into(),
    };

    // Step 1: soft-delete parent. This moves the file to .trash/ and
    // removes parent's DB row, but must NOT touch the child's refs.
    let _ = delete(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into(), "parent_post".into())),
    ).await.expect("soft delete must succeed");

    // Verify child still points at the (now trashed) parent — children_of
    // still returns it because child.parent_slug is unchanged.
    let children_after_soft = sakka_db::posts::children_of(
        &state.pool, "docs", "general", "parent_post",
    ).await.expect("children_of must succeed");
    assert!(
        children_after_soft.iter().any(|r| r.slug == "child_post"),
        "soft-trash must leave child's parent refs intact so restore can re-attach; got {:?}",
        children_after_soft.iter().map(|r| &r.slug).collect::<Vec<_>>()
    );

    // Step 2: hard-delete parent from trash. This must orphan the child.
    let _ = super::super::trash::destroy(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "parent_post".into())),
    ).await.expect("hard purge must succeed");

    // Verify child is now orphaned: children_of("parent_post") must be
    // empty because the child's parent_category + parent_slug were
    // cleared by orphan_children.
    let children_after_purge = sakka_db::posts::children_of(
        &state.pool, "docs", "general", "parent_post",
    ).await.expect("children_of must succeed");
    assert!(
        children_after_purge.is_empty(),
        "hard-purging the parent must orphan children (parent_* both NULL); \
         got children still pointing at parent: {:?}",
        children_after_purge.iter().map(|r| &r.slug).collect::<Vec<_>>()
    );
}

/// Soft-trashing a parent and then restoring it must leave the wiki
/// subtree intact — the child's `parent_category`/`parent_slug` refs
/// are never cleared during soft-delete (only during hard-purge), so
/// once the parent's row is re-`upsert`ed by `trash::restore`,
/// `children_of` resolves the child to the restored parent again.
///
/// This is the symmetric counterpart to `trash_destroy_orphans_children`:
/// hard-delete orphans, soft-delete + restore re-attaches.
///
/// Flow:
/// 1. Seed parent + child (child.parent_slug = "parent_post").
/// 2. Soft-delete parent via posts::delete.
/// 3. Verify child still points at the trashed parent (refs intact).
/// 4. Restore parent via trash::restore.
/// 5. Verify parent's DB row is back AND children_of still returns child
///    — proving the subtree re-attached after the round trip.
#[tokio::test]
async fn soft_trash_then_restore_preserves_child_subtree() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "restore_admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();

    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed parent (top-level) + child (parent = parent_post).
    create_post_on_disk(tmp.path(), "docs", "general", "parent_post");
    create_post_on_disk(tmp.path(), "docs", "general", "child_post");
    create_post_in_db(&state.pool, "docs", "general", "parent_post", user_id).await;
    seed_post_with_parent(
        &state.pool, "docs", "general", "child_post",
        Some("general"), Some("parent_post"),
    ).await;

    let auth_user = AuthUser {
        id: user_id,
        username: "restore_admin".into(),
        role: "admin".into(),
    };

    // Step 1: soft-delete parent. File moves to .trash/, parent's DB
    // row is removed, but child.parent_slug must stay set.
    let _ = delete(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into(), "parent_post".into())),
    ).await.expect("soft delete must succeed");

    // Confirm soft-trash leaves the child's parent refs intact.
    let children_after_soft = sakka_db::posts::children_of(
        &state.pool, "docs", "general", "parent_post",
    ).await.expect("children_of must succeed");
    assert!(
        children_after_soft.iter().any(|r| r.slug == "child_post"),
        "soft-trash must leave child's parent refs intact so restore can re-attach; got {:?}",
        children_after_soft.iter().map(|r| &r.slug).collect::<Vec<_>>()
    );

    // Step 2: restore parent from .trash/. This re-`upsert`s the parent's
    // DB row from the on-disk frontmatter, bringing the subtree back.
    let _ = super::super::trash::restore(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "parent_post".into())),
    ).await.expect("restore must succeed");

    // The parent's DB row must exist again — list_all and scan for it.
    // (find_author_id returns None both for "no row" and "row with
    // NULL author_id", and restore deliberately clears author_id, so
    // it can't distinguish the two cases here.)
    let all_rows = sakka_db::posts::list_all(&state.pool, 1000, 0)
        .await
        .expect("list_all must succeed");
    assert!(
        all_rows.iter().any(|r|
            r.space == "docs" && r.category == "general" && r.slug == "parent_post"
        ),
        "restore must re-`upsert` the parent's DB row; got rows: {:?}",
        all_rows.iter().map(|r| (&r.space, &r.category, &r.slug)).collect::<Vec<_>>()
    );

    // And the child's parent refs still resolve to the restored parent
    // — proving the subtree re-attached because the refs were never
    // cleared by the soft-delete path.
    let children_after_restore = sakka_db::posts::children_of(
        &state.pool, "docs", "general", "parent_post",
    ).await.expect("children_of must succeed");
    assert!(
        children_after_restore.iter().any(|r| r.slug == "child_post"),
        "restoring the parent must re-attach the child subtree; got children: {:?}",
        children_after_restore.iter().map(|r| &r.slug).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn create_records_creator_as_contributor() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_c1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    // Seed the category directory so the create handler can write into it.
    std::fs::create_dir_all(tmp.path().join("content").join("docs").join("general")).unwrap();

    let auth_user = AuthUser { id: user_id, username: "author_c1".into(), role: "admin".into() };
    let _ = create(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: Some("hello".into()),
            body: "body".into(),
            ..Default::default()
        }),
    ).await.expect("create should succeed");

    let rows = sakka_db::post_contributors::list_for_post(
        &state.pool, "docs", "general", "hello",
    ).await.unwrap();
    assert_eq!(rows.len(), 1, "exactly one contributor after create");
    assert!(rows[0].identity.starts_with("author_c1@"),
            "identity should be 'author_c1@<host>': got {}", rows[0].identity);
    assert_eq!(rows[0].user_id, Some(user_id));
    assert_eq!(rows[0].edit_count, 1);
}

#[tokio::test]
async fn update_increments_contributor_edit_count() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_u1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();

    create_post_on_disk(tmp.path(), "docs", "general", "hello");
    create_post_in_db(&state.pool, "docs", "general", "hello", user_id).await;
    // Seed an initial contributor row at edit_count=1 by calling the helper
    // directly — we're testing the update increment, not the create flow.
    sakka_db::post_contributors::record_edit(
        &state.pool, "docs", "general", "hello",
        "author_u1@localhost", Some(user_id), Some("author_u1"), 1000,
    ).await.unwrap();

    let auth_user = AuthUser { id: user_id, username: "author_u1".into(), role: "admin".into() };
    let _ = update(
        State(state.clone()),
        Extension(auth_user),
        Path(("docs".into(), "general".into(), "hello".into())),
        Json(UpdatePost {
            title: Some("Hello Updated".into()),
            ..Default::default()
        }),
    ).await.expect("update should succeed");

    let rows = sakka_db::post_contributors::list_for_post(
        &state.pool, "docs", "general", "hello",
    ).await.unwrap();
    assert_eq!(rows.len(), 1, "still one contributor after update");
    assert_eq!(rows[0].edit_count, 2, "edit_count must increment from 1 to 2");
}

#[tokio::test]
async fn update_by_different_user_adds_second_contributor_row() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let creator_id = sakka_db::users::create(
        &state.pool, "creator",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    let editor_id = sakka_db::users::create(
        &state.pool, "editor",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, creator_id, "docs", "author").await.unwrap();
    sakka_db::permissions::set(&state.pool, editor_id,  "docs", "editor").await.unwrap();

    create_post_on_disk(tmp.path(), "docs", "general", "hello");
    create_post_in_db(&state.pool, "docs", "general", "hello", creator_id).await;
    sakka_db::post_contributors::record_edit(
        &state.pool, "docs", "general", "hello",
        "creator@localhost", Some(creator_id), Some("creator"), 1000,
    ).await.unwrap();

    let editor_auth = AuthUser { id: editor_id, username: "editor".into(), role: "admin".into() };
    let _ = update(
        State(state.clone()),
        Extension(editor_auth),
        Path(("docs".into(), "general".into(), "hello".into())),
        Json(UpdatePost {
            title: Some("Edited".into()),
            ..Default::default()
        }),
    ).await.expect("update should succeed");

    let rows = sakka_db::post_contributors::list_for_post(
        &state.pool, "docs", "general", "hello",
    ).await.unwrap();
    assert_eq!(rows.len(), 2, "two contributors: creator + editor");
    let identities: Vec<&str> = rows.iter().map(|r| r.identity.as_str()).collect();
    assert!(identities.contains(&"creator@localhost"));
    assert!(identities.contains(&"editor@localhost"));
}

/// Helper: inject a session token into the request headers so `get_one`
/// recognises the given user as the caller.  Mirrors the pattern used by
/// the bitfield / share-token tests above (cache the AuthUser under the
/// SHA-256 of the bearer token, then send `Authorization: Bearer …`).
pub(crate) async fn bearer_headers_for(
    state: &Arc<AppState>, user: &AuthUser, raw_token: &str,
) -> axum::http::HeaderMap {
    let token_hash = auth::sha256_hex(raw_token);
    state.session_cache.insert(token_hash, user.clone()).await;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());
    headers
}

#[tokio::test]
async fn post_info_includes_last_editor_after_edit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;
    std::fs::create_dir_all(tmp.path().join("content").join("docs").join("general")).unwrap();

    let user_id = sakka_db::users::create(
        &state.pool, "author_le1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();
    sakka_db::users::set_public_contributions(&state.pool, user_id, true).await.unwrap();

    let auth_user = AuthUser { id: user_id, username: "author_le1".into(), role: "admin".into() };
    let _ = create(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: Some("le-post".into()),
            body: "body".into(),
            ..Default::default()
        }),
    ).await.expect("create should succeed");

    // The post is a draft by default; inject a session so `get_one`
    // recognises the caller as the author.
    let headers = bearer_headers_for(&state, &auth_user, "le1-session-token").await;
    let res = get_one(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "le-post".into())),
        headers,
        axum::extract::Query(PostAccessQuery::default()),
    ).await.expect("get_one should succeed for own post");

    let last_editor = res.0.info.last_editor
        .as_ref()
        .expect("last_editor should be populated for an opted-in contributor");
    assert!(last_editor.identity.starts_with("author_le1@"));
    assert_eq!(last_editor.user_id, Some(user_id));
    assert!(last_editor.is_local, "local user should have is_local=true");
}

#[tokio::test]
async fn post_info_last_editor_is_null_when_only_editor_opted_out() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;
    std::fs::create_dir_all(tmp.path().join("content").join("docs").join("general")).unwrap();

    let user_id = sakka_db::users::create(
        &state.pool, "author_le2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();
    // public_contributions defaults to false — do NOT opt in.

    let auth_user = AuthUser { id: user_id, username: "author_le2".into(), role: "admin".into() };
    let _ = create(
        State(state.clone()),
        Extension(auth_user.clone()),
        Path(("docs".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            slug: Some("le2-post".into()),
            body: "body".into(),
            ..Default::default()
        }),
    ).await.expect("create should succeed");

    let headers = bearer_headers_for(&state, &auth_user, "le2-session-token").await;
    let res = get_one(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "le2-post".into())),
        headers,
        axum::extract::Query(PostAccessQuery::default()),
    ).await.expect("get_one should succeed for own post");

    assert!(res.0.info.last_editor.is_none(),
            "opt-out editor must not surface on PostInfo");
}

#[tokio::test]
async fn post_info_last_editor_picks_git_only_when_top_is_opted_out() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool, "author_le3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    ).await.unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "docs", "author").await.unwrap();
    // Opt OUT — user's edits should be filtered.

    create_post_on_disk(tmp.path(), "docs", "general", "le3");
    create_post_in_db(&state.pool, "docs", "general", "le3", user_id).await;

    // The opted-out local user is the MOST recent (last_seen=2000).
    sakka_db::post_contributors::record_edit(
        &state.pool, "docs", "general", "le3",
        "author_le3@localhost", Some(user_id), Some("author_le3"), 2000,
    ).await.unwrap();
    // A git-only contributor is OLDER (last_seen=1000) but visible by default.
    sakka_db::post_contributors::record_edit_from_git(
        &state.pool, "docs", "general", "le3",
        "bob@external.com", Some("Bob"),
        1000, 1000, 1,
    ).await.unwrap();

    let auth_user = AuthUser { id: user_id, username: "author_le3".into(), role: "admin".into() };
    let _ = auth_user;  // silence unused warning — get_one reads the public post anonymously.
    let headers = axum::http::HeaderMap::new();
    let res = get_one(
        State(state.clone()),
        Path(("docs".into(), "general".into(), "le3".into())),
        headers,
        axum::extract::Query(PostAccessQuery::default()),
    ).await.expect("get_one should succeed");

    // The most recent contributor (opted-out local user) is filtered;
    // the next one (git-only bob) is visible.
    let last_editor = res.0.info.last_editor.as_ref()
        .expect("git-only contributor should surface as fallback");
    assert_eq!(last_editor.identity, "bob@external.com");
    assert!(!last_editor.is_local);
}

// ── pagination clamp (negative limit must not disable the cap) ─────────
//
// `?limit=-1` must clamp to the floor (1), not fall through to SQLite's
// negative-LIMIT-means-unbounded behavior. Mirrors the fix-round tests
// in firewall_handler.rs.

#[tokio::test]
async fn list_all_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool, "pager1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    for i in 0..5u8 {
        let slug = format!("pub-post-{i}");
        create_post_on_disk(tmp.path(), "docs", "general", &slug);
        create_post_in_db(&state.pool, "docs", "general", &slug, user_id).await;
    }

    let query = Query(PaginationParams { limit: Some(-1), offset: Some(-1) });
    let Json(posts) = list_all(State(state), query).await.unwrap();
    assert_eq!(posts.len(), 1, "negative limit must clamp to the floor (1), not disable the cap");
}

#[tokio::test]
async fn list_in_space_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool, "pager2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    for i in 0..5u8 {
        let slug = format!("space-post-{i}");
        create_post_on_disk(tmp.path(), "docs", "general", &slug);
        create_post_in_db(&state.pool, "docs", "general", &slug, user_id).await;
    }

    let user = AuthUser { id: user_id, username: "pager2".into(), role: "user".into() };
    let query = Query(PaginationParams { limit: Some(-1), offset: Some(-1) });
    let Json(posts) = list_in_space(
        State(state), Extension(user), Path("docs".into()), query,
    ).await.unwrap();
    assert_eq!(posts.len(), 1, "negative limit must clamp to the floor (1), not disable the cap");
}

#[tokio::test]
async fn list_readable_clamps_negative_limit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "docs").await;

    let user_id = sakka_db::users::create(
        &state.pool, "pager3",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    ).await.unwrap();

    for i in 0..5u8 {
        let slug = format!("readable-post-{i}");
        create_post_on_disk(tmp.path(), "docs", "general", &slug);
        create_post_in_db(&state.pool, "docs", "general", &slug, user_id).await;
    }

    let user = AuthUser { id: user_id, username: "pager3".into(), role: "user".into() };
    let query = Query(PaginationParams { limit: Some(-1), offset: Some(-1) });
    let Json(posts) = list_readable(State(state), Extension(user), query).await.unwrap();
    assert_eq!(posts.len(), 1, "negative limit must clamp to the floor (1), not disable the cap");
}
