//! Authenticated category routes move records and temporary content files together.
//! Fixtures promote real export receipts without invoking the compiler.
use crate::api::categories::{self, BatchLimits};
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

pub(super) async fn fixture(
    tmp: &TempDir,
    published: bool,
) -> (Arc<AppState>, i64, String, PostDocumentState) {
    fixture_with_slug(tmp, published, "entry").await
}

pub(super) async fn fixture_with_slug(
    tmp: &TempDir,
    published: bool,
    slug: &str,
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
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news/articles")).unwrap();
    if published {
        publish_record(&state, owner, &first).await;
    }
    (state, owner, token, first)
}

pub(super) async fn publish_record(state: &AppState, owner: i64, first: &PostDocumentState) {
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

pub(super) async fn finish_operation(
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

/// These checks inspect the synchronous response. Keep the post and record
/// limits, but don't let a slow filesystem split a tiny fixture across batches.
async fn delete_in_one_batch(state: &Arc<AppState>, token: &str) -> serde_json::Value {
    categories::set_test_limits(
        &state.project_dir,
        BatchLimits {
            time: std::time::Duration::from_secs(3600),
            ..BatchLimits::DEFAULT
        },
    );
    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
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
    let body = delete_in_one_batch(&state, &token).await;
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
    let body = delete_in_one_batch(&state, &token).await;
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
    delete_in_one_batch(&state, &token).await;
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

#[tokio::test]
async fn renaming_a_category_with_a_damaged_published_copy_is_500() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token, first) = fixture(&tmp, true).await;
    sqlx::query("UPDATE post_published_sources SET input_json='{}' WHERE post_id=$1")
        .bind(&first.post_id)
        .execute(&state.pool)
        .await
        .unwrap();
    let before: (String, String, String, String) = sqlx::query_as(
        "SELECT space,category,slug,input_json FROM post_published_sources WHERE post_id=$1",
    )
    .bind(&first.post_id)
    .fetch_one(&state.pool)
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
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["error"], "Internal server error");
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
    assert_address(&state, &first, "articles", false).await;
    let after: (String, String, String, String) = sqlx::query_as(
        "SELECT space,category,slug,input_json FROM post_published_sources WHERE post_id=$1",
    )
    .bind(&first.post_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(after, before);
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap(),
        original
    );
    assert!(!tmp.path().join("content/news/stories").exists());
}

#[tokio::test]
async fn deleting_a_category_does_not_reserve_a_legacy_posts_address_in_general() {
    check_legacy_address(false).await;
}

#[tokio::test]
async fn finishing_a_delete_in_another_batch_keeps_the_legacy_address_editable() {
    check_legacy_address(true).await;
}

async fn check_legacy_address(split: bool) {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture_with_slug(&tmp, true, "about").await;
    // An unfinished export still holds the former public address.
    let retained = sakka_db::publications::posts::list_published_inputs(&state.pool, None)
        .await
        .unwrap();
    let mut receipt = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut receipt,
        "retained-about",
        &retained,
        &retained
            .posts
            .iter()
            .map(|input| input.post_id.clone())
            .collect(),
    )
    .await
    .unwrap();
    receipt.commit().await.unwrap();
    let from = first.location.clone();
    let mut tx = sakka_db::content_references::begin_write(&state.pool)
        .await
        .unwrap();
    let mut row = sakka_db::posts::read_move_row_in(&mut tx, &from)
        .await
        .unwrap();
    row.slug = "about-us".into();
    sakka_db::posts::relocate_in(&mut tx, &from.space, &from.category, &from.slug, &row)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    std::fs::rename(
        tmp.path().join("content/news/articles/about.typ"),
        tmp.path().join("content/news/articles/about-us.typ"),
    )
    .unwrap();
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let moved = post_documents::get_document(&state.pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    publish_record(&state, owner, &moved).await;
    let old: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_route_reservations WHERE space='news' AND category='articles' AND slug='about' AND post_id=$1")
        .bind(&first.post_id).fetch_one(&state.pool).await.unwrap();
    assert_eq!(old, 1);
    let raw = "---\ntitle='Legacy'\ndate='2026-11-13'\n---\nLegacy body";
    let path = tmp.path().join("content/news/general/about.typ");
    std::fs::write(&path, raw).unwrap();
    let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
        .unwrap()
        .0;
    sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::row_from_fm("news", "general", "about", &fm, &path, None),
    )
    .await
    .unwrap();
    if split {
        categories::set_test_limits(
            &state.project_dir,
            BatchLimits {
                time: std::time::Duration::ZERO,
                ..BatchLimits::DEFAULT
            },
        );
        let response = crate::api::router(state.clone())
            .oneshot(request("DELETE", &token, serde_json::json!({})))
            .await
            .unwrap();
        let status = response.status();
        let body = json(response).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        assert_eq!(body["deletion"]["phase"], "records");
        assert_eq!(body["deletion"]["moved_to_general"], 1);
        categories::run_deletions_to_end(&state).await;
    } else {
        delete_in_one_batch(&state, &token).await;
    }
    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_route_reservations WHERE space='news' AND category='general' AND slug='about'")
        .fetch_one(&state.pool).await.unwrap();
    assert_eq!(
        claims, 0,
        "category delete reserved the legacy post's address"
    );
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/spaces/news/general/posts/about")
                .header("content-type", "application/json")
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::from(
                    serde_json::json!({"title":"Updated legacy"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let edited = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        sakka_content::content::frontmatter::parse_frontmatter(&edited)
            .unwrap()
            .0
            .title,
        "Updated legacy"
    );
    let category: String =
        sqlx::query_scalar("SELECT category FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(category, "general");
}

async fn refuse_draft_collision(indexed: bool) {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture_with_slug(&tmp, false, "about").await;
    assert!(first.published_revision.is_none());
    assert!(!tmp.path().join("content/news/articles/about.typ").exists());
    let raw = "---\ntitle='Legacy'\ndate='2026-11-13'\n---\nLegacy body";
    let path = tmp.path().join("content/news/general/about.typ");
    std::fs::write(&path, raw).unwrap();
    if indexed {
        let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
            .unwrap()
            .0;
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::row_from_fm("news", "general", "about", &fm, &path, None),
        )
        .await
        .unwrap();
    }
    let before: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='general' AND slug='about'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(before, i64::from(indexed));
    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", &token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        "Post 'about' already exists in target category"
    );
    assert!(
        sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    let head: (String, String) =
        sqlx::query_as("SELECT category,slug FROM post_document_heads WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(head, ("articles".into(), "about".into()));
    let row: (String, String) =
        sqlx::query_as("SELECT category,slug FROM posts WHERE space='news' AND author_id=$1")
            .bind(owner)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(row, ("articles".into(), "about".into()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
    let after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='general' AND slug='about'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(after, before);
}

#[tokio::test]
async fn deleting_a_category_refuses_when_general_has_the_draft_only_records_slug() {
    refuse_draft_collision(true).await;
}

#[tokio::test]
async fn deleting_a_category_refuses_when_general_has_an_unindexed_file_with_the_slug() {
    refuse_draft_collision(false).await;
}

async fn public_titles(state: &Arc<AppState>) -> Vec<serde_json::Value> {
    let response = crate::api::router(state.clone())
        .oneshot(crate::api::rbac_http_test::get_request("/posts", None))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    json(response)
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|post| post["title"].clone())
        .collect()
}

/// Publish the fixture's post, then withdraw it with a build that fails: the
/// post leaves the site, but its file still holds the public text.
async fn withdraw_with_failed_build(state: &AppState, owner: i64, first: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let head = post_documents::get_document(&state.pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    let op = sakka_db::publications::posts::enqueue_unpublish(
        &state.pool,
        actor.grant(),
        &first.post_id,
        head.live_version.unwrap(),
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    sakka_db::publications::start(&state.pool, &op.id, &op.id)
        .await
        .unwrap();
    sakka_db::publications::terminal(&state.pool, &op.id, "failed", "Build failed")
        .await
        .unwrap();
}

/// A withdrawn post leaves the site before its build. When that build fails,
/// its file still holds the public text. Moving the post out of a deleted
/// category must not list it publicly again, and the file is removed as the
/// failed build would have removed it.
#[tokio::test]
async fn deleting_a_category_keeps_a_withdrawn_post_off_the_site() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, true).await;
    assert_eq!(public_titles(&state).await, vec!["Entry"]);
    let original = std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap();
    withdraw_with_failed_build(&state, owner, &first).await;
    assert!(public_titles(&state).await.is_empty());
    assert_eq!(
        std::fs::read(tmp.path().join("content/news/articles/entry.typ")).unwrap(),
        original
    );

    let body = delete_in_one_batch(&state, &token).await;
    assert_eq!(body["moved_to_general"], 1);

    assert!(public_titles(&state).await.is_empty());
    let listed: (bool, String) =
        sqlx::query_as("SELECT draft,visibility FROM posts WHERE space='news' AND slug='entry'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert!(listed.0 || listed.1 != "public", "{listed:?}");
    assert_address(&state, &first, "general", false).await;
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
    assert!(!tmp.path().join("content/news/articles").exists());
}

/// A withdrawn post's file with text the site did not write is kept, and the
/// delete is refused until it is moved or removed.
#[tokio::test]
async fn deleting_a_category_keeps_an_edited_file_of_a_withdrawn_post() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, true).await;
    withdraw_with_failed_build(&state, owner, &first).await;
    let path = tmp.path().join("content/news/articles/entry.typ");
    let edited = "---\ntitle='Edited'\ndate='2026-11-13'\n---\nEdited outside sakka";
    std::fs::write(&path, edited).unwrap();

    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", &token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        "Move or remove 'entry.typ' before deleting this category"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    assert!(public_titles(&state).await.is_empty());
    assert_address(&state, &first, "articles", false).await;
}

/// A publication can wait without a build. A delete refused for it starts one,
/// so trying again works.
#[tokio::test]
async fn deleting_a_category_while_a_publication_waits_requests_its_build() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, false).await;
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
    let response = crate::api::router(state.clone())
        .oneshot(request("DELETE", &token, serde_json::json!({})))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    state.build_queue.idle().await;
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(waiting, 0);
    delete_in_one_batch(&state, &token).await;
}

#[tokio::test]
async fn a_rename_that_waits_for_a_publication_requests_its_build() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, false).await;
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
    let response = crate::api::router(state.clone())
        .oneshot(request(
            "PUT",
            &token,
            serde_json::json!({"name":"Stories"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json(response).await["error"],
        "A post in this category is being published. Try again in a moment."
    );
    assert_eq!(state.build_queue.requested(), 1);
}
