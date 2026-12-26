//! A finished publication ends the schedule that waits to publish the same or older text.
use super::explicit_save_tests::{save, save_knowing, schedule, setup};
use super::*;
use crate::post_documents::{PostDocumentState, SaveKind, get_document};
use crate::publications::posts::{enqueue_post, list_published_inputs};
use crate::publications::{Operation, start, succeed, terminal};
use crate::test_support::{TestWriter, cleanup};
use std::collections::BTreeSet;

async fn publish(p: &Pool, a: &TestWriter, s: &PostDocumentState) -> Operation {
    let request = uuid::Uuid::new_v4().to_string();
    enqueue_post(p, a.grant(), &s.post_id, &s.draft_revision, &request)
        .await
        .unwrap()
}
/// Finish the one publication that waits, as a build that succeeds does.
async fn finish(p: &Pool) {
    let (id, snapshot): (String, String) =
        sqlx::query_as("SELECT id,snapshot_json FROM publication_operations WHERE status='queued'")
            .fetch_one(p)
            .await
            .unwrap();
    let input: sakka_content::content::published_inputs::PublishedPostInput =
        serde_json::from_str(&snapshot).unwrap();
    start(p, &id, &id).await.unwrap();
    let overlay = list_published_inputs(p, Some(&input)).await.unwrap();
    let mut tx = crate::begin_write(p).await.unwrap();
    let written = BTreeSet::from([input.post_id.clone()]);
    crate::post_exports::record_in(&mut tx, &id, &overlay, &written)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(p, &id).await.unwrap();
    succeed(p, &id).await.unwrap();
}
async fn state(p: &Pool, post: &str) -> (String, i64) {
    sqlx::query_as(sq(
        "SELECT state,version FROM post_document_schedules WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap()
}
/// The number of times the post was published and the text readers get.
async fn live(p: &Pool, a: &TestWriter, post: &str) -> (Option<i64>, String) {
    let version = get_document(p, &a.reader(), post).await.unwrap();
    let inputs = list_published_inputs(p, None).await.unwrap();
    let raw = inputs.posts[0].envelope.raw().to_owned();
    (version.live_version, raw)
}
/// Run the scheduler after the time every schedule here has. Returns how many posts it
/// admitted and how many publications exist then.
async fn tick(p: &Pool) -> (usize, i64) {
    let due = "2030-01-02T00:00:00Z".parse::<jiff::Timestamp>().unwrap();
    let admitted = dispatch_due_posts(p, due).await.unwrap();
    let publications = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(p)
        .await
        .unwrap();
    (admitted, publications)
}

#[tokio::test]
async fn a_finished_publication_ends_the_schedule_of_its_revision() {
    let (p, a, s) = setup().await;
    let version: i64 = schedule(&p, &a, &s).await.version.parse().unwrap();
    publish(&p, &a, &s).await;
    assert_eq!(state(&p, &s.post_id).await, ("waiting".into(), version));
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await, ("cancelled".into(), version));
    assert_eq!(tick(&p).await, (0, 1));
    assert_eq!(live(&p, &a, &s.post_id).await.0, Some(1));
    cleanup(p).await;
}
#[tokio::test]
async fn a_finished_publication_ends_the_schedule_of_older_text() {
    let (p, a, s) = setup().await;
    schedule(&p, &a, &s).await;
    let newer = save(&p, &a, &s, SaveKind::Automatic, "newer text").await;
    publish(&p, &a, &newer).await;
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "cancelled");
    assert_eq!(tick(&p).await, (0, 1));
    let (version, text) = live(&p, &a, &s.post_id).await;
    assert_eq!(version, Some(1));
    assert!(text.contains("newer text"));
    cleanup(p).await;
}
#[tokio::test]
async fn publishing_an_older_revision_keeps_the_schedule_of_the_newer_text() {
    let (p, a, s) = setup().await;
    let newer = save(&p, &a, &s, SaveKind::Explicit, "newer text").await;
    schedule(&p, &a, &newer).await;
    publish(&p, &a, &s).await;
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "waiting");
    assert!(!live(&p, &a, &s.post_id).await.1.contains("newer text"));
    assert_eq!(tick(&p).await, (1, 2));
    finish(&p).await;
    let (version, text) = live(&p, &a, &s.post_id).await;
    assert_eq!(version, Some(2));
    assert!(text.contains("newer text"));
    cleanup(p).await;
}
#[tokio::test]
async fn a_failed_publication_keeps_the_schedule() {
    let (p, a, s) = setup().await;
    schedule(&p, &a, &s).await;
    let failed = publish(&p, &a, &s).await;
    start(&p, &failed.id, "failed-build").await.unwrap();
    terminal(&p, &failed.id, "failed", "Build failed")
        .await
        .unwrap();
    assert_eq!(state(&p, &s.post_id).await.0, "waiting");
    assert_eq!(tick(&p).await, (1, 2));
    finish(&p).await;
    assert_eq!(live(&p, &a, &s.post_id).await.0, Some(1));
    cleanup(p).await;
}
/// The schedule joins the publication of its own revision.
#[tokio::test]
async fn a_schedule_due_during_the_publication_of_its_revision_adds_none() {
    let (p, a, s) = setup().await;
    schedule(&p, &a, &s).await;
    publish(&p, &a, &s).await;
    assert_eq!(tick(&p).await, (0, 1));
    finish(&p).await;
    assert_eq!(tick(&p).await, (0, 1));
    assert_eq!(live(&p, &a, &s.post_id).await.0, Some(1));
    cleanup(p).await;
}
/// The schedule waits for the publication of the newer text, which then ends it.
#[tokio::test]
async fn a_schedule_due_during_the_publication_of_newer_text_adds_none() {
    let (p, a, s) = setup().await;
    schedule(&p, &a, &s).await;
    let newer = save(&p, &a, &s, SaveKind::Automatic, "newer text").await;
    publish(&p, &a, &newer).await;
    assert_eq!(tick(&p).await, (0, 1));
    finish(&p).await;
    assert_eq!(tick(&p).await, (0, 1));
    assert_eq!(state(&p, &s.post_id).await.0, "cancelled");
    assert!(live(&p, &a, &s.post_id).await.1.contains("newer text"));
    cleanup(p).await;
}
#[tokio::test]
async fn the_publication_of_a_schedule_leaves_it_admitted() {
    let (p, a, s) = setup().await;
    schedule(&p, &a, &s).await;
    assert_eq!(tick(&p).await, (1, 1));
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "admitted");
    assert_eq!(tick(&p).await, (0, 1));
    cleanup(p).await;
}
/// Text saved while its publication is built stays private when the build is done.
#[tokio::test]
async fn text_saved_during_the_publication_does_not_keep_the_schedule() {
    let (p, a, s) = setup().await;
    let known = schedule(&p, &a, &s).await.version;
    publish(&p, &a, &s).await;
    let explicit = SaveKind::Explicit;
    save_knowing(&p, &a, &s, explicit, "unfinished text", Some(&known)).await;
    assert_eq!(tick(&p).await, (0, 1));
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "cancelled");
    assert_eq!(tick(&p).await, (0, 1));
    let (version, text) = live(&p, &a, &s.post_id).await;
    assert_eq!(version, Some(1));
    assert!(!text.contains("unfinished text"));
    cleanup(p).await;
}
/// A schedule that follows an explicit save during a publication that fails waits on.
#[tokio::test]
async fn text_saved_during_a_failed_publication_is_published_at_its_time() {
    let (p, a, s) = setup().await;
    let known = schedule(&p, &a, &s).await.version;
    let failed = publish(&p, &a, &s).await;
    save_knowing(&p, &a, &s, SaveKind::Explicit, "newer text", Some(&known)).await;
    start(&p, &failed.id, "failed-build").await.unwrap();
    terminal(&p, &failed.id, "failed", "Build failed")
        .await
        .unwrap();
    assert_eq!(state(&p, &s.post_id).await.0, "waiting");
    assert_eq!(tick(&p).await, (1, 2));
    finish(&p).await;
    assert!(live(&p, &a, &s.post_id).await.1.contains("newer text"));
    cleanup(p).await;
}
/// Renaming a file gives the scheduled text a higher revision than the newer draft.
#[tokio::test]
async fn publishing_the_draft_ends_the_schedule_of_older_text_with_a_renamed_file() {
    let (p, a, s) = setup().await;
    let image = "#media(\"a.png\")";
    let scheduled = save(&p, &a, &s, SaveKind::Explicit, image).await;
    schedule(&p, &a, &scheduled).await;
    let draft = save(&p, &a, &scheduled, SaveKind::Automatic, "newer text").await;
    let renamed = [("a.png".to_owned(), "b.png".to_owned())];
    crate::post_documents::rewrite_draft_media(&p, a.grant(), &renamed)
        .await
        .unwrap();
    let saved_revision: i64 = sqlx::query_scalar(sq(
        "SELECT saved_revision FROM post_document_schedules WHERE post_id=$1",
    ))
    .bind(&s.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(saved_revision > draft.draft_revision.parse::<i64>().unwrap());
    publish(&p, &a, &draft).await;
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "cancelled");
    assert_eq!(tick(&p).await, (0, 1));
    assert!(live(&p, &a, &s.post_id).await.1.contains("newer text"));
    cleanup(p).await;
}
#[tokio::test]
async fn an_unpublish_keeps_the_schedule() {
    let (p, a, s) = setup().await;
    publish(&p, &a, &s).await;
    finish(&p).await;
    let newer = save(&p, &a, &s, SaveKind::Explicit, "newer text").await;
    schedule(&p, &a, &newer).await;
    let request = uuid::Uuid::new_v4().to_string();
    crate::publications::posts::enqueue_unpublish(&p, a.grant(), &s.post_id, 1, &request)
        .await
        .unwrap();
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "waiting");
    assert_eq!(tick(&p).await, (1, 3));
    finish(&p).await;
    assert!(live(&p, &a, &s.post_id).await.1.contains("newer text"));
    cleanup(p).await;
}
/// The upgrade names a schedule for every publication that waits, also for an unpublish.
#[tokio::test]
async fn an_unpublish_from_before_the_upgrade_keeps_the_schedule() {
    let (p, a, s) = setup().await;
    publish(&p, &a, &s).await;
    finish(&p).await;
    let newer = save(&p, &a, &s, SaveKind::Explicit, "newer text").await;
    let version = schedule(&p, &a, &newer).await.version;
    let request = uuid::Uuid::new_v4().to_string();
    let unpublish =
        crate::publications::posts::enqueue_unpublish(&p, a.grant(), &s.post_id, 1, &request)
            .await
            .unwrap();
    sqlx::query(sq(
        "UPDATE post_publication_claims SET replaces_schedule=$1 WHERE operation_id=$2",
    ))
    .bind(version.parse::<i64>().unwrap())
    .bind(&unpublish.id)
    .execute(&p)
    .await
    .unwrap();
    finish(&p).await;
    assert_eq!(state(&p, &s.post_id).await.0, "waiting");
    cleanup(p).await;
}

/// A post before the upgrade with the revisions 1 to 3, and a schedule of `scheduled`.
async fn old_post(p: &Pool, slug: &str, scheduled: i64) {
    let mut tx = crate::begin_write(p).await.unwrap();
    sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,draft_revision,created_at) VALUES($1,'news','notes',$1,3,0)"))
        .bind(slug).execute(&mut **tx).await.unwrap();
    for revision in 1..=3_i64 {
        sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,$2,'news','notes',$1,'raw','hash',1,0)"))
            .bind(slug).bind(revision).execute(&mut **tx).await.unwrap();
    }
    sqlx::query(sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,4,$2,'2030-01-01T00:00:00.000000000Z',1,0,$1,'waiting')"))
        .bind(slug).bind(scheduled).execute(&mut **tx).await.unwrap();
    tx.commit().await.unwrap();
}
#[tokio::test]
async fn the_upgrade_ends_the_schedules_of_published_text() {
    let p = crate::test_support::pool_at_version(138).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    // The slug, the scheduled revision, and the revisions that went live with where
    // they came from.
    let live: [(&str, i64, &[(i64, &str)]); 9] = [
        ("same", 2, &[(2, "editor")]),
        ("older", 1, &[(2, "editor")]),
        ("then-edited-as-file", 2, &[(2, "editor"), (3, "file")]),
        ("newer", 3, &[(2, "editor")]),
        ("unpublished", 1, &[(2, "editor"), (3, "unpublish")]),
        ("withdrawn", 1, &[(2, "editor")]),
        ("edited-as-file", 1, &[(2, "file")]),
        ("newer-than-published", 2, &[(1, "editor"), (3, "file")]),
        ("waits-in-its-file", 1, &[(1, "legacy")]),
    ];
    for (slug, scheduled, versions) in live {
        old_post(&p, slug, scheduled).await;
        for (version, (revision, origin)) in (1_i64..).zip(versions) {
            sqlx::query(sq("INSERT INTO post_document_versions(post_id,version,revision,raw_post,source_hash,publish_hash,origin,draft,published_at) VALUES($1,$2,$3,'raw','hash','hash',$4,$5,0)"))
                .bind(slug).bind(version).bind(revision).bind(origin).bind(*origin == "unpublish")
                .execute(&p).await.unwrap();
            sqlx::query(sq(
                "UPDATE post_document_heads SET live_version=$1 WHERE post_id=$2",
            ))
            .bind(version)
            .bind(slug)
            .execute(&p)
            .await
            .unwrap();
        }
    }
    sqlx::query("INSERT INTO post_public_retirements(post_id,retired_at) VALUES('withdrawn',0)")
        .execute(&p)
        .await
        .unwrap();
    // The slug, the scheduled revision and the state of the publication of revision 2.
    let operations = [
        ("op-queued", 1_i64, "queued"),
        ("op-building", 2, "building"),
        ("op-older", 3, "queued"),
        ("op-failed", 1, "failed"),
    ];
    for (resource, (slug, scheduled, status)) in (1_i64..).zip(operations) {
        old_post(&p, slug, scheduled).await;
        sqlx::query(sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$1,'post',$2,2,'{}',$3,0,0)"))
            .bind(slug).bind(resource).bind(status).execute(&p).await.unwrap();
        sqlx::query(sq("INSERT INTO post_publication_claims(operation_id,post_id,requested_by,space,category,slug) VALUES($1,$1,1,'news','notes',$1)"))
            .bind(slug).execute(&p).await.unwrap();
    }

    crate::test_support::finish_migrations(&p).await;

    let ended: Vec<String> = sqlx::query_scalar(
        "SELECT post_id FROM post_document_schedules WHERE state='cancelled' ORDER BY post_id",
    )
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(ended, ["older", "same", "then-edited-as-file"]);
    let replaced: Vec<(String, i64)> = sqlx::query_as(
        "SELECT operation_id,replaces_schedule FROM post_publication_claims \
         WHERE replaces_schedule IS NOT NULL ORDER BY operation_id",
    )
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(
        replaced,
        [("op-building".to_owned(), 4), ("op-queued".to_owned(), 4)]
    );
    cleanup(p).await;
}
