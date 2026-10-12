//! Request tickets retain failures and separate changes made during an active build.

use super::*;

#[tokio::test]
async fn coalesced_waiters_receive_build_failure() {
    let mut requests = Requests::default();
    let (first, start) = requests.enqueue();
    assert!(start);
    let (second, start) = requests.enqueue();
    assert!(!start);
    let through = requests.next;
    assert!(!requests.complete(through, Err("render failed".into())));
    assert_eq!(first.await.unwrap().unwrap_err(), "render failed");
    assert_eq!(second.await.unwrap().unwrap_err(), "render failed");
}

#[tokio::test]
async fn request_during_build_waits_for_followup_even_after_failure() {
    let mut requests = Requests::default();
    let (first, _) = requests.enqueue();
    let through = requests.next;
    let (mut later, start) = requests.enqueue();
    assert!(!start);
    assert!(requests.complete(through, Err("first build failed".into())));
    assert!(first.await.unwrap().is_err());
    assert!(matches!(later.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
    assert!(!requests.complete(requests.next, Ok(BuildReport::default())));
    assert!(later.await.unwrap().is_ok());
}

#[tokio::test]
async fn dropped_waiter_does_not_discard_followup_request() {
    let mut requests = Requests::default();
    let (first, _) = requests.enqueue();
    let through = requests.next;
    drop(first);
    let (later, _) = requests.enqueue();
    assert!(requests.complete(through, Ok(BuildReport::default())));
    assert!(!requests.complete(requests.next, Err("followup failed".into())));
    assert_eq!(later.await.unwrap().unwrap_err(), "followup failed");
}

#[tokio::test]
async fn actual_queue_propagates_failure_to_all_callers() {
    let temp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::init_in_memory().await.unwrap();
    let queue = BuildQueue::new(temp.path().into(), temp.path().join("public"), pool);
    let first = queue.request();
    let second = queue.request();
    let (first, second) = tokio::join!(first, second);
    assert!(first.unwrap().is_err());
    assert!(second.unwrap().is_err());
}
