//! Check page preview limits under contention and cancellation.

use super::*;
use std::sync::{Arc, Barrier};

#[test]
fn one_account_can_overlap_two_renders_and_another_can_use_the_rest() {
    let slots = Arc::new(PreviewSlots::default());
    let first = slots.try_acquire(10).unwrap();
    let _second = slots.try_acquire(10).unwrap();
    assert!(slots.try_acquire(10).is_none());
    let _third = slots.try_acquire(20).unwrap();
    let _fourth = slots.try_acquire(20).unwrap();
    assert!(slots.try_acquire(30).is_none());

    // The HTTP request can end before the blocking validation job.
    let validation = Arc::clone(&first);
    drop(first);
    assert!(slots.try_acquire(30).is_none());
    drop(validation);
    assert!(slots.try_acquire(20).is_none());
    assert!(slots.try_acquire(10).is_some());
    assert!(slots.try_acquire(30).is_some());
}

#[test]
fn cancelling_a_queued_sidebar_check_keeps_its_slot_until_the_job_finishes() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    let slots = Arc::new(PreviewSlots::default());
    let _first = slots.try_acquire(7).unwrap();
    runtime.block_on(async {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let held = tokio::task::spawn_blocking(move || wait.recv());
        {
            let permit = slots.try_acquire(7).unwrap();
            let validation =
                crate::builder::shared_sidebars(vec![], vec![], false, true, Some(permit));
            tokio::pin!(validation);
            let first_poll =
                std::future::poll_fn(|cx| std::task::Poll::Ready(validation.as_mut().poll(cx)))
                    .await;
            assert!(first_poll.is_pending());
        }
        // Dropping the request above does not cancel the queued job.
        assert!(slots.try_acquire(7).is_none());
        release.send(()).unwrap();
        held.await.unwrap().unwrap();
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert!(slots.try_acquire(7).is_some());
    });
}

#[test]
fn simultaneous_requests_observe_both_limits() {
    for (accounts, expected) in [([1; 6], 2), ([1, 2, 3, 4, 5, 6], 4)] {
        let slots = Arc::new(PreviewSlots::default());
        let start = Barrier::new(accounts.len());
        let acquire = |id| {
            start.wait();
            slots.try_acquire(id)
        };
        let permits = std::thread::scope(|scope| {
            let jobs = accounts.map(|id| scope.spawn(move || acquire(id)));
            jobs.map(|job| job.join().unwrap())
        });
        assert_eq!(permits.iter().flatten().count(), expected);
        drop(permits);
        let _fresh = [1, 1, 2, 2].map(|id| slots.try_acquire(id).unwrap());
    }
}

#[test]
fn permits_can_be_released_and_reused_after_a_panic() {
    let slots = Arc::new(PreviewSlots::default());
    let first = slots.try_acquire(7).unwrap();
    let panic = std::panic::catch_unwind(|| {
        let _owners = slots.owners.lock().unwrap();
        panic!("interrupt a slot lookup");
    });
    assert!(panic.is_err());
    drop(first);
    let _second = slots.try_acquire(7).unwrap();
    let _replacement = slots.try_acquire(7).unwrap();
    assert!(slots.try_acquire(7).is_none());
}
