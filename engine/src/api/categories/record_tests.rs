//! Authenticated category routes move records and temporary content files together.
//! Fixtures promote real export receipts without invoking the compiler.
use crate::api::rbac_http_test::{create_test_user, make_state, seed_space};
use crate::serve::AppState;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::Response,
};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{self, CreateDocumentRequest, PostDocumentState};
use std::{collections::BTreeSet, sync::Arc};
use tempfile::TempDir;
use tower::ServiceExt;

async fn fixture(
    tmp: &TempDir,
    published: bool,
) -> (Arc<AppState>, i64, String, PostDocumentState) {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&state.pool)
        .await
        .unwrap();
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::permissions::set(&state.pool, owner, "news", "author")
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let first = post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("entry".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-11-13'\n---\nBody".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news/articles")).unwrap();
    if published {
        publish_record(&state, owner, &first).await;
    }
    (state, owner, token, first)
}

async fn publish_record(state: &AppState, owner: i64, first: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let op = sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    finish_operation(state, &op, Some(&input)).await;
    std::fs::write(
        state.project_dir.join("content/news/articles/entry.typ"),
        input.envelope.raw(),
    )
    .unwrap();
}

async fn finish_operation(
    state: &AppState,
    op: &sakka_db::publications::Operation,
    input: Option<&PublishedPostInput>,
) {
    sakka_db::publications::start(&state.pool, &op.id, &op.id)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, input)
        .await
        .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &op.id,
        &overlay,
        &overlay
            .posts
            .iter()
            .map(|i| i.post_id.clone())
            .collect::<BTreeSet<_>>(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(&state.pool, &op.id)
        .await
        .unwrap();
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    sakka_db::post_exports::retain_active(&state.pool, Some(&op.id))
        .await
        .unwrap();
}

fn request(method: &str, token: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri("/spaces/news/categories/articles")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn json(response: Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

async fn assert_address(
    state: &AppState,
    first: &PostDocumentState,
    category: &str,
    published: bool,
) {
    let head: (String, String, String) =
        sqlx::query_as("SELECT space,category,slug FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(head, ("news".into(), category.into(), "entry".into()));
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT category FROM posts WHERE space='news' AND slug='entry'")
            .fetch_all(&state.pool)
            .await
            .unwrap();
    assert_eq!(rows, vec![category]);
    if published {
        let source: (String, String) = sqlx::query_as(
            "SELECT category,input_json FROM post_published_sources WHERE post_id=$1",
        )
        .bind(&first.post_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(source.0, category);
        let input: PublishedPostInput = serde_json::from_str(&source.1).unwrap();
        assert_eq!(input.location.category, category);
    }
}

#[tokio::test]
async fn deleting_a_category_moves_draft_only_records_to_general() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, false).await;
    assert!(!tmp.path().join("content/news/articles/entry.typ").exists());
    let raw = "---\ntitle='Legacy'\ndate='2026-11-13'\n---\nLegacy body";
    std::fs::write(tmp.path().join("content/news/articles/legacy.typ"), raw).unwrap();
    let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
        .unwrap()
        .0;
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::row_from_fm(
            "news",
            "articles",
            "legacy",
            &fm,
            &tmp.path().join("content/news/articles/legacy.typ"),
            None,
        ),
    )
    .await
    .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", &token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["moved_to_general"], 2);
    assert_eq!(body["moved_to_target"], 0);
    assert_address(&state, &first, "general", false).await;
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("content/news/general/legacy.typ")).unwrap(),
        raw
    );
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn deleting_a_category_moves_a_published_record_with_its_file() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, true).await;
    let original = std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", &token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["moved_to_general"], 1);
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/general/entry.typ")).unwrap(),
        original
    );
    assert!(!tmp.path().join("content/news/articles").exists());
    assert_address(&state, &first, "general", true).await;
}

#[tokio::test]
async fn deleting_a_category_moves_a_trashed_record_to_general() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, true).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let op = sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    finish_operation(&state, &op, None).await;
    std::fs::remove_file(tmp.path().join("content/news/articles/entry.typ")).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", &token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let head: (String, Option<i64>) =
        sqlx::query_as("SELECT category,deleted_at FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(head.0, "general");
    assert!(head.1.is_some());
    assert!(
        sakka_db::content_references::owned(
            &state.pool,
            "post",
            "news",
            "general",
            "entry",
            sakka_db::content_references::ReferenceState::Trashed
        )
        .await
        .unwrap()
        .is_some()
    );
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn deleting_a_category_into_another_space_refuses_for_records() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, true).await;
    seed_space(&state.pool, tmp.path(), "other", "public").await;
    sakka_db::permissions::set(&state.pool, owner, "other", "author")
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('other','general','General')")
        .execute(&state.pool)
        .await
        .unwrap();
    let original = std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap();
    let response = crate::api::router(state.clone()).oneshot(request("DELETE", &token, serde_json::json!({"selected_posts":["entry"], "target_space":"other", "target_category":"general"}))).await.unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "Post 'entry' cannot move to another space");
    assert!(
        sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert_address(&state, &first, "articles", true).await;
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap(),
        original
    );
    assert!(!tmp.path().join("content/other/general/entry.typ").exists());
}

#[tokio::test]
async fn renaming_a_category_carries_its_records() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, true).await;
    let original = std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request(
            "PUT",
            &token,
            serde_json::json!({"name":"Stories"}),
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_address(&state, &first, "stories", true).await;
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/stories/entry.typ")).unwrap(),
        original
    );
    assert!(!tmp.path().join("content/news/articles").exists());
}

#[tokio::test]
async fn renaming_a_category_while_a_post_is_publishing_is_409() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, true).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let original = std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request(
            "PUT",
            &token,
            serde_json::json!({"name":"Stories"}),
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        "A post in this category is being published. Try again in a moment."
    );
    assert_address(&state, &first, "articles", true).await;
    assert!(
        sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "stories")
            .await
            .unwrap()
    );
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap(),
        original
    );
    assert!(!tmp.path().join("content/news/stories").exists());
}
