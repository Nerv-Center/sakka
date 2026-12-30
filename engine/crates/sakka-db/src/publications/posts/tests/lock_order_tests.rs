//! PostgreSQL row lock order of a post publication that finishes.
//! SQLite allows one write transaction at a time and has no row locks.
use super::*;

/// See [`crate::publications::lock_order_tests::finishes_behind_its_space`].
#[tokio::test]
async fn a_post_publication_waits_for_its_space_before_it_changes_the_post() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "g1").await.unwrap();
    let overlay = list_published_inputs(&p, Some(&input)).await.unwrap();
    receipt(&p, "g1", &overlay).await;
    crate::post_exports::finish(&p, "g1").await.unwrap();
    crate::publications::lock_order_tests::finishes_behind_its_space(&p, "news", &op.id).await;
    cleanup(p).await;
}
