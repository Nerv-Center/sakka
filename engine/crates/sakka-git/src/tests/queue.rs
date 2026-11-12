//! Source capture waits for the host's recovered project lease.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Semaphore;

#[tokio::test(flavor = "current_thread")]
async fn queue_waits_for_source_admission_before_recording_files() {
    let project = TempDir::new().unwrap();
    setup_project(project.path());
    let repo = Repository::open(project.path()).unwrap();
    let initial = repo.head().unwrap().target().unwrap();
    std::fs::write(
        project.path().join("themes/default/layout.html"),
        "uncertain source",
    )
    .unwrap();
    let permits = Arc::new(Semaphore::new(0));
    let calls = Arc::new(AtomicUsize::new(0));
    let queue = CommitQueue::spawn(project.path().to_owned(), std::time::Duration::ZERO, {
        let (permits, calls) = (permits.clone(), calls.clone());
        move || {
            let (permits, calls) = (permits.clone(), calls.clone());
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok::<_, anyhow::Error>(permits.acquire_owned().await?)
            }
        }
    });
    let mut client = tokio::spawn(async move { queue.commit("Capture".into()).await });
    let early = tokio::time::timeout(std::time::Duration::from_millis(150), &mut client).await;
    let before_admission = repo.head().unwrap().target().unwrap();
    permits.add_permits(1);
    match early {
        Ok(result) => result.unwrap(),
        Err(_) => client.await.unwrap(),
    }
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "Git queue ignored source admission"
    );
    assert_eq!(
        before_admission, initial,
        "uncertain source entered history"
    );
    assert_ne!(repo.head().unwrap().target().unwrap(), initial);
}

#[tokio::test(flavor = "current_thread")]
async fn unavailable_source_admission_finishes_waiters_without_recording_files() {
    let project = TempDir::new().unwrap();
    setup_project(project.path());
    let repo = Repository::open(project.path()).unwrap();
    let initial = repo.head().unwrap().target().unwrap();
    std::fs::write(
        project.path().join("themes/default/layout.html"),
        "uncertain source",
    )
    .unwrap();
    let queue = CommitQueue::spawn(
        project.path().to_owned(),
        std::time::Duration::ZERO,
        || async { Err::<(), _>(anyhow::anyhow!("injected source refusal")) },
    );
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        queue.commit("Refused".into()),
    )
    .await
    .unwrap();
    assert_eq!(repo.head().unwrap().target().unwrap(), initial);
}

#[test]
fn runtime_cancellation_cannot_release_a_blocking_capture_lease() {
    struct Lease {
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
        dropped: std::sync::mpsc::Sender<()>,
    }
    impl Drop for Lease {
        fn drop(&mut self) {
            drop(self.permit.take());
            let _ = self.dropped.send(());
        }
    }
    let project = TempDir::new().unwrap();
    setup_project(project.path());
    std::fs::write(
        project.path().join("themes/default/layout.html"),
        "captured source",
    )
    .unwrap();
    let repo_mutex = crate::repo_lock(project.path());
    let repo_guard = repo_mutex.lock().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let permits = Arc::new(Semaphore::new(1));
    let (started_tx, started) = tokio::sync::oneshot::channel();
    let started_tx = Arc::new(std::sync::Mutex::new(Some(started_tx)));
    let (dropped_tx, dropped) = std::sync::mpsc::channel();
    let queue = runtime.block_on(async {
        CommitQueue::spawn(project.path().to_owned(), std::time::Duration::ZERO, {
            let permits = permits.clone();
            move || {
                let (permits, started_tx, dropped_tx) =
                    (permits.clone(), started_tx.clone(), dropped_tx.clone());
                async move {
                    let permit = permits.acquire_owned().await?;
                    let _ = started_tx.lock().unwrap().take().unwrap().send(());
                    Ok::<_, anyhow::Error>(Lease {
                        permit: Some(permit),
                        dropped: dropped_tx,
                    })
                }
            }
        })
    });
    runtime.block_on(async {
        queue.commit_fire_and_forget("Capture".into());
        tokio::time::timeout(std::time::Duration::from_secs(5), started)
            .await
            .unwrap()
            .unwrap();
    });
    runtime.shutdown_background();
    assert_eq!(
        permits.available_permits(),
        0,
        "runtime cancellation released the live capture lease"
    );
    drop(repo_guard);
    dropped
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(permits.available_permits(), 1);
}
