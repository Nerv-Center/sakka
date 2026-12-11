use super::*;
use crate::test_support::{cleanup, pool, seed};
use sakka_content::navigation::identity::OwnedSnapshots;

#[tokio::test]
async fn export_receipts_follow_only_the_activated_generation() {
    let pool = pool().await;
    seed(&pool).await;
    let snapshots = OwnedSnapshots::default();
    capture(&pool, "generation-a", &snapshots, &Default::default())
        .await
        .unwrap();
    capture(&pool, "generation-b", &snapshots, &Default::default())
        .await
        .unwrap();
    assert!(get(&pool, "missing").await.unwrap().is_none());
    assert!(get(&pool, "generation-a").await.unwrap().is_some());
    retain_active(&pool, Some("generation-a")).await.unwrap();
    assert!(get(&pool, "generation-b").await.unwrap().is_none());
    assert!(get(&pool, "generation-a").await.unwrap().is_some());
    assert!(
        capture(&pool, "generation-a", &snapshots, &Default::default())
            .await
            .is_err()
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn export_receipts_keep_the_keys_their_build_left_out() {
    let pool = pool().await;
    seed(&pool).await;
    let left_out = [
        sakka_content::navigation::ContentKey::new(),
        sakka_content::navigation::ContentKey::new(),
    ]
    .into();
    capture(&pool, "generation-a", &OwnedSnapshots::default(), &left_out)
        .await
        .unwrap();
    let stored = get(&pool, "generation-a").await.unwrap().unwrap();
    assert_eq!(stored.left_out, left_out);
    cleanup(pool).await;
}
