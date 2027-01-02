//! Restoring content from the trash whose stored address breaks the
//! identifier rule. A slug that alone breaks it is repaired, and the post
//! comes back where the build accepts it; a post in a space or category the
//! build leaves out comes back unpublished.
use super::left_out_writes::{stored_category, stored_long_legacy};
use super::slug_limits::{Author, LONG_SLUG_LEN, author, json};
use super::{create_post_in_db, create_post_on_disk};
use axum::http::StatusCode;
use tempfile::TempDir;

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
pub(super) async fn published_record_stored_at(
    author: &Author,
    category: &str,
    slug: &str,
) -> String {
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
    let pool = &author.state.pool;
    let key = sakka_content::navigation::routes::portable_key;
    for query in [
        "UPDATE post_document_heads SET category=$1,slug=$2,category_key=$3,slug_key=$4 WHERE post_id=$5",
        "UPDATE post_route_reservations SET category=$1,slug=$2,category_key=$3,slug_key=$4 WHERE post_id=$5",
    ] {
        let moved = sqlx::query(sakka_db::sq(query))
            .bind(category)
            .bind(slug)
            .bind(key(category))
            .bind(key(slug))
            .bind(&post)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(moved.rows_affected(), 1, "{query}");
    }
    for query in [
        "UPDATE posts SET category=$1,slug=$2 WHERE space='news' AND category='general' AND slug='entry'",
        "UPDATE content_references SET category=$1,slug=$2 WHERE kind='post' AND category='general' AND slug='entry'",
    ] {
        let moved = sqlx::query(sakka_db::sq(query))
            .bind(category)
            .bind(slug)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(moved.rows_affected(), 1, "{query}");
    }
    // A move rewrites the address inside the stored published input as well.
    let stored: String = sqlx::query_scalar(sakka_db::sq(
        "SELECT input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut input: sakka_content::content::published_inputs::PublishedPostInput =
        serde_json::from_str(&stored).unwrap();
    input.location.category = category.into();
    input.location.slug = slug.into();
    let moved = sqlx::query(sakka_db::sq(
        "UPDATE post_published_sources SET category=$1,slug=$2,input_json=$3 WHERE post_id=$4",
    ))
    .bind(category)
    .bind(slug)
    .bind(serde_json::to_string(&input).unwrap())
    .bind(&post)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(moved.rows_affected(), 1, "the published source moves");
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
    assert_eq!(
        rename_audits(author, &format!("news/general/{expected}")).await,
        [Some(format!("Restored from news/general/{stored}"))],
        "the rename is audited"
    );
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
pub(super) async fn trash_and_restore_legacy(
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
    assert_eq!(
        rename_audits(&author, &format!("news/general/{cut}")).await,
        [Some(format!("Restored from news/general/{slug}"))],
        "the rename is audited"
    );
    author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    assert!(page_built(&author, &format!("/general/{cut}/index.html")));
}

#[tokio::test]
async fn a_legacy_restore_that_cuts_the_slug_commits_with_both_addresses() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&author.state.pool)
        .await
        .unwrap();
    let slug = "a".repeat(LONG_SLUG_LEN);
    let cut = "a".repeat(96);
    stored_long_legacy(&author, &slug, false).await;
    let (status, body) = trash_and_restore_legacy(&author, "general", &slug).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        author.state.commit_queue.commit("Drain Git queue".into()),
    )
    .await
    .unwrap();
    let history = sakka_git::codename_file_history(
        tmp.path(),
        "mirror",
        &format!("news/general/{cut}.typ"),
        10,
    )
    .unwrap();
    // Trash and restore may share a commit when both requests arrive together.
    let restore = format!("Restore news/general/{slug} as news/general/{cut}");
    assert!(history[0].message.lines().any(|line| line == restore));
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

/// The details of the `post.update` audit rows that record a restore moving
/// the post to `address` from another address. A restore also writes its own
/// `Restored revision` row, which these leave out.
async fn rename_audits(author: &Author, address: &str) -> Vec<Option<String>> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT detail FROM audit_log WHERE action='post.update' AND resource_type='post' AND resource_id=$1 AND detail LIKE 'Restored from %' ORDER BY id",
    ))
    .bind(address)
    .fetch_all(&author.state.pool)
    .await
    .unwrap()
}

/// The raw source of the post's live version.
async fn live_raw(author: &Author, post: &str) -> String {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT v.raw_post FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    ))
    .bind(post)
    .fetch_one(&author.state.pool)
    .await
    .unwrap()
}

/// How many versions the post has recorded.
async fn version_count(author: &Author, post: &str) -> i64 {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(&author.state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_post_restored_unpublished_keeps_its_live_text_and_draft_edits() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let category = "c".repeat(LONG_SLUG_LEN);
    stored_category(&author, &category).await;
    let post = published_record_stored_at(&author, &category, "entry").await;
    let live_before = live_raw(&author, &post).await;
    let (status, body) = author
        .send(
            "GET",
            &format!("/post-documents/{post}"),
            serde_json::Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let current = json(&body);
    let mut document = current["document"].clone();
    document["body"] = "Edited body".into();
    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}"),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "expectedRevision": current["draftRevision"],
                "document": document,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "save: {body}");

    let (status, body) = trash_and_restore_record(&author, &post).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["status"]["state"], "draft", "{body}");
    assert_eq!(restored["document"]["body"], "Edited body", "{body}");
    assert_eq!(
        restored["status"]["draftDiffers"], true,
        "the draft edits are still unpublished changes: {body}"
    );
    assert_eq!(
        restored["status"]["liveChanged"], false,
        "the live version is the one the restore recorded: {body}"
    );
    let live = live_raw(&author, &post).await;
    assert!(!live.contains("Edited body"), "{live}");
    let unpublished =
        sakka_content::content::source_envelope::SourceEnvelope::parse(live_before.clone())
            .unwrap();
    let mut draft = unpublished.draft();
    draft.metadata.draft = true;
    draft.metadata.publish_at = None;
    assert_eq!(live, unpublished.apply(&draft).unwrap().raw());
}

#[tokio::test]
async fn restoring_a_post_unpublished_before_the_trash_records_no_version() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let category = "c".repeat(LONG_SLUG_LEN);
    stored_category(&author, &category).await;
    let post = published_record_stored_at(&author, &category, "entry").await;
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
    let before = version_count(&author, &post).await;
    let (status, body) = trash_and_restore_record(&author, &post).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    assert_eq!(json(&body)["status"]["state"], "draft", "{body}");
    assert_eq!(version_count(&author, &post).await, before);
}

/// A record post at a valid address that was unpublished, trashed and
/// restored has no file and a live version that is an unpublish. Moving it
/// moves its row, as for a post that was never published.
#[tokio::test]
async fn an_unpublished_post_restored_from_the_trash_can_be_moved() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (status, body) = author.create_record("entry").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created = json(&body);
    let post = created["postId"].as_str().unwrap().to_owned();
    publish_record(&author, &post, &created["draftRevision"]).await;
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
    let (status, body) = trash_and_restore_record(&author, &post).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["status"]["state"], "draft", "{body}");

    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}/location"),
            serde_json::json!({
                "expectedRevision": restored["draftRevision"],
                "category": "general",
                "slug": "moved",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "move: {body}");
    assert_eq!(json(&body)["location"]["slug"], "moved", "{body}");
}

#[tokio::test]
async fn a_draft_that_follows_its_title_still_follows_it_after_a_repaired_restore() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (status, body) = author.create_record_titled("Entry", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created = json(&body);
    assert_eq!(created["addressFollowsTitle"], true, "{body}");
    let post = created["postId"].as_str().unwrap().to_owned();
    let long = "a".repeat(LONG_SLUG_LEN);
    let moved = sqlx::query(sakka_db::sq(
        "UPDATE post_document_heads SET slug=$1,slug_key=$2 WHERE post_id=$3",
    ))
    .bind(&long)
    .bind(sakka_content::navigation::routes::portable_key(&long))
    .bind(&post)
    .execute(&author.state.pool)
    .await
    .unwrap();
    assert_eq!(moved.rows_affected(), 1, "the head moves");
    for query in [
        "UPDATE posts SET slug=$1 WHERE space='news' AND category='general' AND slug='entry'",
        "UPDATE content_references SET slug=$1 WHERE kind='post' AND category='general' AND slug='entry'",
    ] {
        let moved = sqlx::query(sakka_db::sq(query))
            .bind(&long)
            .execute(&author.state.pool)
            .await
            .unwrap();
        assert_eq!(moved.rows_affected(), 1, "{query}");
    }

    let (status, body) = trash_and_restore_record(&author, &post).await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    let restored = json(&body);
    assert_eq!(restored["location"]["slug"], "a".repeat(96), "{body}");
    assert_eq!(restored["addressFollowsTitle"], true, "{body}");

    let mut document = restored["document"].clone();
    document["metadata"]["title"] = "Other title".into();
    let (status, body) = author
        .send(
            "PUT",
            &format!("/post-documents/{post}"),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "expectedRevision": restored["draftRevision"],
                "document": document,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "save: {body}");
    assert_eq!(json(&body)["location"]["slug"], "other-title", "{body}");
}
