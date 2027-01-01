//! A generation cannot capture source while a mutation is unresolved.
//! Cancellation must leave the worker in control of its locks.
use super::*;
use crate::api::auth::credential_race_tests::install;
use crate::builder::enrichment::build_in_generation;
use crate::mutation_store::{gate_observe::counts, recovery};
use crate::publication::BuildGeneration;
use sakka_db::test_support::HANG_LIMIT;
use tokio::time::timeout;

#[tokio::test]
async fn build_source_capture_waits_for_recovery() {
    let tmp = TempDir::new().unwrap();
    let project = tmp.path();
    fs::write(project.join("sakka.toml"), "invalid = [").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let generation = BuildGeneration::begin(&project.join("public")).unwrap();
    let gate = recovery::acquire(project, &pool).await.unwrap();
    let (mut captured, resume) = install("build-source-capture", &project.to_string_lossy());
    let building = tokio::spawn(build_in_generation(
        project.into(),
        generation,
        false,
        pool,
        None,
        None,
        sakka_db::build_revision::Policy::Exact,
    ));
    let premature = timeout(std::time::Duration::from_millis(150), &mut captured)
        .await
        .is_ok();
    drop(gate);
    if !premature {
        timeout(HANG_LIMIT, &mut captured).await.unwrap().unwrap();
    }
    resume.send(()).unwrap();
    assert!(
        timeout(HANG_LIMIT, building)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    assert!(!premature, "build captured files during recovery");
}

async fn cancel_worker(flow: &'static str, protected: bool) {
    let tmp = TempDir::new().unwrap();
    let project = tmp.path();
    fs::write(
        project.join("sakka.toml"),
        "title='Test'\nbase_url='https://example.test'",
    )
    .unwrap();
    crate::commands::restore_default_theme(project).unwrap();
    fs::create_dir_all(project.join("content/blog/misc")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let output = project.join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    let owner = std::sync::Arc::downgrade(&generation.keep_writer());
    let (started, resume) = install(flow, &project.to_string_lossy());
    let building = tokio::spawn(build_in_generation(
        project.into(),
        generation,
        false,
        pool.clone(),
        None,
        None,
        sakka_db::build_revision::Policy::Exact,
    ));
    timeout(HANG_LIMIT, started).await.unwrap().unwrap();
    assert_eq!(counts(project).shared_held > 0, protected);
    let writer = tokio::spawn({
        let root = project.to_owned();
        async move {
            drop(recovery::acquire(&root, &pool).await.unwrap());
        }
    });
    timeout(HANG_LIMIT, async {
        if protected {
            while counts(project).exclusive_waiting != 1 {
                tokio::task::yield_now().await;
            }
        } else {
            while !writer.is_finished() {
                tokio::task::yield_now().await;
            }
        }
    })
    .await
    .unwrap();
    building.abort();
    assert!(
        timeout(HANG_LIMIT, building)
            .await
            .unwrap()
            .unwrap_err()
            .is_cancelled()
    );
    let paused = counts(project);
    let retained = owner.upgrade().is_some();
    resume.send(()).unwrap();
    timeout(HANG_LIMIT, writer).await.unwrap().unwrap();
    timeout(HANG_LIMIT, async {
        while owner.upgrade().is_some() || counts(project) != Default::default() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(counts(project), Default::default());
    if protected {
        assert!(
            paused.shared_held > 0 && paused.exclusive_waiting == 1,
            "{paused:?}"
        );
    } else {
        assert_eq!(paused, Default::default());
    }
    assert!(retained);
    assert!(crate::publication::Snapshot::open(&output).is_err());
}

#[tokio::test]
async fn build_lock_cancel_config_worker() {
    cancel_worker("build-config-worker", true).await;
}

#[tokio::test]
async fn build_lock_cancel_source_worker() {
    cancel_worker("build-source-worker", true).await;
}

#[tokio::test]
async fn build_lock_cancel_validation_worker() {
    cancel_worker("build-validation-worker", true).await;
}

#[tokio::test]
async fn build_lock_cancel_card_worker() {
    cancel_worker("build-cards", false).await;
}

#[tokio::test]
async fn build_lock_cancel_compression_worker() {
    cancel_worker("build-compress", false).await;
}
