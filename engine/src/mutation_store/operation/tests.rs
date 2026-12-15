//! Real SQL/filesystem outcomes and cancellation of waiting versus admitted work.

use super::*;
use crate::mutation_store::{gate, journal};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

mod coordination_tests;
mod process_tests;

async fn fixture() -> (tempfile::TempDir, Pool) {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    sqlx::query("CREATE TABLE fs_mutation_proof (id BIGINT PRIMARY KEY, value TEXT NOT NULL)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO fs_mutation_proof VALUES (1, 'before')")
        .execute(&pool)
        .await
        .unwrap();
    std::fs::write(tmp.path().join("source.typ"), b"before").unwrap();
    (tmp, pool)
}

async fn value(pool: &Pool) -> String {
    sqlx::query_scalar("SELECT value FROM fs_mutation_proof WHERE id=1")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn begin(pool: &Pool, operation: &Operation) -> sakka_db::Transaction<'static> {
    let mut tx = pool.begin().await.unwrap();
    operation
        .enlist(
            sakka_db::filesystem_mutations::record(&mut tx, operation.id())
                .await
                .unwrap(),
        )
        .await
        .unwrap();
    tx
}

#[tokio::test]
async fn successful_commit_keeps_files_and_sql_and_removes_the_journal() {
    let (tmp, pool) = fixture().await;
    run(tmp.path().to_owned(), pool.clone(), {
        let pool = pool.clone();
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            sqlx::query("UPDATE fs_mutation_proof SET value='after' WHERE id=1")
                .execute(&mut *tx)
                .await?;
            operation.finish(tx.commit().await).await
        }
    })
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    assert_eq!(value(&pool).await, "after");
    assert!(journal::pending(tmp.path()).unwrap().is_empty());
}

#[tokio::test]
async fn statement_error_restores_files_after_the_transaction_aborts() {
    let (tmp, pool) = fixture().await;
    let attempted = Arc::new(AtomicBool::new(false));
    let result = run(tmp.path().to_owned(), pool.clone(), {
        let (pool, attempted) = (pool.clone(), attempted.clone());
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            attempted.store(true, Ordering::SeqCst);
            sqlx::query("INSERT INTO fs_mutation_proof VALUES (1, 'duplicate')")
                .execute(&mut *tx)
                .await?;
            operation.finish(tx.commit().await).await
        }
    })
    .await;
    assert!(result.is_err());
    assert!(
        attempted.load(Ordering::SeqCst),
        "the test never applied its file write"
    );
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
    assert_eq!(value(&pool).await, "before");
    assert!(journal::pending(tmp.path()).unwrap().is_empty());
}

#[tokio::test]
async fn actual_commit_with_a_lost_acknowledgment_keeps_the_new_state() {
    let (tmp, pool) = fixture().await;
    run(tmp.path().to_owned(), pool.clone(), {
        let pool = pool.clone();
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            sqlx::query("UPDATE fs_mutation_proof SET value='after' WHERE id=1")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            operation
                .finish(Err::<(), _>(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "synthetic lost acknowledgment",
                )))
                .await
        }
    })
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    assert_eq!(value(&pool).await, "after");
    assert!(journal::pending(tmp.path()).unwrap().is_empty());
}

#[tokio::test]
async fn final_commit_failure_restores_the_old_state() {
    let (tmp, pool) = fixture().await;
    sqlx::query("CREATE TABLE fs_parent (id BIGINT PRIMARY KEY)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE fs_child (id BIGINT REFERENCES fs_parent(id) DEFERRABLE INITIALLY DEFERRED)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let attempted = Arc::new(AtomicBool::new(false));
    let result = run(tmp.path().to_owned(), pool.clone(), {
        let (pool, attempted) = (pool.clone(), attempted.clone());
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            sqlx::query("UPDATE fs_mutation_proof SET value='after' WHERE id=1")
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO fs_child VALUES (999)")
                .execute(&mut *tx)
                .await?;
            let result = tx.commit().await;
            assert!(result.is_err(), "fixture did not fail COMMIT");
            attempted.store(true, Ordering::SeqCst);
            operation.finish(result).await
        }
    })
    .await;
    assert!(result.is_err());
    assert!(attempted.load(Ordering::SeqCst));
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
    assert_eq!(value(&pool).await, "before");
}

struct DropProbe(Arc<AtomicBool>);
impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn cancelled_admission_releases_its_payload_without_starting_work() {
    let (tmp, pool) = fixture().await;
    let owner = gate::exclusive(tmp.path()).await.unwrap();
    let called = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let probe = DropProbe(dropped.clone());
    let (started, waiting) = tokio::sync::oneshot::channel();
    let caller = tokio::spawn({
        let (project, called) = (tmp.path().to_owned(), called.clone());
        async move {
            started.send(()).unwrap();
            run(project, pool, move |_| async move {
                let _probe = probe;
                called.store(true, Ordering::SeqCst);
                Ok::<(), ApiError>(())
            })
            .await
        }
    });
    waiting.await.unwrap();
    assert!(!caller.is_finished(), "admission ignored the current owner");
    caller.abort();
    let _ = caller.await;
    drop(owner);
    let _next = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        gate::exclusive(tmp.path()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(dropped.load(Ordering::SeqCst));
    assert!(!called.load(Ordering::SeqCst));
}

#[tokio::test]
async fn cancellation_after_admission_retains_the_gate_until_commit() {
    let (tmp, pool) = fixture().await;
    let (started, waiting) = tokio::sync::oneshot::channel();
    let (release, resume) = tokio::sync::oneshot::channel();
    let (completed, completion) = tokio::sync::oneshot::channel();
    let caller = tokio::spawn(run(tmp.path().to_owned(), pool.clone(), {
        let pool = pool.clone();
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            started.send(()).unwrap();
            resume.await.unwrap();
            operation.write(Path::new("source.typ"), b"after").await?;
            sqlx::query("UPDATE fs_mutation_proof SET value='after' WHERE id=1")
                .execute(&mut *tx)
                .await?;
            operation.finish(tx.commit().await).await?;
            completed.send(()).unwrap();
            Ok::<(), ApiError>(())
        }
    }));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, waiting)
        .await
        .unwrap()
        .unwrap();
    caller.abort();
    assert!(matches!(caller.await, Err(error) if error.is_cancelled()));
    let mut next = Box::pin(gate::exclusive(tmp.path()));
    let early = tokio::time::timeout(Duration::from_millis(100), &mut next).await;
    release.send(()).unwrap();
    assert!(
        early.is_err(),
        "admitted work released its owner on cancellation"
    );
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, completion)
        .await
        .unwrap()
        .unwrap();
    let _next = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, next)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    assert_eq!(value(&pool).await, "after");
}
