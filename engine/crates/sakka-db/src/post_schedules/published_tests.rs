//! A finished publication ends the schedule that waits to publish the same or older text.
use super::explicit_save_tests::{save, schedule, setup};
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
