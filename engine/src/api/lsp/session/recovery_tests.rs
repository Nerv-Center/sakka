//! Language-server snapshots wait for recovery and release source admission.
use super::*;

#[tokio::test]
async fn lsp_source_capture_waits_for_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &pool)
        .await
        .unwrap();
    let capacity = Arc::new(Semaphore::new(1));
    let permit = capacity.clone().acquire_owned().await.unwrap();
    let (mut captured, resume) = crate::api::auth::credential_race_tests::install(
        "lsp-source-capture",
        &tmp.path().to_string_lossy(),
    );
    let project = tmp.path().to_owned();
    let reader_pool = pool.clone();
    let reading = tokio::spawn(async move {
        capture_sources(project, &reader_pool, &LspAuth::Operator, permit).await
    });
    let premature = tokio::time::timeout(Duration::from_millis(150), &mut captured)
        .await
        .is_ok();
    drop(gate);
    if !premature {
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, &mut captured)
            .await
            .unwrap()
            .unwrap();
    }
    resume.send(()).unwrap();
    let (_, permit) = reading.await.unwrap().unwrap();
    drop(permit);
    assert_eq!(capacity.available_permits(), 1);
    assert!(!premature, "language server captured files during recovery");
    // Frozen editor input does not prevent subsequent source writes.
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        crate::mutation_store::recovery::acquire(tmp.path(), &pool),
    )
    .await
    .unwrap()
    .unwrap();
}
