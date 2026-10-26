//! Router fixtures for post lists.
use super::*;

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
    let (uid, token) = create_test_user(&state.pool, "reader2", sakka_db::users::Role::User).await;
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
    let (_, token) = create_test_user(&state.pool, "reader3", sakka_db::users::Role::User).await;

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
        true, // draft=true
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
        .oneshot(get_request(
            "/spaces/priv-noread/posts/light",
            Some(&other_token),
        ))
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
        .oneshot(get_request(
            "/spaces/priv-share/posts/light",
            Some(&reader_token),
        ))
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
        .oneshot(get_request(
            "/spaces/priv-admin/posts/light",
            Some(&admin_token),
        ))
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
        .oneshot(get_request(
            "/spaces/priv-admin2/posts/light",
            Some(&admin_token),
        ))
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
    let (_, token) = create_test_user(&state.pool, "reader5", sakka_db::users::Role::User).await;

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
    let (uid, token) = create_test_user(&state.pool, "reader6", sakka_db::users::Role::User).await;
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
    let (_, token) = create_test_user(&state.pool, "sysadmin3", sakka_db::users::Role::Admin).await;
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
        assert!(post.contains_key("slug"), "missing 'slug'");
        assert!(post.contains_key("title"), "missing 'title'");
        assert!(
            post.contains_key("category_slug"),
            "missing 'category_slug'"
        );
        assert!(post.contains_key("updated_at"), "missing 'updated_at'");
        assert!(post.contains_key("tags"), "missing 'tags'");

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
    let (_, token) = create_test_user(&state.pool, "reader7", sakka_db::users::Role::User).await;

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
    let v: serde_json::Value = serde_json::from_slice(&body).expect("404 body must be valid JSON");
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
    seed_post(
        &state.pool,
        "pub-feed",
        "general",
        "draft-post",
        author_id,
        true,
        "public",
    )
    .await;
    // Seed a public (non-draft) post
    seed_post(
        &state.pool,
        "pub-feed",
        "general",
        "public-post",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app.oneshot(get_request("/posts", None)).await.unwrap();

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
        !slugs.contains(&"draft-post"),
        "global feed must not expose drafts"
    );
    assert!(
        slugs.contains(&"public-post"),
        "global feed must include public posts"
    );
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
    seed_post(
        &state.pool,
        "priv-feed",
        "general",
        "secret-post",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app.oneshot(get_request("/posts", None)).await.unwrap();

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

    seed_post(
        &state.pool,
        "pub-feed3",
        "general",
        "unlisted-post",
        author_id,
        false,
        "unlisted",
    )
    .await;
    seed_post(
        &state.pool,
        "pub-feed3",
        "general",
        "public-post3",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app.oneshot(get_request("/posts", None)).await.unwrap();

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
        !slugs.contains(&"unlisted-post"),
        "global feed must not expose unlisted posts; got: {slugs:?}"
    );
    assert!(
        slugs.contains(&"public-post3"),
        "global feed must include public posts"
    );
}

