//! HTTP draft actions retain stable refusal codes and character-counted notes.
//! Requests use temporary projects and real credentials, without a running server.
use super::*;
use sakka_db::post_documents::{CreateDocumentRequest, PostDocumentState, SaveMode};

pub(super) async fn fixture() -> (
    TempDir,
    std::sync::Arc<crate::serve::AppState>,
    String,
    PostDocumentState,
) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "draft-actions", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let post = sakka_db::post_documents::create_document(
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
    (tmp, state, token, post)
}

/// Publish `post` at its draft revision and record the publication as
/// built, without running a build, so the post has live version 1.
pub(super) async fn make_live(pool: &sakka_db::Pool, uid: i64, post: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(pool, uid).await;
    let op = sakka_db::publications::posts::enqueue_post(
        pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let sakka_db::publications::Input::Post(input) =
        sakka_db::publications::input(pool, &op).await.unwrap()
    else {
        panic!()
    };
    let generation = uuid::Uuid::new_v4().to_string();
    sakka_db::publications::start(pool, &op.id, &generation)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(pool, Some(&input))
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &generation,
        &overlay,
        &overlay.posts.iter().map(|i| i.post_id.clone()).collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(pool, &generation)
        .await
        .unwrap();
    sakka_db::publications::succeed(pool, &op.id).await.unwrap();
}

#[tokio::test]
async fn unpublish_returns_202_and_live_changed_is_409() {
    let (_tmp, state, token, first) = fixture().await;
    let pool = &state.pool;
    let uid: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='draft-actions'")
        .fetch_one(pool)
        .await
        .unwrap();
    make_live(pool, uid, &first).await;
    let router = crate::api::router(state.clone());
    let uri = format!("/post-documents/{}/unpublish", first.post_id);
    let request = uuid::Uuid::new_v4().to_string();
    let stale = router
        .clone()
        .oneshot(post_request(
            &uri,
            Some(&token),
            serde_json::json!({"requestId":request,"expectedLiveVersion":0}),
        ))
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(stale).await["code"], "live_changed");
    let admitted = router
        .oneshot(post_request(
            &uri,
            Some(&token),
            serde_json::json!({"requestId":request,"expectedLiveVersion":1}),
        ))
        .await
        .unwrap();
    assert_eq!(admitted.status(), StatusCode::ACCEPTED);
    assert_eq!(admitted.headers()["cache-control"], "no-store");
    assert_eq!(json_body(admitted).await["status"], "queued");
}

#[tokio::test]
async fn discard_of_a_draft_only_post_is_409_not_published() {
    let (_tmp, state, token, first) = fixture().await;
    let response = crate::api::router(state)
        .oneshot(post_request(
            &format!("/post-documents/{}/discard", first.post_id),
            Some(&token),
            serde_json::json!({"expectedRevision":first.draft_revision}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(response).await["code"], "not_published");
}

#[tokio::test]
async fn publish_note_over_500_characters_is_refused() {
    let (_tmp, state, token, first) = fixture().await;
    let router = crate::api::router(state);
    let uri = format!("/post-documents/{}/publish", first.post_id);
    let request = uuid::Uuid::new_v4().to_string();
    let refused = router.clone().oneshot(post_request(&uri, Some(&token), serde_json::json!({"expectedRevision":first.draft_revision,"requestId":request,"note":"é".repeat(501)}))).await.unwrap();
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(refused).await["code"], "invalid");
    let accepted = router.oneshot(post_request(&uri, Some(&token), serde_json::json!({"expectedRevision":first.draft_revision,"requestId":request,"note":"é".repeat(500)}))).await.unwrap();
    assert_eq!(accepted.status(), StatusCode::ACCEPTED);
}
