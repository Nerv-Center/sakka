//! HTTP answers of the publication status route for callers with and without a grant.
use super::*;
async fn answer(router: &axum::Router, post: &str, operation: &str, token: &str) -> StatusCode {
    router
        .clone()
        .oneshot(get_request(
            &format!("/post-documents/{post}/publications/{operation}"),
            Some(token),
        ))
        .await
        .unwrap()
        .status()
}
async fn set_visibility(pool: &sakka_db::Pool, visibility: &str) {
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET visibility=$1 WHERE slug='news'",
    ))
    .bind(visibility)
    .execute(pool)
    .await
    .unwrap();
}
#[tokio::test]
async fn publication_status_is_404_when_hidden_or_missing_and_403_when_readable() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let pool = &state.pool;
    seed_space(pool, tmp.path(), "news", "public").await;
    let (owner, owner_token) =
        create_test_user(pool, "status-owner", sakka_db::users::Role::User).await;
    grant_space_role(pool, owner, "news", "author").await;
    let (_, stranger_token) =
        create_test_user(pool, "status-stranger", sakka_db::users::Role::User).await;
    let actor = sakka_db::test_support::writer(pool, owner).await;
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let post = sakka_db::post_documents::create_document(
        pool,
        actor.grant(),
        sakka_db::post_documents::CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "general".into(),
            slug: Some("status".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document,
        },
    )
    .await
    .unwrap()
    .post_id;
    let publish = sakka_db::publications::posts::enqueue_post(
        pool,
        actor.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap()
    .id;
    let router = crate::api::router(state.clone());

    assert_eq!(
        answer(&router, &post, &publish, &owner_token).await,
        StatusCode::OK
    );
    assert_eq!(
        answer(&router, &post, &publish, &stranger_token).await,
        StatusCode::FORBIDDEN
    );

    let absent = uuid::Uuid::new_v4().to_string();
    for token in [&owner_token, &stranger_token] {
        assert_eq!(
            answer(&router, &absent, &publish, token).await,
            StatusCode::NOT_FOUND
        );
    }

    set_visibility(pool, "private").await;
    assert_eq!(
        answer(&router, &post, &publish, &owner_token).await,
        StatusCode::OK
    );
    assert_eq!(
        answer(&router, &post, &publish, &stranger_token).await,
        StatusCode::NOT_FOUND
    );
    set_visibility(pool, "public").await;

    // A queued publication would refuse the removal below.
    sakka_db::publications::terminal(pool, &publish, "failed", "Build failed")
        .await
        .unwrap();
    let remove = sakka_db::publications::posts::enqueue_post_removal(
        pool,
        actor.grant(),
        &post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap()
    .id;
    assert_eq!(
        answer(&router, &post, &remove, &owner_token).await,
        StatusCode::OK
    );
    assert_eq!(
        answer(&router, &post, &remove, &stranger_token).await,
        StatusCode::FORBIDDEN
    );
    set_visibility(pool, "private").await;
    assert_eq!(
        answer(&router, &post, &remove, &owner_token).await,
        StatusCode::OK
    );
    assert_eq!(
        answer(&router, &post, &remove, &stranger_token).await,
        StatusCode::NOT_FOUND
    );
}
