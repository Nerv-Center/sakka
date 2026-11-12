//! Cancellation must not separate file work from its guards and database outcome.

use super::*;
use std::sync::{Arc, mpsc};
use std::time::Duration;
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
    tokio::time::timeout(Duration::from_secs(5), opened)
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
    tokio::time::timeout(Duration::from_secs(5), completed)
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
