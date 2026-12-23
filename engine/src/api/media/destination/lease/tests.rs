//! Shared writers, including writers in other server processes, exclude removal.

use super::DestinationLease;
use axum::http::StatusCode;
use std::time::Duration;

const CHILD: &str = "SAKKA_TEST_DESTINATION_LOCK_PROJECT";

#[cfg(target_os = "linux")]
#[tokio::test]
async fn shared_lock_releases_after_last_clone_with_inherited_descriptor_open() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path();
    let lease = DestinationLease::shared(project, "archive").await.unwrap();
    let clone = lease.clone();
    let inherited = lease._lock._file.try_clone().unwrap();

    drop(lease);
    let refused = DestinationLease::exclusive(project, "archive").await;
    assert_eq!(refused.unwrap_err().0, StatusCode::CONFLICT);
    let other_writer = DestinationLease::shared(project, "archive").await.unwrap();
    drop(clone);
    let refused = DestinationLease::exclusive(project, "archive").await;
    assert_eq!(refused.unwrap_err().0, StatusCode::CONFLICT);
    drop(other_writer);

    let _edit = DestinationLease::exclusive(project, "archive")
        .await
        .unwrap();
    drop(inherited);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn exclusive_lock_releases_after_last_clone_with_inherited_descriptor_open() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path();
    let lease = DestinationLease::exclusive(project, "archive")
        .await
        .unwrap();
    let clone = lease.clone();
    let inherited = lease._lock._file.try_clone().unwrap();
    let other_edit = DestinationLease::exclusive(project, "other").await.unwrap();

    drop(lease);
    let refused = DestinationLease::shared(project, "archive").await;
    assert_eq!(refused.unwrap_err().0, StatusCode::CONFLICT);
    drop(clone);

    let refused = DestinationLease::shared(project, "other").await;
    assert_eq!(refused.unwrap_err().0, StatusCode::CONFLICT);
    let _writer = DestinationLease::shared(project, "archive").await.unwrap();
    drop(inherited);
    drop(other_edit);
}

#[tokio::test]
async fn exclusive_open_in_child() {
    let Some(project) = std::env::var_os(CHILD) else {
        return;
    };
    let project = std::path::Path::new(&project);
    let result = DestinationLease::exclusive(project, "archive").await;
    assert_eq!(result.unwrap_err().0, StatusCode::CONFLICT);
    crate::api::media_config::removal_tests::check_other_process(project).await;
    println!("writer observed");
}

#[tokio::test]
async fn backend_lock_is_shared_by_name_across_processes() {
    let root = tempfile::tempdir().unwrap();
    let site = "title='Test'\nbase_url=''\n[media.backends.local]\ntype='local'\n[media.backends.archive]\ntype='local'\n";
    std::fs::write(root.path().join("sakka.toml"), site).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let _transfer = crate::mutation_store::recovery::read(root.path(), &pool)
        .await
        .unwrap();
    let first = DestinationLease::shared(root.path(), "archive")
        .await
        .unwrap();
    let second = DestinationLease::shared(root.path(), "archive")
        .await
        .unwrap();
    drop(first);
    let _unrelated = DestinationLease::exclusive(root.path(), "other")
        .await
        .unwrap();
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "api::media::destination::lease::tests::exclusive_open_in_child",
            "--nocapture",
        ])
        .env(CHILD, root.path())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let child = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, command.output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(String::from_utf8_lossy(&child.stdout).contains("writer observed"));
    assert_eq!(
        std::fs::read_to_string(root.path().join("sakka.toml")).unwrap(),
        site
    );
    drop(second);
    let _edit = DestinationLease::exclusive(root.path(), "archive")
        .await
        .unwrap();
    let refused = DestinationLease::shared(root.path(), "archive")
        .await
        .unwrap_err();
    assert_eq!(refused.0, StatusCode::CONFLICT);
}

#[tokio::test(start_paused = true)]
async fn a_writer_outlasts_a_momentary_lock_test() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path();
    let test = DestinationLease::exclusive(project, "archive")
        .await
        .unwrap();
    let release = async {
        tokio::time::sleep(Duration::from_millis(40)).await;
        drop(test);
    };
    let (writer, ()) = tokio::join!(DestinationLease::shared(project, "archive"), release);
    writer.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_writer_gives_up_on_a_held_lock_after_a_tenth_of_a_second() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path();
    let _edit = DestinationLease::exclusive(project, "archive")
        .await
        .unwrap();
    let start = tokio::time::Instant::now();
    let refused = DestinationLease::shared(project, "archive").await;
    assert_eq!(refused.unwrap_err().status(), StatusCode::CONFLICT);
    assert!(start.elapsed() <= Duration::from_millis(110));
}
