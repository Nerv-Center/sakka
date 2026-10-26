//! Router fixtures for management lists.
use super::*;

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
    let (_, token) = create_test_user(&state.pool, "sp-user1", sakka_db::users::Role::User).await;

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

    seed_post(
        &state.pool,
        "sp-priv-read",
        "general",
        "published-1",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/spaces/sp-priv-read/posts",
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

    seed_post(
        &state.pool,
        "sp-draft",
        "general",
        "my-draft",
        author_id,
        true,
        "public",
    )
    .await;
    seed_post(
        &state.pool,
        "sp-draft",
        "general",
        "my-published",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-draft/posts", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let arr = posts.as_array().unwrap();

    let draft = arr
        .iter()
        .find(|p| p["slug"] == "my-draft")
        .expect("author must see their own draft in the per-space list");
    assert_eq!(
        draft["draft"],
        serde_json::json!(true),
        "draft field must be present and true for a draft post"
    );

    let published = arr
        .iter()
        .find(|p| p["slug"] == "my-published")
        .expect("published post must be present");
    assert_eq!(
        published["draft"],
        serde_json::json!(false),
        "draft field must be present and false for a published post"
    );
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

    seed_post(
        &state.pool,
        "sp-noleak",
        "general",
        "authors-draft",
        author_id,
        true,
        "private",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/spaces/sp-noleak/posts", Some(&reader_token)))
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
        .oneshot(get_request(
            "/spaces/sp-admin-norole/posts",
            Some(&admin_token),
        ))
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

    seed_post(
        &state.pool,
        "rd-multi-a",
        "general",
        "draft-in-a",
        author_id,
        true,
        "public",
    )
    .await;
    seed_post(
        &state.pool,
        "rd-multi-b",
        "general",
        "draft-in-b",
        author_id,
        true,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let arr = posts.as_array().unwrap();

    let in_a = arr
        .iter()
        .any(|p| p["slug"] == "draft-in-a" && p["space"] == "rd-multi-a");
    let in_b = arr
        .iter()
        .any(|p| p["slug"] == "draft-in-b" && p["space"] == "rd-multi-b");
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
    seed_post(
        &state.pool,
        "rd-noleak",
        "general",
        "others-draft",
        author_id,
        true,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&caller_token)))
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

    seed_post(
        &state.pool,
        "rd-priv-out",
        "general",
        "private-space-post",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&caller_token)))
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

    seed_post(
        &state.pool,
        "rd-priv-in",
        "general",
        "joined-private-post",
        author_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let resp = app
        .oneshot(get_request("/posts/readable", Some(&reader_token)))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let posts: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let found = posts
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["slug"] == "joined-private-post" && p["space"] == "rd-priv-in");
    assert!(
        found,
        "member of a private space must see its published content in the cross-space list"
    );
}

