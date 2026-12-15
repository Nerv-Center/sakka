//! Ownership survives SQL lock release, caller cancellation and worker panics.

use super::*;

#[tokio::test]
async fn operation_rejects_unreceipted_and_late_changes_and_preserves_errors() {
    let (tmp, pool) = fixture().await;
    let error = run(
        tmp.path().to_owned(),
        pool.clone(),
        move |operation| async move {
            assert!(
                operation
                    .write(Path::new("source.typ"), b"unreceipted")
                    .await
                    .is_err()
            );
            let tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            operation.finish(tx.commit().await).await?;
            assert!(
                operation
                    .write(Path::new("source.typ"), b"late")
                    .await
                    .is_err()
            );
            Err::<(), _>(ApiError::conflict("original conflict"))
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
}

#[tokio::test]
async fn failed_transaction_keeps_writers_and_source_readers_behind_restoration() {
    let (tmp, pool) = fixture().await;
    let key = tmp
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("filesystem-recovery", &key);
    let owner = tokio::spawn(run(tmp.path().to_owned(), pool.clone(), {
        let pool = pool.clone();
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            sqlx::query("INSERT INTO fs_mutation_proof VALUES (1, 'duplicate')")
                .execute(&mut *tx)
                .await?;
            Ok::<(), ApiError>(())
        }
    }));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value(&pool).await, "before", "SQL has released its locks");
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"after"
    );
    let mut writer = Box::pin(recovery::acquire(tmp.path(), &pool));
    let mut reader = Box::pin(recovery::read(tmp.path(), &pool));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut writer)
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut reader)
            .await
            .is_err()
    );
    resume.send(()).unwrap();
    assert!(owner.await.unwrap().is_err());
    let gate = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, writer)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
    drop(gate);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reader)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn panic_unwinds_sql_then_restores_files_before_propagating() {
    let (tmp, pool) = fixture().await;
    let owner = tokio::spawn(run(tmp.path().to_owned(), pool.clone(), {
        let pool = pool.clone();
        move |operation| async move {
            let mut tx = begin(&pool, &operation).await;
            operation.write(Path::new("source.typ"), b"after").await?;
            sqlx::query("UPDATE fs_mutation_proof SET value='after' WHERE id=1")
                .execute(&mut *tx)
                .await?;
            panic!("original mutation panic");
            #[allow(
                unreachable_code,
                reason = "the closure panics on purpose; the Ok only fixes its return type"
            )]
            Ok::<(), ApiError>(())
        }
    }));
    let error = owner.await.unwrap_err();
    assert!(error.is_panic());
    assert_eq!(
        *error.into_panic().downcast::<&str>().unwrap(),
        "original mutation panic"
    );
    assert_eq!(value(&pool).await, "before");
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
    assert!(journal::pending(tmp.path()).unwrap().is_empty());
}

#[tokio::test]
async fn cancelled_recovery_waiter_cannot_release_an_active_restore() {
    let (tmp, pool) = fixture().await;
    let id = uuid::Uuid::new_v4().to_string();
    let gate = gate::exclusive(tmp.path()).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sakka_db::filesystem_mutations::record(&mut tx, &id)
        .await
        .unwrap();
    let mut journal = journal::Journal::create(tmp.path(), &id).unwrap();
    journal.write(Path::new("source.typ"), b"after").unwrap();
    tx.rollback().await.unwrap();
    drop((journal, gate));
    let key = tmp
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("filesystem-recovery", &key);
    let caller = tokio::spawn({
        let (project, pool) = (tmp.path().to_owned(), pool.clone());
        async move { recovery::recover(&project, &pool).await }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    let mut next = Box::pin(recovery::acquire(tmp.path(), &pool));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut next)
            .await
            .is_err()
    );
    resume.send(()).unwrap();
    let _gate = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, next)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::read(tmp.path().join("source.typ")).unwrap(),
        b"before"
    );
}
