//! Router fixtures for post writes.
use super::*;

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
    let perm = sakka_db::permissions::get(&state.pool, admin_id, "write-test-space-01")
        .await
        .unwrap();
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
        tmp.path()
            .join("content")
            .join("write-test-space-01")
            .join("general"),
    )
    .unwrap();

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
    let perm = sakka_db::permissions::get(&state.pool, admin_id, "write-creator-space")
        .await
        .unwrap();
    assert!(
        perm.is_some(),
        "creator must have auto-granted space-admin row"
    );

    // Verify the admin can use require_space_write (indirectly via DB helper).
    let all_perms = sakka_db::permissions::list_for_user(&state.pool, admin_id)
        .await
        .unwrap();
    assert!(
        sakka_db::permissions::can_write_to_space("admin", &all_perms, "write-creator-space"),
        "creator with space-admin per-space role must pass can_write_to_space"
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
    seed_post(
        &state.pool,
        "po-up",
        "general",
        "the-post",
        author_id,
        false,
        "public",
    )
    .await;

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
    seed_post(
        &state.pool,
        "po-del",
        "general",
        "victim",
        author_id,
        false,
        "public",
    )
    .await;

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
    seed_post(
        &state.pool,
        "po-mv",
        "general",
        "moveable",
        author_id,
        false,
        "public",
    )
    .await;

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

