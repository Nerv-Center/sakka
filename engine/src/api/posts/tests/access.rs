//! Per-post access control and default post visibility through the posts routes.

use super::*;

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
        &state.pool,
        "author_vis",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "blog", "author")
        .await
        .unwrap();

    // Space row with an 'unlisted' default — and deliberately no _space.toml.
    let _ = sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
            default_visibility: Some("unlisted".into()),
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
    .await;

    // The category directory must exist (create() checks cat_dir.exists()).
    std::fs::create_dir_all(tmp.path().join("content").join("blog").join("general")).unwrap();

    // AuthUser.role is the system-level role ("user"/"admin"), not the
    // space-level role. require_content_creator accepts "user" | "admin".
    let user = AuthUser {
        id: user_id,
        username: "author_vis".into(),
        role: "user".into(),
    };

    let result = create(
        State(state.clone()),
        Extension(user),
        Path(("blog".into(), "general".into())),
        Json(CreatePost {
            title: "Hello".into(),
            date: None,
            slug: None,
            tags: None,
            byline: None,
            summary: None,
            draft: Some(true),
            body: "= Hi".into(),
            publish_at: None,
            visibility: None, // no explicit visibility → inherit the space default
            sticky: None,
            parent_category: None,
            parent_slug: None,
            license: None,
            cover: None,
        }),
    )
    .await;

    let info = result.expect("create should succeed").0;
    assert_eq!(
        info.visibility,
        PostVisibility::Unlisted,
        "new post must inherit the DB space default_visibility, got '{}'",
        info.visibility,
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
        &state.pool,
        "author_vis2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "blog", "author")
        .await
        .unwrap();

    // Space row with NO default_visibility — instance default should win.
    let _ = sakka_db::spaces::insert(
        &state.pool,
        &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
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
    .await;

    // Set the instance default visibility to "unlisted".
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::SITE_DEFAULT_VISIBILITY,
        "unlisted",
    )
    .await
    .unwrap();

    std::fs::create_dir_all(tmp.path().join("content").join("blog").join("general")).unwrap();

    let user = AuthUser {
        id: user_id,
        username: "author_vis2".into(),
        role: "user".into(),
    };

    let result = create(
        State(state.clone()),
        Extension(user),
        Path(("blog".into(), "general".into())),
        Json(CreatePost {
            title: "Hello2".into(),
            date: None,
            slug: None,
            tags: None,
            byline: None,
            summary: None,
            draft: Some(true),
            body: "= Hi2".into(),
            publish_at: None,
            visibility: None, // no explicit visibility → inherit instance default
            sticky: None,
            parent_category: None,
            parent_slug: None,
            license: None,
            cover: None,
        }),
    )
    .await;

    let info = result.expect("create should succeed").0;
    assert_eq!(
        info.visibility,
        PostVisibility::Unlisted,
        "new post must inherit the instance default_visibility when space has none, got '{}'",
        info.visibility,
    );
}

/// Insert a DB record for a post without an author (no FK constraint).
async fn create_post_in_db_no_author(
    pool: &sakka_db::Pool,
    space: &str,
    category: &str,
    slug: &str,
) {
    sakka_db::posts::upsert(
        pool,
        &sakka_db::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: "Test Post".into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: PostVisibility::Private,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 0,
            author_id: None,
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
}

fn create_private_post_on_disk(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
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
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await;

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
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await;

    // Published private post (`visibility=private`, `draft=false`) with no auth/token → 403.
    // The 404-masking rule applies to private *spaces* (don't reveal space exists);
    // for published private posts within accessible spaces, 403 is correct (post exists,
    // caller needs access). Draft posts return 404 (don't reveal the draft's existence).
    let err = result
        .err()
        .expect("private post without auth should be rejected");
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
        &state.pool,
        "admin1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();

    // Seed post on disk (visibility=private) but with no author_id in DB
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    // Set up session
    let raw_token = "test-admin-session-token";
    let token_hash = auth::sha256_hex(raw_token);
    state
        .session_cache
        .insert(
            token_hash,
            AuthUser {
                id: user_id,
                username: "admin1".into(),
                role: "admin".into(),
            },
        )
        .await;

    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {raw_token}").parse().unwrap(),
    );

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await;

    // Admin is not the author and has no bitfield grant → access denied (403).
    // The key invariant: admin role alone does NOT grant access to other users' private posts.
    // (The old check_private_access had a bypass here; this confirms it is gone.)
    // Note: for published private posts (draft=false), we return 403 not 404 — the post
    // exists in a public space, the caller just lacks the explicit access grant.
    let err = result
        .err()
        .expect("admin must NOT bypass private-post check when not the author (locked RBAC model)");
    assert_eq!(
        err.0,
        axum::http::StatusCode::FORBIDDEN,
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
        &state.pool,
        "viewer1",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    // Assign bit_index to post and grant user access
    let bit_idx = sakka_db::post_access::ensure_bit_index(&state.pool, "blog", "general", "secret")
        .await
        .unwrap();
    sakka_db::post_access::grant(&state.pool, user_id, bit_idx)
        .await
        .unwrap();

    // Set up a live session and its cached identity.
    let raw_token = "test-viewer-session-token";
    sakka_db::sessions::create(&state.pool, raw_token, user_id, 3600)
        .await
        .unwrap();
    let token_hash = auth::sha256_hex(raw_token);
    state
        .session_cache
        .insert(
            token_hash,
            AuthUser {
                id: user_id,
                username: "viewer1".into(),
                role: "author".into(),
            },
        )
        .await;

    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {raw_token}").parse().unwrap(),
    );

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await;

    assert!(
        result.is_ok(),
        "bitfield grant should allow private post access"
    );
}

#[tokio::test]
async fn bitfield_revoke_denies_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    let user_id = sakka_db::users::create(
        &state.pool,
        "viewer2",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();

    // Grant then revoke
    let bit_idx = sakka_db::post_access::ensure_bit_index(&state.pool, "blog", "general", "secret")
        .await
        .unwrap();
    sakka_db::post_access::grant(&state.pool, user_id, bit_idx)
        .await
        .unwrap();
    sakka_db::post_access::revoke(&state.pool, user_id, bit_idx)
        .await
        .unwrap();

    // Set up session
    let raw_token = "test-viewer2-session-token";
    let token_hash = auth::sha256_hex(raw_token);
    state
        .session_cache
        .insert(
            token_hash,
            AuthUser {
                id: user_id,
                username: "viewer2".into(),
                role: "author".into(),
            },
        )
        .await;

    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {raw_token}").parse().unwrap(),
    );

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: None }),
    )
    .await;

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
    let nonce = sakka_db::post_access::ensure_share_nonce(&state.pool, "blog", "general", "secret")
        .await
        .unwrap();

    // api_token_hash is None, so the secret falls back to default
    let secret = b"test-share-secret";
    let post_path = "blog/general/secret";
    // Far-future expiry
    let expires_at = u64::MAX;
    let token = sakka_auth::share_token::create_share_token(secret, post_path, &nonce, expires_at);

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: Some(token) }),
    )
    .await;

    assert!(
        result.is_ok(),
        "valid share token should allow private post access"
    );
}

#[tokio::test]
async fn expired_share_token_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, "blog").await;
    create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
    create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

    let nonce = sakka_db::post_access::ensure_share_nonce(&state.pool, "blog", "general", "secret")
        .await
        .unwrap();

    let secret = b"test-share-secret";
    let post_path = "blog/general/secret";
    // Already expired (Unix epoch)
    let token = sakka_auth::share_token::create_share_token(secret, post_path, &nonce, 0);

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: Some(token) }),
    )
    .await;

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
    let nonce = sakka_db::post_access::ensure_share_nonce(&state.pool, "blog", "general", "secret")
        .await
        .unwrap();

    let secret = b"test-share-secret";
    let post_path = "blog/general/secret";
    let token = sakka_auth::share_token::create_share_token(secret, post_path, &nonce, u64::MAX);

    // Rotate the nonce (invalidates the token)
    sakka_db::post_access::rotate_share_nonce(&state.pool, "blog", "general", "secret")
        .await
        .unwrap();

    let result = get_one(
        State(state),
        Path(("blog".into(), "general".into(), "secret".into())),
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        Query(PostAccessQuery { token: Some(token) }),
    )
    .await;

    let err = result
        .err()
        .expect("rotated nonce should revoke share token");
    assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
}
