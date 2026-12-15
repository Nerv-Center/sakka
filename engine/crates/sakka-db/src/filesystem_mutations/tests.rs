//! Actual SQL receipt outcomes, including commits without an acknowledgment.

use super::*;
use std::time::Duration;

#[tokio::test]
async fn committed_receipt_survives_a_lost_acknowledgment() {
    let pool = crate::test_support::pool().await;
    let id = uuid::Uuid::new_v4().to_string();
    let mut tx = pool.begin().await.unwrap();
    let receipt = record(&mut tx, &id).await.unwrap();
    assert_eq!(receipt.operation_id(), id);
    tx.commit().await.unwrap();
    // The client lost the response after the server committed; only SQL knows.
    assert_eq!(settle(&pool, &id).await.unwrap(), Outcome::Committed);
    assert_eq!(settle(&pool, &id).await.unwrap(), Outcome::Committed);
}

#[tokio::test]
async fn rolled_back_receipt_settles_as_aborted_idempotently() {
    let pool = crate::test_support::pool().await;
    let id = uuid::Uuid::new_v4().to_string();
    let mut tx = pool.begin().await.unwrap();
    record(&mut tx, &id).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(settle(&pool, &id).await.unwrap(), Outcome::Aborted);
    assert_eq!(settle(&pool, &id).await.unwrap(), Outcome::Aborted);
}

async fn waits_for_business_transaction(commit: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(tmp.path()).await;
    let id = uuid::Uuid::new_v4().to_string();
    let mut tx = pool.begin().await.unwrap();
    record(&mut tx, &id).await.unwrap();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let mut resolver = tokio::spawn({
        let (pool, id) = (pool.clone(), id.clone());
        async move {
            started.send(()).unwrap();
            settle(&pool, &id).await
        }
    });
    waiting.await.unwrap();
    let early = tokio::time::timeout(Duration::from_millis(200), &mut resolver).await;
    if commit {
        tx.commit().await.unwrap();
    } else {
        tx.rollback().await.unwrap();
    }
    assert!(early.is_err(), "absence was mistaken for a completed abort");
    let outcome = tokio::time::timeout(crate::test_support::HANG_LIMIT, resolver)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        outcome,
        if commit {
            Outcome::Committed
        } else {
            Outcome::Aborted
        }
    );
}

#[tokio::test]
async fn settlement_waits_for_an_unacknowledged_commit() {
    waits_for_business_transaction(true).await;
}

#[tokio::test]
async fn settlement_waits_for_an_unfinished_abort() {
    waits_for_business_transaction(false).await;
}

#[tokio::test]
async fn deferred_constraint_commit_failure_settles_as_aborted() {
    let pool = crate::test_support::pool().await;
    sqlx::query("CREATE TABLE receipt_parent (id BIGINT PRIMARY KEY)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE receipt_child (id BIGINT REFERENCES receipt_parent(id) DEFERRABLE INITIALLY DEFERRED)")
        .execute(&pool).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let mut tx = pool.begin().await.unwrap();
    record(&mut tx, &id).await.unwrap();
    sqlx::query("INSERT INTO receipt_child VALUES (1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(tx.commit().await.is_err());
    assert_eq!(settle(&pool, &id).await.unwrap(), Outcome::Aborted);
}

#[tokio::test]
async fn malformed_operation_ids_cannot_be_recorded_or_settled() {
    let pool = crate::test_support::pool().await;
    for id in [
        "../escape",
        "",
        "not-a-uuid",
        "00000000000000000000000000000000",
    ] {
        let mut tx = pool.begin().await.unwrap();
        assert!(record(&mut tx, id).await.is_err());
        tx.rollback().await.unwrap();
        assert!(settle(&pool, id).await.is_err());
    }
}

#[tokio::test]
async fn resolved_receipt_cleanup_is_bounded_and_eventually_empty() {
    let pool = crate::test_support::pool().await;
    let mut tx = pool.begin().await.unwrap();
    for _ in 0..260 {
        record(&mut tx, &uuid::Uuid::new_v4().to_string())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(prune_resolved(&pool).await.unwrap(), 256);
    assert_eq!(prune_resolved(&pool).await.unwrap(), 4);
    assert_eq!(prune_resolved(&pool).await.unwrap(), 0);
}
