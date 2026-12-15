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
    assert!(matches!(
        later.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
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
    let pool = sakka_db::test_support::pool().await;
    let queue = BuildQueue::new(temp.path().into(), temp.path().join("public"), pool);
    let first = queue.request();
    let second = queue.request();
    let (first, second) = tokio::join!(first, second);
    assert!(first.unwrap().is_err());
    assert!(second.unwrap().is_err());
}

/// A settings save must rebuild the site even when too many builds are
/// tracked to give this one an id.
#[tokio::test]
async fn a_full_tracking_table_still_requests_the_background_build() {
    let temp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let queue = BuildQueue::new(temp.path().into(), temp.path().join("public"), pool);
    {
        // A build is running, so new requests wait for it instead of
        // starting a worker, and every tracking slot holds a waiting job.
        let mut requests = queue.requests.lock().unwrap();
        requests.running = true;
        let mut ticket = 1;
        while requests.jobs.accept(ticket).is_some() {
            ticket += 1;
        }
    }
    let before = queue.requested();

    assert!(queue.build_background_tracked().is_none());
    assert_eq!(queue.requested(), before + 1);
}

fn page_draft(title: &str) -> sakka_content::page_document::PageDraft {
    sakka_content::page_document::PageDraft {
        title: title.into(),
        document: Default::default(),
        in_nav: true,
        nav_order: 0,
    }
}

#[tokio::test]
async fn page_promotion_waits_for_existing_build_writer() {
    let temp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::page_drafts::create(&pool, "game", &page_draft("Published"), "blank-sections")
        .await
        .unwrap();
    sakka_db::page_drafts::promote(&pool, "game", 0)
        .await
        .unwrap()
        .unwrap();
    sakka_db::page_drafts::save(&pool, "game", &page_draft("Candidate"), 0)
        .await
        .unwrap();
    let output = temp.path().join("public");
    let generation = pipeline::begin(output.clone()).await.unwrap();
    let writer = generation.keep_writer();
    let queue = BuildQueue::new(temp.path().into(), output, pool.clone());
    let (started_tx, started_rx) = oneshot::channel();
    let mut publish = tokio::spawn(async move {
        started_tx.send(()).unwrap();
        sakka_db::test_support::enqueue_page(&queue.pool, "game", 1, "test-request")
            .await
            .unwrap()
            .unwrap();
        queue.build().await
    });
    started_rx.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), &mut publish)
            .await
            .is_err()
    );
    assert_eq!(
        sakka_db::page_drafts::list_published(&pool).await.unwrap()[0]
            .draft
            .title,
        "Published"
    );
    // Consuming/dropping the generation must not release the retained owner.
    drop(generation);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), &mut publish)
            .await
            .is_err()
    );
    drop(writer);
    // Missing project config forces a real failure, which restores the snapshot.
    assert!(publish.await.unwrap().is_err());
    assert_eq!(
        sakka_db::page_drafts::list_published(&pool).await.unwrap()[0]
            .draft
            .title,
        "Published"
    );
}

#[tokio::test]
async fn rollback_retains_writer_until_competing_build_can_read_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::page_drafts::create(&pool, "game", &page_draft("Published"), "blank-sections")
        .await
        .unwrap();
    sakka_db::page_drafts::promote(&pool, "game", 0)
        .await
        .unwrap()
        .unwrap();
    sakka_db::page_drafts::save(&pool, "game", &page_draft("Candidate"), 0)
        .await
        .unwrap();
    let output = temp.path().join("public");
    let generation = pipeline::begin(output.clone()).await.unwrap();
    let writer = generation.keep_writer();
    let previous = sakka_db::page_drafts::promote(&pool, "game", 1)
        .await
        .unwrap()
        .unwrap();
    // This is the failed renderer's ownership transition: its generation is
    // gone, but rollback still holds the original cross-process file lock.
    drop(generation);
    let other_pool = pool.clone();
    let mut competing = tokio::spawn(async move {
        let _generation = pipeline::begin(output).await.unwrap();
        sakka_db::page_drafts::list_published(&other_pool)
            .await
            .unwrap()[0]
            .draft
            .title
            .clone()
    });
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), &mut competing)
            .await
            .is_err()
    );
    assert!(
        sakka_db::page_drafts::restore_published(&pool, "game", 1, &previous)
            .await
            .unwrap()
    );
    drop(writer);
    assert_eq!(competing.await.unwrap(), "Published");
}

#[tokio::test]
async fn idle_waits_for_a_background_build_to_finish() {
    let temp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let queue = BuildQueue::new(temp.path().into(), temp.path().join("public"), pool);
    queue.requests.lock().unwrap().running = true;
    let waiting = tokio::spawn({
        let queue = queue.clone();
        async move { queue.idle().await }
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!waiting.is_finished(), "idle returned while a build runs");
    queue.requests.lock().unwrap().running = false;
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, waiting)
        .await
        .expect("idle after the build")
        .unwrap();
}
