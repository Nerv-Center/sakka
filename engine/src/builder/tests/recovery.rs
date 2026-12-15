//! A generation cannot capture source while an admitted mutation is unresolved.
use super::*;

#[tokio::test]
async fn build_source_capture_waits_for_recovery() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(tmp.path().join("sakka.toml"), "invalid = [").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let generation =
        crate::publication::BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &pool)
        .await
        .unwrap();
    let (mut captured, resume) = crate::api::auth::credential_race_tests::install(
        "build-source-capture",
        &tmp.path().to_string_lossy(),
    );
    let project = tmp.path().to_owned();
    let building = tokio::spawn(crate::builder::enrichment::build_in_generation(
        project, generation, false, pool, None, None,
    ));
    let premature = tokio::time::timeout(std::time::Duration::from_millis(150), &mut captured)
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
    assert!(building.await.unwrap().is_err());
    assert!(!premature, "build captured files during recovery");
}
