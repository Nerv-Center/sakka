//! The count the delete dialog shows equals what the delete then moves.

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_documents::{self, CreateDocumentRequest};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::categories::record_tests::{finish_operation, fixture};
use crate::api::categories::{BatchLimits, set_test_limits};
use crate::api::rbac_http_test::{create_test_user, get_request, grant_space_role};
use crate::serve::AppState;

const COUNT: &str = "/spaces/news/categories/articles/deletion/count";

async fn send(
    state: &std::sync::Arc<AppState>,
    request: Request<Body>,
) -> (StatusCode, serde_json::Value) {
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

/// Another writer's draft that was never published: it has no file.
async fn draft_of_another_writer(state: &AppState) {
    let (other, _) = create_test_user(&state.pool, "other", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, other, "news", "author").await;
    let actor = sakka_db::test_support::writer(&state.pool, other).await;
    post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("plans".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Plans'\ndate='2026-11-14'\n---\nNot ready".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn the_count_splits_what_the_delete_moves_into_posts_and_drafts() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, token, _entry) = fixture(&tmp, true).await;
    draft_of_another_writer(&state).await;
    let folder = tmp.path().join("content/news/articles");
    std::fs::write(
        folder.join("plain.typ"),
        "---\ntitle='Plain'\ndate='2026-11-15'\n---\nA file",
    )
    .unwrap();
    std::fs::write(
        folder.join("notes.typ"),
        "---\ntitle='Notes'\ndate='2026-11-16'\ndraft=true\n---\nA draft file",
    )
    .unwrap();

    let (status, body) = send(&state, get_request(COUNT, Some(&token))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, serde_json::json!({"posts": 2, "drafts": 2}));

    // An author of the space gets the same count, other writers' drafts
    // included.
    let (author, author_token) =
        create_test_user(&state.pool, "author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author, "news", "author").await;
    let (status, body) = send(&state, get_request(COUNT, Some(&author_token))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, serde_json::json!({"posts": 2, "drafts": 2}));

    // The test reads the delete's own answer, so a slow disk must not leave
    // part of it for a second batch.
    set_test_limits(
        &state.project_dir,
        BatchLimits {
            time: std::time::Duration::from_secs(3600),
            ..BatchLimits::DEFAULT
        },
    );
    let delete = Request::builder()
        .method("DELETE")
        .uri("/spaces/news/categories/articles")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::from("{}"))
        .unwrap();
    let (status, body) = send(&state, delete).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["moved_to_general"], 4);
}

/// A post in the trash moves with the category as a record and is not one of
/// its posts.
#[tokio::test]
async fn a_trashed_post_is_not_counted() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, entry) = fixture(&tmp, true).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let removal = sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &entry.post_id,
        &entry.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    finish_operation(&state, &removal, None).await;
    std::fs::remove_file(tmp.path().join("content/news/articles/entry.typ")).unwrap();

    let (status, body) = send(&state, get_request(COUNT, Some(&token))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, serde_json::json!({"posts": 0, "drafts": 0}));
}

/// The count names how many drafts other writers have, so readers get none.
#[tokio::test]
async fn a_reader_of_the_space_gets_no_count() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, _token, _entry) = fixture(&tmp, true).await;
    let (reader, token) =
        create_test_user(&state.pool, "reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader, "news", "reader").await;

    let (status, body) = send(&state, get_request(COUNT, Some(&token))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}
