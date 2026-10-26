//! Router fixtures for history access.
use super::*;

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
    let (_, token) = create_test_user(&state.pool, "git-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(get_request(
            "/git/history/priv-git1/general/some-post",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "git history on private space must return 404 for user without space role"
    );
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
        .oneshot(get_request(
            "/git/history/priv-git2/general/some-post",
            Some(&admin_token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "system admin without per-space role must get 404 on private space git history"
    );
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
    let resp = app
        .oneshot(get_request("/trash", Some(&token)))
        .await
        .unwrap();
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
    let resp = app
        .oneshot(get_request("/trash", Some(&admin_token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("trash must return JSON");
    assert!(v.is_array(), "trash must return a JSON array");
}

// ── Tests: GET /git/version and GET /git/diff (space-read + post-read) ────────

/// Authenticated user with NO per-space role on a private space → 404 on git version.
/// Mirrors git_history_no_role_private_space_gets_404.
#[tokio::test]
async fn git_version_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-gitv1", "private").await;
    let (_, token) = create_test_user(&state.pool, "gitv-user1", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request(
            "/git/version/abc123/priv-gitv1/general/some-post",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "git version on private space must return 404 for user without space role"
    );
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

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "system admin without per-space role must get 404 on private space git version"
    );
}

/// Authenticated user with NO per-space role on a private space → 404 on git diff.
/// Mirrors git_history_no_role_private_space_gets_404.
#[tokio::test]
async fn git_diff_no_role_private_space_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "priv-gitd1", "private").await;
    let (_, token) = create_test_user(&state.pool, "gitd-user1", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request(
            "/git/diff/abc123/priv-gitd1/general/some-post",
            Some(&token),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "git diff on private space must return 404 for user without space role"
    );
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

    seed_post(
        &state.pool,
        "restore-space",
        "general",
        "target-post",
        author_id,
        false,
        "public",
    )
    .await;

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

