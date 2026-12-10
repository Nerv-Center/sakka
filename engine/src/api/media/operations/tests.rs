//! A rebuild guard dropped where no build can be requested never panics.

use super::*;

async fn queue(directory: &std::path::Path) -> Arc<crate::builder::BuildQueue> {
    let pool = sakka_db::test_support::pool().await;
    crate::builder::BuildQueue::new(directory.into(), directory.join("public"), pool)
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
