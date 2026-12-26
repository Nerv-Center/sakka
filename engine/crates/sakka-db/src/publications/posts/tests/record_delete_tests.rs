//! Record deletion preserves reference guards, restores live copies and purges
//! finished identities. Export receipts are promoted without a compiler.
use super::*;
use crate::content_references::{self, ReferenceState};
use crate::publications::posts::tests::public_output_tests::publish;

async fn published() -> (
    Pool,
    crate::test_support::TestWriter,
    post_documents::PostDocumentState,
) {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    publish(&p, &a, &first.post_id, "1", "published").await;
    (p, a, first)
}

async fn remove(p: &Pool, a: &crate::test_support::TestWriter, post: &str) -> Operation {
    enqueue_post_removal(p, a.grant(), post, "1", &uuid::Uuid::new_v4().to_string())
        .await
        .unwrap()
}

async fn finish_removal(p: &Pool, op: &Operation) {
    crate::publications::start(p, &op.id, &op.id).await.unwrap();
    let overlay = list_published_inputs(p, None).await.unwrap();
    receipt(p, &op.id, &overlay).await;
    crate::post_exports::finish(p, &op.id).await.unwrap();
    crate::publications::succeed(p, &op.id).await.unwrap();
    crate::post_exports::retain_active(p, Some(&op.id))
        .await
        .unwrap();
}

async fn reference(p: &Pool, location: &PostLocation) -> content_references::ReferenceRecord {
    sqlx::query_as(crate::sq("SELECT r.* FROM content_references r JOIN content_references owner ON r.owner_key=owner.key WHERE r.kind='post' AND owner.kind='space' AND owner.slug=$1 AND r.category=$2 AND r.slug=$3 ORDER BY r.state LIMIT 1"))
        .bind(&location.space).bind(&location.category).bind(&location.slug).fetch_one(p).await.unwrap()
}

async fn indexed(p: &Pool) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='article'",
    )
    .fetch_one(p)
    .await
    .unwrap()
}

async fn deleted(p: &Pool, post: &str) -> Option<i64> {
    sqlx::query_scalar(crate::sq(
        "SELECT deleted_at FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap()
}

#[tokio::test]
async fn deleting_a_post_used_by_navigation_is_refused() {
    let (p, a, first) = published().await;
    let target = reference(&p, &first.location).await.key;
    sqlx::query(crate::sq("INSERT INTO content_dependencies(source_kind,source_id,source_owner,phase,target_key,owner_key) VALUES('page',1,'home','published',$1,$2)"))
        .bind(&target).bind(&target).execute(&p).await.unwrap();
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&p)
        .await
        .unwrap();
    let result = enqueue_post_removal(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await;
    assert!(result.is_err(), "linked post removal must be refused");
    assert!(matches!(result, Err(DocumentError::InUse)));
    assert_eq!(deleted(&p, &first.post_id).await, None);
    assert_eq!(indexed(&p).await, 1);
    assert_eq!(
        reference(&p, &first.location).await.state,
        ReferenceState::Active as i64
    );
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(after, before);
    cleanup(p).await;
}

#[tokio::test]
async fn deleting_trashes_the_reference_and_the_row() {
    let (p, a, first) = published().await;
    remove(&p, &a, &first.post_id).await;
    assert_eq!(
        reference(&p, &first.location).await.state,
        ReferenceState::Trashed as i64
    );
    assert_eq!(indexed(&p).await, 0);
    assert!(deleted(&p, &first.post_id).await.is_some());
    cleanup(p).await;
}

#[tokio::test]
async fn restoring_brings_back_the_row_and_republishes() {
    let (p, a, first) = published().await;
    let revision: i64 = sqlx::query_scalar(crate::sq(
        "SELECT revision FROM post_document_versions WHERE post_id=$1 AND version=1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    let removal = remove(&p, &a, &first.post_id).await;
    finish_removal(&p, &removal).await;
    let (_, operation) = post_documents::restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    let operation = operation.unwrap();
    assert_eq!(operation.status, "queued");
    assert_eq!(operation.revision, revision);
    assert_eq!(indexed(&p).await, 1, "restore must recreate the posts row");
    assert_eq!(
        reference(&p, &first.location).await.state,
        ReferenceState::Active as i64
    );
    let queued: Vec<(i64, String)> = sqlx::query_as(crate::sq("SELECT revision,status FROM publication_operations WHERE resource_id=$1 AND resource_kind='post' AND status='queued'"))
        .bind(removal.resource_id).fetch_all(&p).await.unwrap();
    assert_eq!(queued, vec![(revision, "queued".into())]);
    cleanup(p).await;
}

#[tokio::test]
async fn a_once_published_post_can_be_deleted_permanently() {
    let (p, a, first) = published().await;
    let live_hash: String = sqlx::query_scalar(crate::sq("SELECT v.source_hash FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1"))
        .bind(&first.post_id).fetch_one(&p).await.unwrap();
    let removal = remove(&p, &a, &first.post_id).await;
    finish_removal(&p, &removal).await;
    let result = post_documents::purge_retained_document(&p, a.grant(), &first.post_id, "1").await;
    assert!(
        result.is_ok(),
        "finished published removal must purge: {result:?}"
    );
    let purged = result.unwrap();
    assert_eq!(purged.location, first.location);
    assert!(purged.known_hashes.contains(&live_hash));
    assert!(purged.known_hashes.windows(2).all(|pair| pair[0] < pair[1]));
    for table in [
        "post_schedule_requests",
        "post_document_schedules",
        "post_document_creation_receipts",
        "post_document_save_receipts",
        "post_document_draft_slots",
        "post_document_binding_proofs",
        "post_document_catalog",
        "post_publication_claims",
        "post_public_retirements",
        "post_publication_resources",
        "post_published_sources",
        "post_route_reservations",
        "post_document_versions",
        "post_document_revisions",
        "post_document_heads",
        "post_export_routes",
        "post_export_inputs",
        "table_source_candidates",
    ] {
        let count: i64 = sqlx::query_scalar(crate::sq(&format!(
            "SELECT COUNT(*) FROM {table} WHERE post_id=$1"
        )))
        .bind(&first.post_id)
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    let sessions: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM authoring_sessions WHERE adopted_post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(sessions, 0);
    let operations: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM publication_operations WHERE resource_kind='post' AND resource_id=$1",
    ))
    .bind(removal.resource_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(operations, 0);
    assert_eq!(
        reference(&p, &first.location).await.state,
        ReferenceState::Deleted as i64
    );
    cleanup(p).await;
}

#[tokio::test]
async fn permanent_delete_frees_the_address_for_a_new_post() {
    let (p, a, first) = published().await;
    let removal = remove(&p, &a, &first.post_id).await;
    finish_removal(&p, &removal).await;
    let result = post_documents::purge_retained_document(&p, a.grant(), &first.post_id, "1").await;
    assert!(
        result.is_ok(),
        "purge must free the retained address: {result:?}"
    );
    let mut conn = p.acquire().await.unwrap();
    assert!(
        crate::posts::managed_at_in(&mut conn, "news", "articles", "article")
            .await
            .unwrap()
            .is_none()
    );
    drop(conn);
    post_documents::create_document(&p, a.grant(), request(first.document, "article"))
        .await
        .unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn permanent_delete_waits_for_queued_work() {
    let (p, a, first) = published().await;
    let removal = remove(&p, &a, &first.post_id).await;
    let result = post_documents::purge_retained_document(&p, a.grant(), &first.post_id, "1").await;
    assert!(
        matches!(result, Err(DocumentError::PublishingInProgress)),
        "{result:?}"
    );
    assert!(deleted(&p, &first.post_id).await.is_some());
    assert_eq!(
        crate::publications::get(&p, &removal.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "queued"
    );
    let versions: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(versions, 1);
    assert_eq!(indexed(&p).await, 0);
    assert_eq!(
        reference(&p, &first.location).await.state,
        ReferenceState::Trashed as i64
    );
    cleanup(p).await;
}

#[tokio::test]
async fn restoring_during_a_queued_removal_is_refused() {
    let (p, a, first) = published().await;
    remove(&p, &a, &first.post_id).await;
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&p)
        .await
        .unwrap();
    let result = post_documents::restore_revision(&p, a.grant(), &first.post_id, "1", "1").await;
    assert!(
        matches!(result, Err(DocumentError::PublishingInProgress)),
        "{result:?}"
    );
    assert_eq!(indexed(&p).await, 0);
    assert_eq!(
        reference(&p, &first.location).await.state,
        ReferenceState::Trashed as i64
    );
    assert!(deleted(&p, &first.post_id).await.is_some());
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(after, before);
    cleanup(p).await;
}

async fn reused_address() -> (
    Pool,
    crate::test_support::TestWriter,
    post_documents::PostDocumentState,
    post_documents::PostDocumentState,
    String,
    String,
) {
    let (p, a, first) = fixture().await;
    assert!(first.published_revision.is_none());
    assert!(first.live_version.is_none());
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let first_key = reference(&p, &first.location).await.key;
    let removal = remove(&p, &a, &first.post_id).await;
    finish_removal(&p, &removal).await;
    assert_eq!(
        content_references::find(&p, &first_key)
            .await
            .unwrap()
            .unwrap()
            .state,
        ReferenceState::Trashed as i64
    );
    let second = post_documents::create_document(
        &p,
        a.grant(),
        request(first.document.clone(), &first.location.slug),
    )
    .await
    .unwrap();
    assert_eq!(second.location, first.location);
    let second_key = reference(&p, &second.location).await.key;
    assert_ne!(first_key, second_key);
    (p, a, first, second, first_key, second_key)
}

#[tokio::test]
async fn purging_a_deleted_post_whose_address_was_reused_succeeds() {
    let (p, a, first, second, _, second_key) = reused_address().await;
    let row_before: (String, bool, Option<i64>, i64) = sqlx::query_as(
        "SELECT title,draft,author_id,file_mtime FROM posts WHERE space='news' AND category='articles' AND slug='article'",
    ).fetch_one(&p).await.unwrap();
    let purged = post_documents::purge_retained_document(&p, a.grant(), &first.post_id, "1").await;
    assert!(
        purged.is_ok(),
        "purge at a reused address must succeed: {purged:?}"
    );
    let first_heads: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(first_heads, 0);
    assert_eq!(
        post_documents::get_document(&p, &a.reader(), &second.post_id)
            .await
            .unwrap(),
        second
    );
    let row_after: (String, bool, Option<i64>, i64) = sqlx::query_as(
        "SELECT title,draft,author_id,file_mtime FROM posts WHERE space='news' AND category='articles' AND slug='article'",
    ).fetch_one(&p).await.unwrap();
    assert_eq!(row_after, row_before);
    let active = reference(&p, &second.location).await;
    assert_eq!(active.key, second_key);
    assert_eq!(active.state, ReferenceState::Active as i64);
    cleanup(p).await;
}

#[tokio::test]
async fn deleting_a_post_where_an_earlier_deleted_post_left_its_reference_succeeds() {
    let (p, a, first, second, first_key, second_key) = reused_address().await;
    let removal = enqueue_post_removal(
        &p,
        a.grant(),
        &second.post_id,
        &second.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await;
    assert!(
        removal.is_ok(),
        "delete beside an earlier Trash reference must succeed: {removal:?}"
    );
    let removal = removal.unwrap();
    assert_eq!(
        content_references::find(&p, &second_key)
            .await
            .unwrap()
            .unwrap()
            .state,
        ReferenceState::Trashed as i64
    );
    assert_eq!(
        content_references::find(&p, &first_key)
            .await
            .unwrap()
            .unwrap()
            .state,
        ReferenceState::Deleted as i64
    );
    let purged = post_documents::purge_retained_document(&p, a.grant(), &first.post_id, "1").await;
    assert!(
        purged.is_ok(),
        "purge beside a newer tombstone must succeed: {purged:?}"
    );
    assert_eq!(
        content_references::find(&p, &second_key)
            .await
            .unwrap()
            .unwrap()
            .state,
        ReferenceState::Trashed as i64
    );
    finish_removal(&p, &removal).await;
    let (restored, operation) =
        post_documents::restore_revision(&p, a.grant(), &second.post_id, "1", "1")
            .await
            .unwrap();
    assert_eq!(restored.post_id, second.post_id);
    assert!(operation.is_none());
    assert_eq!(indexed(&p).await, 1);
    let active = reference(&p, &second.location).await;
    assert_eq!(active.key, second_key);
    assert_eq!(active.state, ReferenceState::Active as i64);
    cleanup(p).await;
}

/// Its live version still says that it is public when the build of the
/// withdrawal failed, and nobody asked for that version again.
#[tokio::test]
async fn restoring_a_post_that_was_off_the_site_before_its_deletion_publishes_nothing() {
    for makes_private in [false, true] {
        for removal_fails in [false, true] {
            let case = format!("private: {makes_private}, removal fails: {removal_fails}");
            let (p, a, first) = published().await;
            let request = uuid::Uuid::new_v4().to_string();
            let mut revision = "1".to_owned();
            let withdrawal = if makes_private {
                let mut private = first.document.clone();
                private.metadata.visibility = "private".into();
                let saved = post_documents::save_document(
                    &p,
                    a.grant(),
                    &first.post_id,
                    "1",
                    private,
                    None,
                )
                .await
                .unwrap();
                revision = saved.draft_revision;
                enqueue_post(&p, a.grant(), &first.post_id, &revision, &request).await
            } else {
                enqueue_unpublish(&p, a.grant(), &first.post_id, 1, &request).await
            }
            .unwrap();
            crate::publications::terminal(&p, &withdrawal.id, "failed", "test")
                .await
                .unwrap();
            let removal = enqueue_post_removal(
                &p,
                a.grant(),
                &first.post_id,
                &revision,
                &uuid::Uuid::new_v4().to_string(),
            )
            .await
            .unwrap();
            if removal_fails {
                crate::publications::terminal(&p, &removal.id, "failed", "test")
                    .await
                    .unwrap();
            } else {
                finish_removal(&p, &removal).await;
            }

            let (restored, operation) =
                post_documents::restore_revision(&p, a.grant(), &first.post_id, &revision, "1")
                    .await
                    .unwrap();
            assert!(operation.is_none(), "{case}: {operation:?}");
            assert_eq!(
                restored.status.state,
                post_documents::PostState::Draft,
                "{case}"
            );
            let rows: Vec<bool> = sqlx::query_scalar("SELECT draft FROM posts")
                .fetch_all(&p)
                .await
                .unwrap();
            assert_eq!(rows, [true], "{case}");
            let sources = list_published_inputs(&p, None).await.unwrap();
            assert!(sources.posts.is_empty(), "{case}");
            cleanup(p).await;
        }
    }
}

/// The first removal took the post off the site, not a person who withdrew it.
#[tokio::test]
async fn restoring_a_public_post_that_was_deleted_twice_publishes_it_again() {
    let (p, a, first) = published().await;
    let failed = remove(&p, &a, &first.post_id).await;
    crate::publications::terminal(&p, &failed.id, "failed", "test")
        .await
        .unwrap();
    let removal = remove(&p, &a, &first.post_id).await;
    assert_ne!(removal.id, failed.id);
    finish_removal(&p, &removal).await;
    let (_, operation) = post_documents::restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    assert_eq!(operation.map(|op| op.status).as_deref(), Some("queued"));
    cleanup(p).await;
}
