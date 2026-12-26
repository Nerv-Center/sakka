//! Received uploads that wait for a processing slot.

use super::*;
use tokio::sync::OwnedSemaphorePermit;

/// A completely received upload and the processing slots it waits for.
async fn queued(
    project: &Path,
    state: &Arc<AppState>,
    session: &str,
) -> (
    JoinHandle<axum::response::Response>,
    Vec<OwnedSemaphorePermit>,
) {
    let slots = state.conversion_semaphore.clone();
    let busy: Vec<_> = std::iter::from_fn(|| slots.clone().try_acquire_owned().ok()).collect();
    let upload = OpenUpload::receiving(state, session, "queued.pdf").await;
    upload.send(END).await;
    until(|| matches!(temporary_files(project)[..], [(_, 1..)])).await;
    (upload.answer, busy)
}

#[tokio::test]
async fn a_received_upload_is_stored_after_20_minutes_in_the_queue() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let (answer, busy) = queued(project.path(), &state, &session).await;
    tokio::time::sleep(Duration::from_secs(20 * 60)).await;
    drop(busy);
    let (status, body) = read(working(answer).await.unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(is_stored(&state, "queued.pdf").await);
}

#[tokio::test]
async fn a_received_upload_leaves_the_queue_after_30_minutes_in_total() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let started = Instant::now();
    let (answer, _busy) = queued(project.path(), &state, &session).await;
    let answer = answer.await.unwrap();
    assert_eq!(answer.status(), StatusCode::GATEWAY_TIMEOUT);
    let waited = started.elapsed();
    assert!(waited > Duration::from_secs(1799), "{waited:?}");
    assert!(waited < Duration::from_secs(1831), "{waited:?}");
    until(|| temporary_files(project.path()).is_empty()).await;
    assert!(!is_stored(&state, "queued.pdf").await);
}

#[tokio::test]
async fn a_server_shutdown_ends_the_wait_for_a_slot() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let (answer, _busy) = queued(project.path(), &state, &session).await;
    let stopping = Instant::now();
    state.upload_stop.send_replace(true);
    let (status, body) = read(answer.await.unwrap()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("The server is shutting down."), "{body}");
    assert!(stopping.elapsed() < Duration::from_secs(1));
    until(|| temporary_files(project.path()).is_empty()).await;
    assert!(!is_stored(&state, "queued.pdf").await);
}
