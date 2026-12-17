//! Cancellation must not separate file work from its guards and database outcome.

use super::*;
use std::sync::{Arc, mpsc};
use tokio::sync::{Mutex, oneshot};

async fn cancelled_write(rollback: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("source.typ");
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("CREATE TABLE mutation_results (value INTEGER NOT NULL)")
        .execute(&pool)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let guard = Arc::new(Mutex::new(()));
    let (started, opened) = oneshot::channel();
    let (release, blocked) = mpsc::channel();
    let (finished, completed) = oneshot::channel();
    let caller = tokio::spawn(run(state, {
        let (pool, path, guard) = (pool.clone(), path.clone(), guard.clone());
        move |_| async move {
            let held = guard.lock_owned().await;
            let mut tx = pool.begin().await?;
            sqlx::query("INSERT INTO mutation_results(value) VALUES(1)")
                .execute(&mut *tx)
                .await?;
            tokio::task::spawn_blocking({
                let path = path.clone();
                move || {
                    started.send(()).unwrap();
                    if blocked.recv().is_ok() {
                        std::fs::write(path, "Completed source")
                    } else {
                        Ok(())
                    }
                }
            })
            .await??;
            let result = if rollback {
                let error = sqlx::query("INSERT INTO mutation_results(missing_column) VALUES(2)")
                    .execute(&mut *tx)
                    .await
                    .unwrap_err();
                tokio::fs::remove_file(&path).await?;
                tx.rollback().await?;
                Err(ApiError::from(error))
            } else {
                tx.commit().await?;
                Ok(())
            };
            drop(held);
            let _ = finished.send(());
            result
        }
    }));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, opened)
        .await
        .expect("file work reached its gate")
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    let retained = guard.try_lock().is_err();
    release.send(()).unwrap();
    assert!(
        retained,
        "cancellation released the mutation's guard before its file work finished"
    );
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, completed)
        .await
        .expect("the detached mutation finishes")
        .unwrap();
    assert!(guard.try_lock().is_ok());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mutation_results")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, i64::from(!rollback));
    assert_eq!(path.exists(), !rollback);
    if !rollback {
        assert_eq!(std::fs::read_to_string(path).unwrap(), "Completed source");
    }
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn caller_cancellation_retains_resources_through_file_and_database_commit() {
    cancelled_write(false).await;
}

#[tokio::test]
async fn caller_cancellation_retains_resources_through_file_rollback() {
    cancelled_write(true).await;
}

#[tokio::test]
async fn an_attached_caller_receives_the_operation_error() {
    let tmp = tempfile::tempdir().unwrap();
    let state = Arc::new(
        crate::serve::test_app_state(tmp.path(), sakka_db::test_support::pool().await).await,
    );
    let error = run(state, |_| async {
        Err::<(), _>(ApiError::conflict("Synthetic conflict"))
    })
    .await
    .unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
    assert_eq!(error.1, "Synthetic conflict");
}

#[tokio::test]
#[should_panic(expected = "mutation panic remains visible")]
async fn an_attached_caller_receives_the_original_panic() {
    async fn operation() -> Result<(), ApiError> {
        panic!("mutation panic remains visible");
    }
    let tmp = tempfile::tempdir().unwrap();
    let state = Arc::new(
        crate::serve::test_app_state(tmp.path(), sakka_db::test_support::pool().await).await,
    );
    run(state, |_| operation()).await.unwrap();
}

/// A caller dropped while it waits on `run_owned` leaves the work running to
/// the end, and what the work returns is dropped once it ends, so a build
/// guard or project gate handed back by the work is still released.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owned_work_outlives_its_dropped_caller_and_drops_its_output() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Released(Arc<AtomicBool>);
    impl Drop for Released {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let released = Arc::new(AtomicBool::new(false));
    let (started, work_started) = oneshot::channel();
    let (resume, resumed) = oneshot::channel::<()>();
    let caller = tokio::spawn(run_owned::<_, crate::api::ApiError, _>({
        let released = released.clone();
        async move {
            started.send(()).unwrap();
            let _ = resumed.await;
            Ok(Released(released))
        }
    }));
    work_started.await.unwrap();
    caller.abort();
    assert!(caller.await.err().is_some_and(|error| error.is_cancelled()));
    assert!(!released.load(Ordering::SeqCst));
    resume
        .send(())
        .expect("dropping the caller must not cancel its owned work");
    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while !released.load(Ordering::SeqCst) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the output of owned work whose caller was dropped was never dropped"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}
