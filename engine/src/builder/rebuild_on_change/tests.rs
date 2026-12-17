//! A rebuild guard dropped where no build can be requested never panics,
//! and a failed write builds only when its commit may have landed.

use super::*;

async fn queue(directory: &std::path::Path) -> Arc<BuildQueue> {
    let pool = sakka_db::test_support::pool().await;
    BuildQueue::new(directory.into(), directory.join("public"), pool)
}

#[test]
fn a_changed_guard_dropped_outside_a_runtime_does_not_panic() {
    let directory = tempfile::TempDir::new().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let queue = runtime.block_on(queue(directory.path()));
    let before = queue.requested();

    let mut rebuild = RebuildOnChange::new(&queue);
    rebuild.changed();
    drop(rebuild);

    // No worker can start here, so nothing is left waiting for one.
    assert_eq!(queue.requested(), before);
}

#[tokio::test]
async fn a_changed_guard_dropped_with_a_poisoned_queue_does_not_panic() {
    let directory = tempfile::TempDir::new().unwrap();
    let queue = queue(directory.path()).await;
    let before = queue.requested();
    queue.poison_requests();

    let mut rebuild = RebuildOnChange::new(&queue);
    rebuild.changed();
    drop(rebuild);

    // No worker could finish a build here, so none is requested.
    assert_eq!(queue.requested(), before);
}

/// After a failed write, a build is requested only when the public change
/// counters moved since the write started, as a commit whose reply was lost
/// moves them. A public table change moves them through its trigger.
#[tokio::test]
async fn a_failed_write_builds_only_when_the_public_counters_moved() {
    let directory = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let queue = BuildQueue::new(
        directory.path().into(),
        directory.path().join("public"),
        pool.clone(),
    );
    let before = change_counters(&pool).await;
    assert!(before.is_some());
    let requested = queue.requested();

    build_if_changed_since(&queue, &pool, before).await;
    assert_eq!(
        queue.requested(),
        requested,
        "a write that changed nothing requested a build"
    );

    sqlx::query(
        "INSERT INTO spaces (slug, name, visibility) VALUES ('landed', 'landed', 'public')",
    )
    .execute(&pool)
    .await
    .unwrap();
    build_if_changed_since(&queue, &pool, before).await;
    assert_eq!(
        queue.requested(),
        requested + 1,
        "a failed write whose change landed requested no build"
    );
}
