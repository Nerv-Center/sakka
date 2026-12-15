//! Draft shares respect credential revocation and atomic source publication.

use super::*;
use axum::body::Bytes;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

async fn publication_rename_rollback(commit_failure: bool) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "share-rename", "public").await;
    let (author_id, author_token) = create_test_user(
        &state.pool,
        "share-rename-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (reader_id, _) = create_test_user(
        &state.pool,
        "share-rename-reader",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, author_id, "share-rename", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "share-rename",
        "general",
        "private-draft",
        author_id,
        true,
        "private",
    )
    .await;
    sakka_db::post_shares::add(
        &state.pool,
        "share-rename",
        "general",
        "private-draft",
        reader_id,
    )
    .await
    .unwrap();
    let directory = tmp.path().join("content/share-rename/general");
    let original = directory.join("private-draft.typ");
    let before = std::fs::read(&original).unwrap();
    if commit_failure {
        crate::mutation_store::test_support::fail_file_commits(&state.pool).await;
    } else {
        sakka_db::test_support::reject_write(&state.pool, "post_shares", "DELETE").await;
    }
    let response = router(state.clone())
        .oneshot(put_request(
            "/spaces/share-rename/general/posts/private-draft",
            Some(&author_token),
            serde_json::json!({"draft": false, "slug": "published-name"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(std::fs::read(&original).unwrap(), before);
    assert!(!directory.join("published-name.typ").exists());
    assert!(
        sakka_db::posts::find_post_metadata(
            &state.pool,
            "share-rename",
            "general",
            "private-draft"
        )
        .await
        .unwrap()
        .unwrap()
        .draft
    );
    assert!(
        sakka_db::posts::find_post_metadata(
            &state.pool,
            "share-rename",
            "general",
            "published-name"
        )
        .await
        .unwrap()
        .is_none()
    );
    assert!(
        sakka_db::post_shares::is_shared_with(
            &state.pool,
            "share-rename",
            "general",
            "private-draft",
            reader_id,
        )
        .await
        .unwrap()
    );
    if commit_failure {
        let invalid_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fs_http_child")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        assert_eq!(invalid_rows, 0);
    }
}

#[tokio::test]
async fn publish_and_rename_rolls_back_when_share_revocation_fails() {
    publication_rename_rollback(false).await;
}

#[tokio::test]
async fn publish_and_rename_retains_shares_when_sql_commit_fails() {
    publication_rename_rollback(true).await;
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, std::task::Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

#[tokio::test]
async fn held_share_cannot_grant_draft_after_author_changes_password() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "held-share", "public").await;
    let (author_id, session) = create_test_user(
        &state.pool,
        "held-share-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (target_id, _) = create_test_user(
        &state.pool,
        "held-share-target",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, author_id, "held-share", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-share",
        "general",
        "private-draft",
        author_id,
        true,
        "private",
    )
    .await;
    let app = router(state.clone());

    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held_request = Request::builder()
        .method("POST")
        .uri("/spaces/held-share/general/posts/private-draft/shares")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("share request reached body extraction");

    let changed = app
        .clone()
        .oneshot(put_request(
            "/auth/password",
            Some(&session),
            serde_json::json!({
                "current": "test-password-xyz",
                "new": "Synthetic-New-Share-Password-3928!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .oneshot(post_request(
            "/spaces/held-share/general/posts/private-draft/shares",
            Some(&session),
            serde_json::json!({ "username": "held-share-target" }),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);

    tx.send(Ok(Bytes::from_static(
        b"\"username\":\"held-share-target\"}",
    )))
    .await
    .unwrap();
    drop(tx);
    let response = held.await.unwrap();
    eprintln!(
        "held share status after password revocation: {}",
        response.status()
    );
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(
        !sakka_db::post_shares::is_shared_with(
            &state.pool,
            "held-share",
            "general",
            "private-draft",
            target_id,
        )
        .await
        .unwrap()
    );
}

#[tokio::test]
async fn publish_rolls_back_when_draft_share_revocation_fails() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "publish-rollback", "public").await;
    let (author_id, author_token) = create_test_user(
        &state.pool,
        "publish-rollback-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (reader_id, _) = create_test_user(
        &state.pool,
        "publish-rollback-reader",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, author_id, "publish-rollback", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "publish-rollback",
        "general",
        "private-draft",
        author_id,
        true,
        "private",
    )
    .await;
    sakka_db::post_shares::add(
        &state.pool,
        "publish-rollback",
        "general",
        "private-draft",
        reader_id,
    )
    .await
    .unwrap();
    sakka_db::test_support::reject_write(&state.pool, "post_shares", "DELETE").await;

    let response = router(state.clone())
        .oneshot(put_request(
            "/spaces/publish-rollback/general/posts/private-draft",
            Some(&author_token),
            serde_json::json!({ "draft": false }),
        ))
        .await
        .unwrap();
    assert!(
        !response.status().is_success(),
        "publish must fail if share revocation fails"
    );
    let post = sakka_db::posts::find_post_metadata(
        &state.pool,
        "publish-rollback",
        "general",
        "private-draft",
    )
    .await
    .unwrap()
    .unwrap();
    assert!(post.draft, "database publication must roll back");
    let source = std::fs::read_to_string(
        tmp.path()
            .join("content/publish-rollback/general/private-draft.typ"),
    )
    .unwrap();
    assert!(
        source.contains("draft = true"),
        "source publication must roll back"
    );
    assert!(
        sakka_db::post_shares::is_shared_with(
            &state.pool,
            "publish-rollback",
            "general",
            "private-draft",
            reader_id,
        )
        .await
        .unwrap()
    );
}

#[tokio::test]
async fn stale_draft_share_does_not_grant_published_private_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "stale-share", "public").await;
    let (author_id, _) = create_test_user(
        &state.pool,
        "stale-share-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (reader_id, reader_token) = create_test_user(
        &state.pool,
        "stale-share-reader",
        sakka_db::users::Role::User,
    )
    .await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "stale-share",
        "general",
        "private-post",
        author_id,
        false,
        "private",
    )
    .await;
    // Model a row left by an older publish path that ignored revocation errors.
    sakka_db::post_shares::add(
        &state.pool,
        "stale-share",
        "general",
        "private-post",
        reader_id,
    )
    .await
    .unwrap();

    let app = router(state.clone());
    let response = app
        .clone()
        .oneshot(get_request(
            "/spaces/stale-share/general/posts/private-post",
            Some(&reader_token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let contributors = app
        .oneshot(get_request(
            "/spaces/stale-share/general/posts/private-post/contributors",
            Some(&reader_token),
        ))
        .await
        .unwrap();
    assert_eq!(contributors.status(), StatusCode::NOT_FOUND);
    assert!(
        sakka_db::posts::list_readable(&state.pool, reader_id, 10, 0)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        sakka_db::post_shares::shared_keys_for_user(&state.pool, "stale-share", reader_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        sakka_db::posts::list_discoverable_in_space(&state.pool, "stale-share", reader_id, 10, 0,)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        sakka_db::post_documents::list_management_posts(
            &state.pool,
            &sakka_db::post_documents::DocumentReader::new(reader_id),
            None,
            10,
            0,
        )
        .await
        .unwrap()
        .is_empty()
    );
}

#[tokio::test]
async fn publishing_a_draft_revokes_its_reader_share() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "publish-shares", "public").await;
    let (author_id, author_token) = create_test_user(
        &state.pool,
        "publish-shares-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (reader_id, _) = create_test_user(
        &state.pool,
        "publish-shares-reader",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, author_id, "publish-shares", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "publish-shares",
        "general",
        "private-draft",
        author_id,
        true,
        "private",
    )
    .await;
    sakka_db::post_shares::add(
        &state.pool,
        "publish-shares",
        "general",
        "private-draft",
        reader_id,
    )
    .await
    .unwrap();

    let response = router(state.clone())
        .oneshot(put_request(
            "/spaces/publish-shares/general/posts/private-draft",
            Some(&author_token),
            serde_json::json!({ "draft": false }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !sakka_db::post_shares::is_shared_with(
            &state.pool,
            "publish-shares",
            "general",
            "private-draft",
            reader_id,
        )
        .await
        .unwrap()
    );
    assert!(
        !sakka_db::posts::find_post_metadata(
            &state.pool,
            "publish-shares",
            "general",
            "private-draft",
        )
        .await
        .unwrap()
        .unwrap()
        .draft
    );
}
