//! Writes on content the site build leaves out because a stored slug breaks
//! the identifier rule. Publishing and previewing it are refused with the
//! action that fixes it; renaming, moving, saving and deleting it stay
//! allowed. No write may give a post a new address in a space or category the
//! build leaves out.
use super::left_out_trash::published_record_stored_at;
use super::slug_limits::{Author, LONG_SLUG_LEN, author, json};
use super::{create_post_in_db, create_post_on_disk};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tempfile::TempDir;
use tower::ServiceExt;

/// A record post created at `entry`, then given a slug the build rejects, as
/// rows written before the slug limit are stored. Revisions are immutable, so
/// only the head and the post index row move; reads and publishing take the
/// address from the head. Returns the post ID and its draft revision.
async fn stored_long_record(author: &Author) -> (String, serde_json::Value) {
    let (status, body) = author.create_record("entry").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created = json(&body);
    let post = created["postId"].as_str().unwrap().to_owned();
    let long = "a".repeat(LONG_SLUG_LEN);
    sqlx::query(sakka_db::sq(
        "UPDATE post_document_heads SET slug=$1 WHERE post_id=$2",
    ))
    .bind(&long)
    .bind(&post)
    .execute(&author.state.pool)
    .await
    .unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET slug=$1 WHERE space='news' AND category='general' AND slug='entry'",
    ))
    .bind(&long)
    .execute(&author.state.pool)
    .await
    .unwrap();
    (post, created["draftRevision"].clone())
}

/// A legacy post stored on disk and in the database with a slug the build
/// rejects, as a draft when `draft` is set.
pub(super) async fn stored_long_legacy(author: &Author, slug: &str, draft: bool) {
    create_post_on_disk(author.state.project_dir.as_path(), "news", "general", slug);
    create_post_in_db(&author.state.pool, "news", "general", slug, author.id).await;
    if draft {
        let path = author
            .state
            .project_dir
            .join(format!("content/news/general/{slug}.typ"));
        std::fs::write(
            path,
            "---\ntitle = \"Test Post\"\ndate = \"2026-01-01\"\ndraft = true\n---\n= Test",
        )
        .unwrap();
        sqlx::query(sakka_db::sq(
            "UPDATE posts SET draft=TRUE WHERE space='news' AND category='general' AND slug=$1",
        ))
        .bind(slug)
        .execute(&author.state.pool)
        .await
        .unwrap();
    }
}

/// A category stored with `slug`, as a database row and a directory.
pub(super) async fn stored_category(author: &Author, slug: &str) {
    sqlx::query(sakka_db::sq(
        "INSERT INTO categories(space,slug,name) VALUES('news',$1,'Long')",
    ))
    .bind(slug)
    .execute(&author.state.pool)
    .await
    .unwrap();
    std::fs::create_dir_all(author.state.project_dir.join("content/news").join(slug)).unwrap();
}

fn assert_refused(status: StatusCode, body: &str, action: &str) {
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body.contains("Slug must be at most 96 characters") && body.contains(action),
        "the error names the rule and the action: {body}"
    );
}

#[tokio::test]
async fn publishing_or_scheduling_a_record_post_stored_with_a_long_slug_is_refused() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (post, revision) = stored_long_record(&author).await;
    let (status, body) = author
        .send(
            "POST",
            &format!("/post-documents/{post}/publish"),
            serde_json::json!({
                "expectedRevision": revision,
                "requestId": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    assert_refused(
        status,
        &body,
        "Move the post to a new address before publishing.",
    );
    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}/schedule"),
            serde_json::json!({
                "expectedRevision": revision,
                "dueAt": "2099-01-01T00:00:00Z",
                "requestId": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    assert_refused(
        status,
        &body,
        "Move the post to a new address before publishing.",
    );
}

#[tokio::test]
async fn publishing_a_legacy_draft_stored_with_a_long_slug_is_refused_but_saving_is_not() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let slug = "a".repeat(LONG_SLUG_LEN);
    stored_long_legacy(&author, &slug, true).await;
    let uri = format!("/spaces/news/general/posts/{slug}");
    let (status, body) = author
        .send("PUT", &uri, serde_json::json!({"draft": false}))
        .await;
    assert_refused(
        status,
        &body,
        "Move the post to a new address before publishing.",
    );
    let (status, body) = author
        .send("PUT", &uri, serde_json::json!({"title": "Edited"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn previewing_a_record_post_stored_with_a_long_slug_explains_why_it_fails() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (post, _) = stored_long_record(&author).await;
    let (status, body) = author
        .send(
            "GET",
            &format!("/post-documents/{post}"),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let document = json(&body)["document"].clone();
    let (status, body) = author
        .send(
            "POST",
            &format!("/post-documents/{post}/preview"),
            serde_json::json!({
                "document": document,
                "localRevision": 1,
                "dependencyKey": "",
                "page": true,
            }),
        )
        .await;
    assert_refused(
        status,
        &body,
        "Move the post to a new address to preview it.",
    );
}

#[tokio::test]
async fn editing_a_category_stored_with_a_long_slug_renames_it_only_with_a_new_name() {
    let tmp = TempDir::new().unwrap();
    let admin = author(&tmp).await.admin().await;
    let slug = "c".repeat(100);
    stored_category(&admin, &slug).await;
    let uri = format!("/spaces/news/categories/{slug}");
    let (status, body) = admin
        .send("PUT", &uri, serde_json::json!({"color": "#336699"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let slugs = |admin: &Author| {
        let pool = admin.state.pool.clone();
        async move {
            sakka_db::categories::list(&pool, "news")
                .await
                .unwrap()
                .into_iter()
                .map(|row| row.slug)
                .collect::<Vec<_>>()
        }
    };
    assert!(slugs(&admin).await.contains(&slug), "the slug is kept");
    let (status, body) = admin
        .send("PUT", &uri, serde_json::json!({"name": "Long reads"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after = slugs(&admin).await;
    assert!(
        after.contains(&"long-reads".to_owned()) && !after.contains(&slug),
        "{after:?}"
    );
    assert!(tmp.path().join("content/news/long-reads").is_dir());
}

#[tokio::test]
async fn no_write_gives_a_post_an_address_in_a_category_the_build_leaves_out() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let long = "c".repeat(LONG_SLUG_LEN);
    stored_category(&author, &long).await;

    let (status, body) = author
        .send(
            "POST",
            &format!("/spaces/news/{long}/posts"),
            serde_json::json!({"title": "Entry", "body": "Body"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "legacy create: {body}");
    assert!(body.contains("96"), "{body}");

    let (status, body) = author
        .send(
            "POST",
            "/spaces/news/general/posts",
            serde_json::json!({"title": "Entry", "slug": "entry", "body": "Body"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = author
        .send(
            "POST",
            "/spaces/news/general/posts/entry/move",
            serde_json::json!({"target_space": "news", "target_category": long}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "legacy move: {body}");
    assert!(
        body.contains("Category must be at most 96 characters"),
        "{body}"
    );

    let (status, body) = author.create_record("record").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let post = json(&body)["postId"].as_str().unwrap().to_owned();
    let response = crate::api::router(author.state.clone())
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/post-documents/{post}/export?revision=1&format=bundle"
                ))
                .header("authorization", format!("Bearer {}", author.token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bundle = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let response = crate::api::router(author.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/spaces/news/post-documents/import?category={long}&slug=copy&requestId={}&draftSessionId={}",
                    uuid::Uuid::new_v4(),
                    uuid::Uuid::new_v4()
                ))
                .header("content-type", "application/vnd.sakka.post-bundle+json")
                .header("authorization", format!("Bearer {}", author.token))
                .body(Body::from(bundle))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = String::from_utf8_lossy(&body);
    assert_eq!(status, StatusCode::BAD_REQUEST, "bundle restore: {body}");
    assert!(body.contains("96"), "{body}");
}

#[tokio::test]
async fn a_legacy_post_stored_with_a_long_slug_can_be_renamed_or_deleted() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let renamed = "a".repeat(LONG_SLUG_LEN);
    let deleted = "b".repeat(LONG_SLUG_LEN);
    stored_long_legacy(&author, &renamed, false).await;
    stored_long_legacy(&author, &deleted, false).await;
    let (status, body) = author
        .send(
            "PUT",
            &format!("/spaces/news/general/posts/{renamed}"),
            serde_json::json!({"slug": "short"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "rename: {body}");
    assert!(tmp.path().join("content/news/general/short.typ").is_file());
    let (status, body) = author
        .send(
            "DELETE",
            &format!("/spaces/news/general/posts/{deleted}"),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "delete: {body}");
    assert!(
        !tmp.path()
            .join(format!("content/news/general/{deleted}.typ"))
            .exists()
    );
}

#[tokio::test]
async fn a_record_post_stored_with_a_long_slug_can_be_moved_to_a_valid_slug() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (post, revision) = stored_long_record(&author).await;
    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}/location"),
            serde_json::json!({
                "expectedRevision": revision,
                "category": "general",
                "slug": "short",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["location"]["slug"], "short");
}

/// Whether the post's live version is an unpublished one.
pub(super) async fn live_is_draft(author: &Author, post: &str) -> bool {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT v.draft FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    ))
    .bind(post)
    .fetch_one(&author.state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_published_record_post_stored_with_a_long_slug_can_be_unpublished() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let post = published_record_stored_at(&author, "general", &"a".repeat(LONG_SLUG_LEN)).await;
    let (status, body) = author
        .send(
            "POST",
            &format!("/post-documents/{post}/unpublish"),
            serde_json::json!({
                "expectedLiveVersion": 1,
                "requestId": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "unpublish: {body}");
    author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    assert!(live_is_draft(&author, &post).await);
}

#[tokio::test]
async fn a_published_record_post_stored_with_a_long_slug_can_be_set_to_draft_by_the_post_list() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let long = "a".repeat(LONG_SLUG_LEN);
    let post = published_record_stored_at(&author, "general", &long).await;
    let (status, body) = author
        .send(
            "PUT",
            &format!("/spaces/news/general/posts/{long}"),
            serde_json::json!({"draft": true}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "draft edit: {body}");
    assert!(live_is_draft(&author, &post).await);
}

#[tokio::test]
async fn a_move_to_a_refused_category_is_refused_and_names_it() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (status, body) = author.create_record("entry").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created = json(&body);
    let post = created["postId"].as_str().unwrap();
    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}/location"),
            serde_json::json!({
                "expectedRevision": created["draftRevision"],
                "category": "c".repeat(100),
                "slug": "entry",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body.contains("Category must be at most 96 characters"),
        "{body}"
    );
}

#[tokio::test]
async fn a_refused_category_is_named_in_the_error() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let category = "c".repeat(100);
    let (status, body) = author
        .send(
            "POST",
            &format!("/spaces/news/{category}/posts"),
            serde_json::json!({"title": "Entry", "body": "Body"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body.contains("Category must be at most 96 characters"),
        "{body}"
    );
}
