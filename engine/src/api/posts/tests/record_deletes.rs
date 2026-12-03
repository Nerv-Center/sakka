//! Router-level record deletion checks guarded admission and hash-checked file
//! cleanup. Fixtures finish real export receipts without invoking the compiler.
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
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

async fn fixture(tmp: &TempDir) -> (Arc<AppState>, i64, String, PostDocumentState, String) {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let first = post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "general".into(),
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
    let op = sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    sakka_db::publications::start(&state.pool, &op.id, "published")
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, Some(&input))
        .await
        .unwrap();
    finish_generation(&state, "published", &overlay).await;
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    (state, owner, token, first, input.envelope.raw().into())
}

async fn finish_generation(
    state: &AppState,
    generation: &str,
    overlay: &sakka_content::content::published_inputs::PublishedInputOverlay,
) {
    let exported = overlay
        .posts
        .iter()
        .map(|p| p.post_id.clone())
        .collect::<BTreeSet<_>>();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(&mut tx, generation, overlay, &exported)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(&state.pool, generation)
        .await
        .unwrap();
}

async fn remove_and_finish(state: &AppState, owner: i64, first: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let op = sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    sakka_db::publications::start(&state.pool, &op.id, "removed")
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, None)
        .await
        .unwrap();
    finish_generation(state, "removed", &overlay).await;
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    sakka_db::post_exports::retain_active(&state.pool, Some("removed"))
        .await
        .unwrap();
}

fn delete_request(token: &str, path: &str) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(path)
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::empty())
        .unwrap()
}

async fn json(response: Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

#[tokio::test]
async fn deleting_a_record_through_the_posts_route_queues_its_removal() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first, _) = fixture(&tmp).await;
    let response = crate::api::router(state.clone())
        .oneshot(delete_request(&token, "/spaces/news/general/posts/entry"))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        json(response).await
    );
    // The delete wakes the background builder, which claims the removal at
    // once: queued, then building, then failed, because a site build cannot
    // complete in this fixture. Wait for that build so the reads below always
    // come after it, and find the removal by its snapshot, not by a status the
    // builder changes.
    let _ = state.build_queue.build().await;
    let deleted: Option<i64> =
        sqlx::query_scalar("SELECT deleted_at FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert!(deleted.is_some());
    let snapshots: Vec<String> = sqlx::query_scalar(
        "SELECT snapshot_json FROM publication_operations WHERE resource_kind='post'",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap();
    // Only a removal's snapshot parses as PostRemovalInput: it requires a
    // `kind` field and denies unknown ones.
    let removals: Vec<sakka_db::publications::posts::PostRemovalInput> = snapshots
        .iter()
        .filter_map(|json| serde_json::from_str(json).ok())
        .collect();
    assert_eq!(removals.len(), 1);
    assert_eq!(removals[0].post_id, first.post_id);
}

#[tokio::test]
async fn deleting_a_linked_record_through_the_posts_route_is_refused() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first, _) = fixture(&tmp).await;
    let key: String = sqlx::query_scalar("SELECT r.key FROM content_references r JOIN content_references owner ON r.owner_key=owner.key WHERE r.kind='post' AND owner.kind='space' AND owner.slug=$1 AND r.category=$2 AND r.slug=$3 AND r.state=0")
        .bind(&first.location.space).bind(&first.location.category).bind(&first.location.slug).fetch_one(&state.pool).await.unwrap();
    sqlx::query("INSERT INTO content_dependencies(source_kind,source_id,source_owner,phase,target_key,owner_key) VALUES('page',1,'home','published',$1,$2)")
        .bind(&key).bind(&key).execute(&state.pool).await.unwrap();
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(delete_request(&token, "/spaces/news/general/posts/entry"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json(response).await["error"],
        "Other pages or menus link to this post. Remove those links first."
    );
    let deleted: Option<i64> =
        sqlx::query_scalar("SELECT deleted_at FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(deleted, None);
    let indexed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='general' AND slug='entry'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(indexed, 1);
    let reference: i64 = sqlx::query_scalar("SELECT state FROM content_references WHERE key=$1")
        .bind(&key)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(reference, 0);
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(after, before);
}

async fn destroy_file(known: bool) {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first, raw) = fixture(&tmp).await;
    remove_and_finish(&state, owner, &first).await;
    let path = tmp.path().join("content/news/general/entry.typ");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = if known {
        raw.as_str()
    } else {
        "Another post's text"
    };
    std::fs::write(&path, text).unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(delete_request(
            &token,
            &format!(
                "/trash/news/general/entry?managedPostId={}&revision=1",
                first.post_id
            ),
        ))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        json(response).await
    );
    assert_eq!(path.exists(), !known);
    if !known {
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
    let heads: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(heads, 0);
}

#[tokio::test]
async fn trash_destroy_removes_the_file_of_a_once_published_post() {
    destroy_file(true).await;
}

#[tokio::test]
async fn trash_destroy_keeps_a_file_with_unknown_text() {
    destroy_file(false).await;
}
