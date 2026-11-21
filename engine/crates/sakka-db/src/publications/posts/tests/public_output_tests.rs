//! A request that takes a post out of public reach closes public output when it is
//! admitted, and no later generation can republish the old source.
use super::*;
use crate::build_revision::{guard, mark_published_in, public_pages_ready, read};

pub(crate) async fn publish(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    post: &str,
    revision: &str,
    generation: &str,
) {
    let op = enqueue_post(
        p,
        a.grant(),
        post,
        revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(p, &op.id, generation)
        .await
        .unwrap();
    let overlay = list_published_inputs(p, Some(&input)).await.unwrap();
    receipt(p, generation, &overlay).await;
    crate::post_exports::finish(p, generation).await.unwrap();
    crate::publications::succeed(p, &op.id).await.unwrap();
}

/// What a finished build does: a generation for the current revision activates.
async fn activate_generation(p: &Pool) {
    let revision = read(p).await.unwrap();
    let mut build = guard(p, revision).await.unwrap();
    mark_published_in(&mut build, revision).await.unwrap();
    build.commit().await.unwrap();
    assert!(public_pages_ready(p).await.unwrap());
}

async fn readers_see(p: &Pool) -> usize {
    read_public_inputs(p, "news", "articles", Some("article"))
        .await
        .unwrap()
        .posts
        .len()
}

async fn indexed_visibility(p: &Pool) -> Option<String> {
    sqlx::query_scalar("SELECT visibility FROM posts WHERE space='news' AND slug='article'")
        .fetch_optional(p)
        .await
        .unwrap()
}

#[tokio::test]
async fn removing_a_published_post_closes_public_output_on_admission() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "generation-a").await;
    activate_generation(&p).await;
    assert_eq!(readers_see(&p).await, 1);

    let key = uuid::Uuid::new_v4().to_string();
    let remove = enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &key)
        .await
        .unwrap();

    assert!(!public_pages_ready(&p).await.unwrap());
    assert_eq!(readers_see(&p).await, 0);
    assert_eq!(indexed_visibility(&p).await, None);
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty(),
        "a generation built before the removal runs must not republish the post"
    );

    // The removal's own build opens the output again, without the post.
    crate::publications::start(&p, &remove.id, "generation-remove")
        .await
        .unwrap();
    let overlay = list_published_inputs(&p, None).await.unwrap();
    receipt(&p, "generation-remove", &overlay).await;
    crate::post_exports::finish(&p, "generation-remove")
        .await
        .unwrap();
    activate_generation(&p).await;
    crate::publications::succeed(&p, &remove.id).await.unwrap();
    assert!(public_pages_ready(&p).await.unwrap());
    assert_eq!(readers_see(&p).await, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_private_over_a_public_post_closes_public_output_on_admission() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "generation-a").await;
    activate_generation(&p).await;
    let b = save_b(&p, &a, &first).await;

    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &b.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();

    assert!(!public_pages_ready(&p).await.unwrap());
    assert_eq!(readers_see(&p).await, 0);
    assert_eq!(indexed_visibility(&p).await.as_deref(), Some("private"));
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty(),
        "a generation built before this publish runs must not republish the public version"
    );

    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "generation-b")
        .await
        .unwrap();
    let overlay = list_published_inputs(&p, Some(&input)).await.unwrap();
    receipt(&p, "generation-b", &overlay).await;
    crate::post_exports::finish(&p, "generation-b")
        .await
        .unwrap();
    activate_generation(&p).await;
    crate::publications::succeed(&p, &op.id).await.unwrap();
    assert!(public_pages_ready(&p).await.unwrap());
    assert_eq!(
        list_published_inputs(&p, None).await.unwrap().posts,
        vec![input]
    );
    cleanup(p).await;
}

#[tokio::test]
async fn removing_a_legacy_baseline_closes_public_output_on_admission() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let location = PostLocation {
        slug: "article-legacy".into(),
        ..first.location.clone()
    };
    let raw = RAW
        .replace("draft = true\r\n", "")
        .replace("publish_at = \"2030-01-01T12:00:00Z\"\r\n", "");
    let post_id =
        crate::test_support::insert_baseline_head(&p, &location, &raw, None, a.user_id).await;
    let adopted = crate::post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    activate_generation(&p).await;

    enqueue_post_removal(
        &p,
        a.grant(),
        &adopted.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();

    assert!(!public_pages_ready(&p).await.unwrap());
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_a_moved_baseline_private_drops_the_metadata_row_at_its_public_route() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let old = PostLocation {
        slug: "legacy".into(),
        ..first.location.clone()
    };
    let raw = RAW
        .replace("draft = true\r\n", "")
        .replace("publish_at = \"2030-01-01T12:00:00Z\"\r\n", "");
    let post_id = crate::test_support::insert_baseline_head(&p, &old, &raw, None, a.user_id).await;
    let adopted = crate::post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    sqlx::query(crate::sq(
        "INSERT INTO posts(space,category,slug,title,date,visibility,file_mtime) VALUES('news','articles','legacy','Legacy','2026-10-27','public',0)",
    ))
    .execute(&p)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET slug='moved',slug_key=$1 WHERE post_id=$2",
    ))
    .bind(sakka_content::navigation::routes::portable_key("moved"))
    .bind(&adopted.post_id)
    .execute(&p)
    .await
    .unwrap();
    let moved = post_documents::get_document(&p, &a.reader(), &adopted.post_id)
        .await
        .unwrap();
    let mut private = moved.document.clone();
    private.metadata.visibility = "private".into();
    let saved = post_documents::save_document(
        &p,
        a.grant(),
        &adopted.post_id,
        &moved.draft_revision,
        private,
        None,
    )
    .await
    .unwrap();

    let before: Vec<(String, String)> = sqlx::query_as(
        "SELECT slug,visibility FROM posts WHERE space='news' AND slug IN ('legacy','moved')",
    )
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(before, vec![("legacy".into(), "public".into())]);
    enqueue_post(
        &p,
        a.grant(),
        &adopted.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT slug,visibility FROM posts WHERE space='news' AND slug IN ('legacy','moved')",
    )
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(rows, vec![("moved".to_string(), "private".to_string())]);
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_private_is_refused_while_published_links_use_the_post() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "generation-a").await;
    activate_generation(&p).await;
    let b = save_b(&p, &a, &first).await;
    let mut link = crate::begin_write(&p).await.unwrap();
    crate::content_references::ensure_owned(&mut link, "post", "news", "articles", "article")
        .await
        .unwrap();
    let target = crate::content_references::owned(
        &mut **link,
        "post",
        "news",
        "articles",
        "article",
        crate::content_references::ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap()
    .key;
    sqlx::query(crate::sq(
        "INSERT INTO content_dependencies(source_kind,source_id,source_owner,phase,target_key,owner_key) VALUES('page',1,'home','published',$1,$2)",
    ))
    .bind(&target)
    .bind(&target)
    .execute(&mut **link)
    .await
    .unwrap();
    link.commit().await.unwrap();

    let refused = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &b.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await;

    assert!(matches!(refused, Err(DocumentError::Invalid(_))));
    assert!(public_pages_ready(&p).await.unwrap());
    assert_eq!(readers_see(&p).await, 1);
    let queued: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(queued, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn requests_that_change_no_public_reach_leave_public_output_open() {
    let (p, a, first) = fixture().await;
    activate_generation(&p).await;

    // Never published: nothing public to withdraw.
    let second =
        post_documents::create_document(&p, a.grant(), request(first.document.clone(), "second"))
            .await
            .unwrap();
    enqueue_post_removal(
        &p,
        a.grant(),
        &second.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(public_pages_ready(&p).await.unwrap());

    // Public stays public: a new version replaces the old one at activation.
    publish(&p, &a, &first.post_id, "1", "generation-a").await;
    activate_generation(&p).await;
    let mut edit = first.document.clone();
    edit.metadata.title = "A edited".into();
    let edited = post_documents::save_document(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        edit,
        None,
    )
    .await
    .unwrap();
    enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &edited.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(public_pages_ready(&p).await.unwrap());
    assert_eq!(readers_see(&p).await, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn a_private_published_post_can_be_removed_without_closing_public_output() {
    let (p, a, first) = fixture().await;
    let b = save_b(&p, &a, &first).await;
    publish(&p, &a, &first.post_id, &b.draft_revision, "generation-b").await;
    activate_generation(&p).await;

    enqueue_post_removal(
        &p,
        a.grant(),
        &first.post_id,
        &b.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(public_pages_ready(&p).await.unwrap());
    cleanup(p).await;
}
