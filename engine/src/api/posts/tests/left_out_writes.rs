//! Writes on content the site build leaves out because a stored slug breaks
//! the identifier rule. Publishing and previewing it are refused with the
//! action that fixes it; renaming, moving, saving and deleting it stay
//! allowed. No write may give a post a new address in a space or category the
//! build leaves out.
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
async fn stored_long_legacy(author: &Author, slug: &str, draft: bool) {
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
async fn stored_category(author: &Author, slug: &str) {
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
    assert!(body.contains("96"), "{body}");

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

/// The number of publication operations recorded for any post.
async fn publication_operations(author: &Author) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations WHERE resource_kind='post'")
        .fetch_one(&author.state.pool)
        .await
        .unwrap()
}

/// Publish a record post through the API and build, so it has a live version.
async fn publish_record(author: &Author, post: &str, revision: &serde_json::Value) {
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
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
}

/// Trash a record post through the API and restore it as the Trash page does.
async fn trash_and_restore_record(author: &Author, post: &str) -> (StatusCode, String) {
    let revision: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT draft_revision FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&author.state.pool)
    .await
    .unwrap();
    let revision = revision.to_string();
    let (status, body) = author
        .send(
            "DELETE",
            &format!("/post-documents/{post}"),
            serde_json::json!({
                "expectedRevision": revision,
                "requestId": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    assert!(status.is_success(), "trash: {status} {body}");
    // Taking the post down finishes before it can be restored.
    author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    author
        .send(
            "POST",
            &format!("/post-documents/{post}/restore"),
            serde_json::json!({"expectedRevision": revision, "revision": revision}),
        )
        .await
}

/// Whether the last build wrote a page whose path ends with `suffix`.
fn page_built(author: &Author, suffix: &str) -> bool {
    let site =
        crate::publication::Snapshot::open(&author.state.project_dir.join("public")).unwrap();
    walkdir::WalkDir::new(site.path())
        .into_iter()
        .map(|entry| entry.unwrap().path().to_string_lossy().replace('\\', "/"))
        .any(|file| file.ends_with(suffix))
}

/// The key of the active or trashed post reference at `category/slug`.
async fn post_key(author: &Author, category: &str, slug: &str) -> Option<String> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT key FROM content_references WHERE kind='post' AND category=$1 AND slug=$2 AND state IN (0,1)",
    ))
    .bind(category)
    .bind(slug)
    .fetch_optional(&author.state.pool)
    .await
    .unwrap()
}

/// A record post published at `general/entry`, then given the stored
/// address `category/slug`, as rows written before the slug limit are
/// stored: the head, the post index row, its reference, its published source
/// and its file move; revisions are immutable and keep their address.
async fn published_record_stored_at(author: &Author, category: &str, slug: &str) -> String {
    let (status, body) = author.create_record("entry").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created = json(&body);
    let post = created["postId"].as_str().unwrap().to_owned();
    publish_record(author, &post, &created["draftRevision"]).await;
    let content = author.state.project_dir.join("content/news");
    std::fs::create_dir_all(content.join(category)).unwrap();
    std::fs::rename(
        content.join("general/entry.typ"),
        content.join(category).join(format!("{slug}.typ")),
    )
    .unwrap();
    let key = sakka_content::navigation::routes::portable_key;
    for query in [
        "UPDATE post_document_heads SET category=$1,slug=$2,category_key=$3,slug_key=$4 WHERE post_id=$5",
        "UPDATE posts SET category=$1,slug=$2 WHERE space='news' AND category='general' AND slug='entry' AND $3<>$4 AND $5<>''",
        "UPDATE content_references SET category=$1,slug=$2 WHERE kind='post' AND category='general' AND slug='entry' AND $3<>$4 AND $5<>''",
        "UPDATE post_published_sources SET category=$1,slug=$2 WHERE $3<>$4 AND post_id=$5",
        "UPDATE post_route_reservations SET category=$1,slug=$2,category_key=$3,slug_key=$4 WHERE post_id=$5",
    ] {
        sqlx::query(sakka_db::sq(query))
            .bind(category)
            .bind(slug)
            .bind(key(category))
            .bind(key(slug))
            .bind(&post)
            .execute(&author.state.pool)
            .await
            .unwrap();
    }
    post
}

/// Restore a published record post stored at `general/{stored}` and check it
/// comes back published at `general/{expected}` with the same post and
/// reference, and that the next build writes its page there.
async fn assert_record_restored_at(author: &Author, stored: &str, expected: &str) {
    let post = published_record_stored_at(author, "general", stored).await;
    let key = post_key(author, "general", stored).await;
    assert!(key.is_some(), "the fixture moved the reference");
    let (status, body) = trash_and_restore_record(author, &post).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["postId"], post.as_str(), "{body}");
    assert_eq!(restored["location"]["slug"], expected, "{body}");
    assert_eq!(post_key(author, "general", expected).await, key);
    author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    let (status, body) = author
        .send(
            "GET",
            &format!("/spaces/news/post-documents/resolve/general/{expected}"),
            serde_json::Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        json(&body)["document"]["status"]["state"],
        "published",
        "{body}"
    );
    assert!(
        page_built(author, &format!("/general/{expected}/index.html")),
        "the page is built at the repaired address"
    );
}

#[tokio::test]
async fn a_published_record_post_with_a_long_slug_leaves_the_trash_at_the_cut_slug() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let long = "a".repeat(LONG_SLUG_LEN);
    assert_record_restored_at(&author, &long, &"a".repeat(96)).await;
}

#[tokio::test]
async fn a_published_record_post_with_a_dot_in_its_slug_leaves_the_trash_slugified() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    assert_record_restored_at(&author, "v1.0", "v1-0").await;
}

#[tokio::test]
async fn a_repaired_slug_another_post_holds_is_numbered() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (status, body) = author.create_record(&"a".repeat(96)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let numbered = format!("{}-2", "a".repeat(94));
    assert_record_restored_at(&author, &"a".repeat(LONG_SLUG_LEN), &numbered).await;
}

#[tokio::test]
async fn a_published_record_post_in_a_left_out_category_leaves_the_trash_unpublished() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let category = "c".repeat(LONG_SLUG_LEN);
    stored_category(&author, &category).await;
    let post = published_record_stored_at(&author, &category, "entry").await;

    let before = publication_operations(&author).await;
    let (status, body) = trash_and_restore_record(&author, &post).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["location"]["category"], category.as_str());
    assert_eq!(restored["status"]["state"], "draft", "{body}");
    assert_eq!(restored["document"]["metadata"]["draft"], true, "{body}");
    let live_is_draft: bool = sqlx::query_scalar(sakka_db::sq(
        "SELECT v.draft FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&author.state.pool)
    .await
    .unwrap();
    assert!(live_is_draft, "the live version is an unpublished one");
    // Trashing queues one operation that takes the post down; restoring
    // queues no publication.
    assert_eq!(publication_operations(&author).await, before + 1);

    // The normal way back: move the post to a valid address, publish, build.
    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}/location"),
            serde_json::json!({
                "expectedRevision": restored["draftRevision"],
                "category": "general",
                "slug": "back",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "move: {body}");
    let moved = json(&body);
    publish_record(&author, &post, &moved["draftRevision"]).await;
    assert!(
        page_built(&author, "/general/back/index.html"),
        "the post is published at its new address"
    );
}

/// Trash the legacy post at `category/slug` and restore it from the Trash.
async fn trash_and_restore_legacy(
    author: &Author,
    category: &str,
    slug: &str,
) -> (StatusCode, String) {
    let (status, body) = author
        .send(
            "DELETE",
            &format!("/spaces/news/{category}/posts/{slug}"),
            serde_json::json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "trash: {body}");
    author
        .admin()
        .await
        .send(
            "POST",
            &format!("/trash/news/{category}/{slug}"),
            serde_json::json!({}),
        )
        .await
}

#[tokio::test]
async fn a_published_legacy_post_with_a_long_slug_leaves_the_trash_at_the_cut_slug() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let slug = "a".repeat(LONG_SLUG_LEN);
    let cut = "a".repeat(96);
    stored_long_legacy(&author, &slug, false).await;
    let key = post_key(&author, "general", &slug).await;
    assert!(key.is_some(), "the legacy post has a reference");
    let (status, body) = trash_and_restore_legacy(&author, "general", &slug).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["slug"], cut.as_str(), "{body}");
    assert_eq!(restored["draft"], false, "{body}");
    let content = tmp.path().join("content/news/general");
    assert!(content.join(format!("{cut}.typ")).exists());
    assert!(!content.join(format!("{slug}.typ")).exists());
    let rows: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='general' AND slug=$1",
    ))
    .bind(&cut)
    .fetch_one(&author.state.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1, "the post's row is at the cut slug");
    assert_eq!(post_key(&author, "general", &cut).await, key);
    author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    assert!(page_built(&author, &format!("/general/{cut}/index.html")));
}

#[tokio::test]
async fn a_legacy_restore_to_a_cut_slug_another_post_holds_is_refused() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let slug = "a".repeat(LONG_SLUG_LEN);
    let cut = "a".repeat(96);
    stored_long_legacy(&author, &slug, false).await;
    stored_long_legacy(&author, &cut, false).await;
    let (status, body) = trash_and_restore_legacy(&author, "general", &slug).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body.contains(&format!("A post already exists at news/general/{cut}")),
        "{body}"
    );
    assert!(
        tmp.path()
            .join(format!(".trash/news/general/{slug}.typ"))
            .exists(),
        "the post stays in the trash"
    );
}

#[tokio::test]
async fn a_published_legacy_post_in_a_left_out_category_leaves_the_trash_as_a_draft() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let category = "c".repeat(LONG_SLUG_LEN);
    stored_category(&author, &category).await;
    create_post_on_disk(
        author.state.project_dir.as_path(),
        "news",
        &category,
        "entry",
    );
    create_post_in_db(&author.state.pool, "news", &category, "entry", author.id).await;
    let (status, body) = trash_and_restore_legacy(&author, &category, "entry").await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["draft"], true, "{body}");
    assert_eq!(restored["slug"], "entry", "{body}");
    let raw = std::fs::read_to_string(
        tmp.path()
            .join(format!("content/news/{category}/entry.typ")),
    )
    .unwrap();
    assert!(raw.contains("draft = true"), "{raw}");
}
