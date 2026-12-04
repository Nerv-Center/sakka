//! Router fixtures for space content.
use super::*;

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

    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "pub-cat2",
        "general",
        "my-draft",
        author_id,
        true,
        "public",
    )
    .await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "pub-cat2",
        "general",
        "my-published",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/pub-cat2/general/posts", None))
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
        !slugs.contains(&"my-draft"),
        "category listing must not expose drafts"
    );
    assert!(
        slugs.contains(&"my-published"),
        "category listing must include published posts"
    );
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
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "pub-getone1",
        "general",
        "my-draft",
        author_id,
        true,
        "public",
    )
    .await;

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
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "author must be able to read their own draft"
    );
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
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "pub-getone2",
        "general",
        "their-draft",
        author_id,
        true,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-getone2/general/posts/their-draft",
            Some(&other_token),
        ))
        .await
        .unwrap();

    // Non-author sees 404 (do not reveal draft exists).
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "non-author must not be able to read another user's draft"
    );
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
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "pub-getone3",
        "general",
        "admin-test-draft",
        author_id,
        true,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/pub-getone3/general/posts/admin-test-draft",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    // System admin must NOT be able to read another user's draft.
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "system admin must not bypass draft-author rule"
    );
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
        .oneshot(get_request(
            "/spaces/priv-cat-list2/categories",
            Some(&token),
        ))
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
        .oneshot(get_request(
            "/spaces/priv-cat-list3/categories",
            Some(&token),
        ))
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
    let slugs: Vec<&str> = spaces
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["slug"].as_str())
        .collect();
    assert!(
        !slugs.contains(&"priv-space-list1"),
        "anonymous must not see private spaces in /spaces listing; got: {slugs:?}"
    );
    assert!(
        slugs.contains(&"pub-space-list1"),
        "anonymous must see public spaces; got: {slugs:?}"
    );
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
    let slugs: Vec<&str> = spaces
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["slug"].as_str())
        .collect();
    assert!(
        !slugs.contains(&"unlisted-space-u1"),
        "anonymous must not discover unlisted spaces in /spaces; got: {slugs:?}"
    );
    assert!(
        slugs.contains(&"pub-space-u1"),
        "anonymous must see public spaces; got: {slugs:?}"
    );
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
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "share-notes",
        "general",
        "my-draft",
        author_id,
        true,
        "private",
    )
    .await;

    let app = router(state);

    // Author shares the draft with share-friend.
    let resp = app
        .clone()
        .oneshot(post_request(
            "/spaces/share-notes/general/posts/my-draft/shares",
            Some(&author_token),
            serde_json::json!({ "username": "share-friend" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "author may share own draft");
    let body = body_bytes(resp).await;
    let shares: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = shares
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["username"].as_str())
        .collect();
    assert!(
        names.contains(&"share-friend"),
        "share recorded; got {names:?}"
    );

    // A non-author cannot even list the shares → 404 (no existence leak).
    let resp = app
        .oneshot(get_request(
            "/spaces/share-notes/general/posts/my-draft/shares",
            Some(&friend_token),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "non-author must not manage shares"
    );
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
    seed_post(
        &state.pool,
        "pub-tag-space",
        "general",
        "pub-tagged",
        author_id,
        false,
        "public",
    )
    .await;
    // We can't easily set tags via seed_post; let's just check that
    // posts from private spaces don't leak. The DB row has tags="[]" in
    // seed_post, so the tag listing check is structural (join filters space visibility).

    // Post in private space with a non-empty tag (use direct upsert)
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::PostRow {
            space: "priv-tag-space".into(),
            category: "general".into(),
            slug: "priv-tagged".into(),
            title: "Private Tagged".into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Public,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: r#"["secret-tag"]"#.into(),
            file_mtime: 0,
            author_id: Some(author_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();

    let app = router(state);
    let resp = app.oneshot(get_request("/tags", None)).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let tags: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let tag_names: Vec<&str> = tags
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(
        !tag_names.contains(&"secret-tag"),
        "tags from private-space posts must not appear in /tags; got: {tag_names:?}"
    );
}
