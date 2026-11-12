//! Watcher capture must not enter its source-reading phase during recovery.

#[tokio::test]
async fn watcher_capture_waits_for_project_recovery() {
    let project = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let gate = crate::mutation_store::recovery::acquire(project.path(), &pool)
        .await
        .unwrap();
    let (mut started, resume) = crate::api::auth::credential_race_tests::install(
        "watcher-capture",
        &project.path().to_string_lossy(),
    );
    let capture = tokio::spawn({
        let (path, pool) = (project.path().to_owned(), pool.clone());
        async move {
            super::synchronize(
                &mut super::managed_events::ManagedRenames::default(),
                &pool,
                &path,
                &[],
            )
            .await
        }
    });
    let early = tokio::time::timeout(std::time::Duration::from_millis(150), &mut started)
        .await
        .is_ok();
    drop(gate);
    if !early {
        tokio::time::timeout(std::time::Duration::from_secs(5), started)
            .await
            .unwrap()
            .unwrap();
    }
    resume.send(()).unwrap();
    capture.await.unwrap().unwrap();
    assert!(
        !early,
        "watcher started source capture while recovery owned the project"
    );
}
