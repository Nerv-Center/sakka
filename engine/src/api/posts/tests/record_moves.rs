//! Router-level record moves exercise file transactions, identity and access.
//! Fixtures promote database export receipts without running the compiler.
use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state, post_request, seed_space,
};
use crate::serve::AppState;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::Response,
};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{self, CreateDocumentRequest, PostDocumentState, PostLocation};
use std::{collections::BTreeSet, sync::Arc};
use tempfile::TempDir;
use tower::ServiceExt;

mod withdrawn;

async fn create_record(state: &AppState, owner: i64, slug: &str) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "general".into(),
            slug: Some(slug.into()),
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
    .unwrap()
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
    sakka_db::publications::start(&state.pool, &op.id, &op.id)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, Some(&input))
        .await
        .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &op.id,
        &overlay,
        &BTreeSet::from([first.post_id.clone()]),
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
    std::fs::create_dir_all(
        state
            .project_dir
            .join("content")
            .join(&first.location.space)
            .join(&first.location.category),
    )
    .unwrap();
    std::fs::write(
        state
            .project_dir
            .join("content")
            .join(&first.location.space)
            .join(&first.location.category)
            .join(format!("{}.typ", first.location.slug)),
        input.envelope.raw(),
    )
    .unwrap();
}

async fn fixture(
    tmp: &TempDir,
    visibility: &str,
    published: bool,
) -> (Arc<AppState>, i64, String, PostDocumentState) {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", visibility).await;
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    let first = create_record(&state, owner, "entry").await;
    if published {
        publish_record(&state, owner, &first).await;
    }
    (state, owner, token, first)
}

fn location_request(token: &str, first: &PostDocumentState, slug: &str) -> Request<Body> {
    Request::builder().method("PUT").uri(format!("/post-documents/{}/location",first.post_id))
        .header("content-type","application/json").header("cookie",format!("sakka_session={token}"))
        .body(Body::from(serde_json::json!({"expectedRevision":first.draft_revision,"category":"general","slug":slug}).to_string())).unwrap()
}

async fn json(response: Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

async fn assert_address(
    state: &AppState,
    first: &PostDocumentState,
    at: &PostLocation,
    published: bool,
) {
    let head: (String, String, String) =
        sqlx::query_as("SELECT space,category,slug FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(
        head,
        (at.space.clone(), at.category.clone(), at.slug.clone())
    );
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT space,category,slug FROM posts WHERE author_id=$1 AND title='Entry'",
    )
    .bind(
        sqlx::query_scalar::<_, i64>("SELECT owner_id FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap(),
    )
    .fetch_all(&state.pool)
    .await
    .unwrap();
    assert!(rows.contains(&(at.space.clone(), at.category.clone(), at.slug.clone())));
    if *at != first.location {
        let old: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
        )
        .bind(&first.location.space)
        .bind(&first.location.category)
        .bind(&first.location.slug)
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(old, 0);
    }
    if published {
        let live: (String, String, String) = sqlx::query_as(
            "SELECT space,category,slug FROM post_published_sources WHERE post_id=$1",
        )
        .bind(&first.post_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(live, head);
        assert!(
            state
                .project_dir
                .join("content")
                .join(&at.space)
                .join(&at.category)
                .join(format!("{}.typ", at.slug))
                .is_file()
        );
    }
}

#[tokio::test]
async fn legacy_move_of_a_published_record_moves_the_file_and_commits() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, "public", true).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','extra','Extra')")
        .execute(&state.pool)
        .await
        .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news/extra")).unwrap();
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&state.pool)
        .await
        .unwrap();
    crate::api::commit_to_space(
        &state.pool,
        &state.commit_queue,
        "news",
        vec!["content/news/general/entry.typ".into()],
        "Publish news/general/entry".into(),
    )
    .await;
    let response = crate::api::router(state.clone())
        .oneshot(post_request(
            "/spaces/news/general/posts/entry/move",
            Some(&token),
            serde_json::json!({"target_space":"news","target_category":"extra"}),
        ))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        json(response).await
    );
    let to = PostLocation {
        category: "extra".into(),
        ..first.location.clone()
    };
    assert_address(&state, &first, &to, true).await;
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
    let history =
        sakka_git::codename_file_history(tmp.path(), "mirror", "news/extra/entry.typ", 10).unwrap();
    assert!(
        history[0].message.starts_with("Move "),
        "{}",
        history[0].message
    );
}

#[tokio::test]
async fn document_location_put_moves_the_live_file_at_once() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, "public", true).await;
    let response = crate::api::router(state.clone())
        .oneshot(location_request(&token, &first, "moved"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert!(
        tmp.path().join("content/news/general/moved.typ").is_file(),
        "live file was not moved"
    );
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
    assert_eq!(body["location"]["slug"], "moved");
    assert_eq!(body["draftRevision"], first.draft_revision);
    assert_address(
        &state,
        &first,
        &PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
        true,
    )
    .await;
}

#[tokio::test]
async fn document_location_put_of_a_never_published_post_moves_its_row() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, "public", false).await;
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
    let response = crate::api::router(state.clone())
        .oneshot(location_request(&token, &first, "moved"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["draftRevision"], first.draft_revision);
    assert_address(
        &state,
        &first,
        &PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
        false,
    )
    .await;
    assert!(!tmp.path().join("content/news/general/moved.typ").exists());
}

#[tokio::test]
async fn document_location_put_onto_a_taken_address_is_409_address_in_use() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    create_record(&state, owner, "taken").await;
    let response = crate::api::router(state.clone())
        .oneshot(location_request(&token, &first, "taken"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["code"], "address_in_use");
    assert_address(&state, &first, &first.location, true).await;
}

async fn refused_move(visibility: &str, role: Option<&str>, status: StatusCode) {
    let tmp = TempDir::new().unwrap();
    let (state, _, _, first) = fixture(&tmp, visibility, true).await;
    let (other, token) = create_test_user(&state.pool, "other", sakka_db::users::Role::User).await;
    if let Some(role) = role {
        grant_space_role(&state.pool, other, "news", role).await;
    }
    let response = crate::api::router(state.clone())
        .oneshot(location_request(&token, &first, "moved"))
        .await
        .unwrap();
    assert_eq!(response.status(), status);
    assert_address(&state, &first, &first.location, true).await;
    assert!(!tmp.path().join("content/news/general/moved.typ").exists());
}

#[tokio::test]
async fn moving_another_authors_record_is_refused() {
    refused_move("public", Some("author"), StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn moving_a_record_without_write_access_is_refused() {
    refused_move("public", Some("reader"), StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn moving_a_record_in_a_private_space_without_a_grant_is_hidden() {
    refused_move("private", None, StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn moving_a_record_to_a_name_the_renderer_rejects_is_refused() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, "public", false).await;
    let router = crate::api::router(state.clone());
    for slug in [
        "s".repeat(252),
        "s".repeat(97),
        "a:b".into(),
        "v1.0".into(),
        "CON".into(),
    ] {
        let response = router
            .clone()
            .oneshot(location_request(&token, &first, &slug))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{slug}");
        assert_address(&state, &first, &first.location, false).await;
    }
    let slug = "s".repeat(96);
    let response = router
        .oneshot(location_request(&token, &first, &slug))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_address(
        &state,
        &first,
        &PostLocation {
            slug,
            ..first.location.clone()
        },
        false,
    )
    .await;
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
}

#[tokio::test]
async fn document_location_put_onto_a_published_post_is_409_address_in_use() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let taken = create_record(&state, owner, "taken").await;
    publish_record(&state, owner, &taken).await;
    let original = std::fs::read(tmp.path().join("content/news/general/entry.typ")).unwrap();
    let target = std::fs::read(tmp.path().join("content/news/general/taken.typ")).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(location_request(&token, &first, "taken"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["code"], "address_in_use");
    assert_address(&state, &first, &first.location, true).await;
    assert_address(&state, &taken, &taken.location, true).await;
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/general/entry.typ")).unwrap(),
        original
    );
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/general/taken.typ")).unwrap(),
        target
    );
}

#[tokio::test]
async fn legacy_move_of_another_authors_record_is_refused() {
    let tmp = TempDir::new().unwrap();
    let (state, _, _, first) = fixture(&tmp, "public", true).await;
    let (other, token) =
        create_test_user(&state.pool, "other-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, other, "news", "author").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','extra','Extra')")
        .execute(&state.pool)
        .await
        .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news/extra")).unwrap();
    let before = std::fs::read(tmp.path().join("content/news/general/entry.typ")).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(post_request(
            "/spaces/news/general/posts/entry/move",
            Some(&token),
            serde_json::json!({"target_space":"news","target_category":"extra"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_address(&state, &first, &first.location, true).await;
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/general/entry.typ")).unwrap(),
        before
    );
    assert!(!tmp.path().join("content/news/extra/entry.typ").exists());
}
