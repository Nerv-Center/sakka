//! HTTP shapes of the version reads and the one-source rule of restore.
use super::*;
use sakka_db::post_documents::{self as store, CreateDocumentRequest, PostDocumentState, SaveMode};
use serde_json::json;

async fn fixture() -> (
    TempDir,
    std::sync::Arc<crate::serve::AppState>,
    String,
    PostDocumentState,
) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(&state.pool, "versions", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let first = store::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: SaveMode::default(),
            space: "news".into(),
            category: "general".into(),
            slug: Some("entry".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
                .unwrap()
                .draft(),
        },
    )
    .await
    .unwrap();
    let op = sakka_db::publications::posts::enqueue_post_with(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        sakka_db::publications::posts::PublishOptions {
            note: Some("Fixed the date"),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let sakka_db::publications::Input::Post(input) =
        sakka_db::publications::input(&state.pool, &op)
            .await
            .unwrap()
    else {
        panic!()
    };
    let generation = uuid::Uuid::new_v4().to_string();
    sakka_db::publications::start(&state.pool, &op.id, &generation)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, Some(&input))
        .await
        .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &generation,
        &overlay,
        &overlay.posts.iter().map(|i| i.post_id.clone()).collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(&state.pool, &generation)
        .await
        .unwrap();
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    let mut document = first.document.clone();
    document.body = "Later draft".into();
    let saved = store::save_document(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    (tmp, state, token, saved)
}

#[tokio::test]
async fn versions_routes_return_the_contract_shapes() {
    let (_tmp, state, token, post) = fixture().await;
    let uid: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='versions'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let slots = store::list_slots(&state.pool, &store::DocumentReader::new(uid), &post.post_id)
        .await
        .unwrap();
    let router = crate::api::router(state);
    let path = format!("/post-documents/{}", post.post_id);
    let response = router
        .clone()
        .oneshot(get_request(&format!("{path}/versions"), Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = json_body(response).await;
    for key in ["published", "publishedTotal", "drafts"] {
        assert!(body.get(key).is_some(), "{key}");
    }
    let published = &body["published"][0];
    for key in [
        "version",
        "revision",
        "origin",
        "draft",
        "publishedAt",
        "publishedBy",
        "note",
        "live",
    ] {
        assert!(published.get(key).is_some(), "{key}");
    }
    assert_eq!(published["note"], "Fixed the date");
    assert_eq!(published["origin"], "editor");
    for key in ["slot", "revision", "kept", "savedAt", "savedBy", "current"] {
        assert!(body["drafts"][0].get(key).is_some(), "{key}");
    }
    for suffix in [
        "versions/published/1".to_owned(),
        format!("versions/drafts/{}", slots.last().unwrap().slot),
    ] {
        let response = router
            .clone()
            .oneshot(get_request(&format!("{path}/{suffix}"), Some(&token)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body = json_body(response).await;
        for key in ["source", "previousSource"] {
            assert!(body.get(key).is_some(), "{key}");
        }
    }
    let response = router
        .clone()
        .oneshot(get_request(&format!("{path}/live"), Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = json_body(response).await;
    for key in [
        "draftSource",
        "liveSource",
        "baseSource",
        "liveVersion",
        "baseVersion",
        "liveChanged",
    ] {
        assert!(body.get(key).is_some(), "{key}");
    }
    for suffix in [
        "versions/published/abc",
        "versions/published/01",
        "versions/published/0",
        "versions/drafts/abc",
        "versions/drafts/01",
        "versions/drafts/0",
    ] {
        let response = router
            .clone()
            .oneshot(get_request(&format!("{path}/{suffix}"), Some(&token)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json_body(response).await["code"], "invalid");
    }
}

#[tokio::test]
async fn restore_needs_exactly_one_source() {
    let (_tmp, state, token, post) = fixture().await;
    let router = crate::api::router(state);
    let uri = format!("/post-documents/{}/restore", post.post_id);
    for body in [
        json!({"expectedRevision": post.draft_revision}),
        json!({"expectedRevision": post.draft_revision, "revision": "1", "publishedVersion": 1}),
    ] {
        let response = router
            .clone()
            .oneshot(post_request(&uri, Some(&token), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json_body(response).await["code"], "invalid");
    }
    let response = router
        .oneshot(post_request(
            &uri,
            Some(&token),
            json!({"expectedRevision": post.draft_revision, "publishedVersion": 1}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_ne!(
        json_body(response).await["draftRevision"],
        post.draft_revision
    );
}
