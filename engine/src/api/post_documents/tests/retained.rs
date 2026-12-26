//! Real Trash/history/export boundaries retain tombstoned managed sources for the owner.
use super::*;
async fn fixture(
    admin: bool,
) -> (
    TempDir,
    std::sync::Arc<crate::serve::AppState>,
    String,
    sakka_db::post_documents::PostDocumentState,
) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "retained-owner",
        if admin {
            sakka_db::users::Role::Admin
        } else {
            sakka_db::users::Role::User
        },
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let doc = sakka_db::post_documents::create_document(
        &state.pool,
        actor.grant(),
        sakka_db::post_documents::CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "general".into(),
            slug: Some("retained".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document,
        },
    )
    .await
    .unwrap();
    sakka_db::post_documents::tombstone_document(&state.pool, actor.grant(), &doc.post_id, "1")
        .await
        .unwrap();
    (tmp, state, token, doc)
}
#[tokio::test]
async fn retained_managed_post_appears_in_owner_trash_and_existing_restore_endpoint_reactivates_uuid()
 {
    let (tmp, state, token, doc) = fixture(true).await;
    let router = crate::api::router(state.clone());
    let response = router
        .clone()
        .oneshot(get_request("/trash", Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let list: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["managedPostId"], doc.post_id);
    assert_eq!(list[0]["revision"], "1");
    assert_eq!(list[0]["title"], "Private");
    assert!(!tmp.path().join(".trash").exists());
    let response = router
        .clone()
        .oneshot(post_request(
            &format!("/post-documents/{}/restore", doc.post_id),
            Some(&token),
            serde_json::json!({"expectedRevision":"1","revision":"1"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let restored: serde_json::Value = serde_json::from_slice(
        &to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(restored["postId"], doc.post_id);
    assert_eq!(restored["draftRevision"], "2");
    assert_eq!(restored["document"]["metadata"]["draft"], true);
    let response = router
        .oneshot(get_request("/trash", Some(&token)))
        .await
        .unwrap();
    let list: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(list, serde_json::json!([]));
}
#[tokio::test]
async fn retained_managed_source_and_bundle_exports_are_owner_scoped_after_delete() {
    let (_tmp, state, token, doc) = fixture(false).await;
    let (_, other) = create_test_user(
        &state.pool,
        "retained-outsider",
        sakka_db::users::Role::User,
    )
    .await;
    let router = crate::api::router(state);
    let response = router
        .clone()
        .oneshot(get_request(
            &format!(
                "/post-documents/{}/export?revision=1&format=source",
                doc.post_id
            ),
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap()
            .as_ref(),
        RAW.as_bytes()
    );
    let response = router
        .clone()
        .oneshot(get_request(
            &format!(
                "/post-documents/{}/export?revision=1&format=bundle",
                doc.post_id
            ),
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = router
        .clone()
        .oneshot(get_request(
            &format!("/post-documents/{}/history", doc.post_id),
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let denied = router
        .oneshot(get_request(
            &format!(
                "/post-documents/{}/export?revision=1&format=source",
                doc.post_id
            ),
            Some(&other),
        ))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn managed_trash_purge_uses_exact_id_and_removes_known_source() {
    let (tmp, state, token, doc) = fixture(true).await;
    let router = crate::api::router(state.clone());
    let uri = format!(
        "/trash/news/general/retained?managedPostId={}&revision=1",
        doc.post_id
    );
    let delete = || {
        Request::builder()
            .method("DELETE")
            .uri(&uri)
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::empty())
            .unwrap()
    };
    let source = tmp.path().join("content/news/general/retained.typ");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, RAW).unwrap();
    assert_eq!(
        router.clone().oneshot(delete()).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(!source.exists());
    let list = router
        .oneshot(get_request("/trash", Some(&token)))
        .await
        .unwrap();
    let rows: serde_json::Value =
        serde_json::from_slice(&to_bytes(list.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(rows, serde_json::json!([]));
}

#[tokio::test]
async fn never_published_draft_can_be_purged_after_http_removal_succeeds() {
    let tmp = TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "never-published-purge-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let doc = sakka_db::post_documents::create_document(
        &state.pool,
        actor.grant(),
        sakka_db::post_documents::CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "general".into(),
            slug: Some("never-published".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document,
        },
    )
    .await
    .unwrap();
    let router = crate::api::router(state.clone());
    let removal_request = serde_json::json!({
        "expectedRevision": "1",
        "requestId": uuid::Uuid::new_v4().to_string()
    });
    let removal = router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/post-documents/{}", doc.post_id))
                .header("content-type", "application/json")
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::from(removal_request.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(removal.status(), StatusCode::ACCEPTED);
    let operation: serde_json::Value =
        serde_json::from_slice(&to_bytes(removal.into_body(), 4096).await.unwrap()).unwrap();
    let operation_id = operation["id"].as_str().unwrap();
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        state.build_queue.build(),
    )
    .await
    .expect("removal build completes")
    .expect("removal build succeeds");
    let status = router
        .clone()
        .oneshot(get_request(
            &format!(
                "/post-documents/{}/publications/{operation_id}",
                doc.post_id
            ),
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status: serde_json::Value =
        serde_json::from_slice(&to_bytes(status.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(status["status"], "succeeded");
    let purge = router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/trash/news/general/never-published?managedPostId={}&revision=1",
                    doc.post_id
                ))
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(purge.status(), StatusCode::OK);
    assert!(
        !tmp.path()
            .join("content/news/general/never-published.typ")
            .exists()
    );
    let retained = router
        .oneshot(get_request("/trash", Some(&token)))
        .await
        .unwrap();
    assert_eq!(retained.status(), StatusCode::OK);
    let rows: serde_json::Value =
        serde_json::from_slice(&to_bytes(retained.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(rows, serde_json::json!([]));
}
#[tokio::test]
async fn retained_trash_prints_deleted_at_as_utc_seconds() {
    let (_tmp, state, token, doc) = fixture(true).await;
    sqlx::query(sakka_db::sq(
        "UPDATE post_document_heads SET deleted_at=1000 WHERE post_id=$1",
    ))
    .bind(&doc.post_id)
    .execute(&state.pool)
    .await
    .unwrap();
    let response = crate::api::router(state)
        .oneshot(get_request("/trash", Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let list: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(list[0]["deleted_at"], "1970-01-01T00:16:40Z");
}

/// A permanent delete that is refused for the removal of the post starts it.
#[tokio::test]
async fn a_purge_that_waits_for_the_removal_requests_its_build() {
    let (_tmp, state, token, doc) = fixture(true).await;
    let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='retained-owner'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &doc.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/trash/news/general/retained?managedPostId={}&revision=1",
                    doc.post_id
                ))
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(response).await["error"],
        "Publication work must finish before purge"
    );
    assert_eq!(state.build_queue.requested(), 1);
}
