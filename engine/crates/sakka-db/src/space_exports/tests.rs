use super::*;
use crate::test_support::{cleanup, pool, seed};
use sakka_content::navigation::identity::OwnedSnapshots;

#[tokio::test]
async fn export_receipts_follow_only_the_activated_generation() {
    let pool = pool().await;
    seed(&pool).await;
    let snapshots = OwnedSnapshots::default();
    capture(&pool, "generation-a", &snapshots).await.unwrap();
    capture(&pool, "generation-b", &snapshots).await.unwrap();
    assert!(get(&pool, "missing").await.unwrap().is_none());
    assert!(get(&pool, "generation-a").await.unwrap().is_some());
    retain_active(&pool, Some("generation-a")).await.unwrap();
    assert!(get(&pool, "generation-b").await.unwrap().is_none());
    assert!(get(&pool, "generation-a").await.unwrap().is_some());
    assert!(capture(&pool, "generation-a", &snapshots).await.is_err());
    cleanup(pool).await;
}
