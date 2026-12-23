//! Disk checks while a file arrives, and the cleanup of a server that crashed.

use super::*;
use axum::http::StatusCode;
use sakka_db::test_support::HANG_LIMIT;
use std::time::{Duration, Instant};

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Waits for `folder` to hold exactly `expected`. A virus scanner can delay
/// the removal of a file on Windows.
async fn until_names(folder: &Path, expected: &[&str]) {
    let started = Instant::now();
    while names(folder) != expected {
        assert!(started.elapsed() < HANG_LIMIT, "{:?}", names(folder));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_file_is_refused_once_its_bytes_reach_the_free_space_floor() {
    let project = tempfile::tempdir().unwrap();
    let mut file = ReceivedFile::create(project.path(), "a.pdf", 0)
        .await
        .unwrap();
    file = file.append(vec![1; 1000]).await.unwrap();
    assert_eq!(names(&directory(project.path())).len(), 1);
    file.floor = u64::MAX;
    let error = file.append(vec![1; 1000]).await.err().unwrap();
    assert_eq!(error.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(
        error.1,
        "Could not upload a.pdf: the server's disk is too full."
    );
    until_names(&directory(project.path()), &[]).await;
}

#[tokio::test]
async fn a_received_file_is_loaded_whole_and_removed() {
    let project = tempfile::tempdir().unwrap();
    let mut file = ReceivedFile::create(project.path(), "a.pdf", 0)
        .await
        .unwrap();
    for part in [b"one ".to_vec(), b"two".to_vec()] {
        file = file.append(part).await.unwrap();
    }
    assert_eq!(file.len(), 7);
    assert_eq!(&file.into_bytes().unwrap()[..], b"one two");
    until_names(&directory(project.path()), &[]).await;
}

#[tokio::test]
async fn leftover_files_are_removed_at_startup_and_nothing_else_is() {
    let project = tempfile::tempdir().unwrap();
    let live = ReceivedFile::create(project.path(), "live.pdf", 0)
        .await
        .unwrap();
    let live_name = live.temporary.path().file_name().unwrap().to_owned();
    let live_name = live_name.into_string().unwrap();
    let media = project.path().join("media");
    let receiving = directory(project.path());
    for left in [".tmp-crashed", "notes.txt"] {
        std::fs::write(receiving.join(left), "left").unwrap();
    }
    std::fs::create_dir(receiving.join(".tmp-folder")).unwrap();
    std::fs::create_dir(&media).unwrap();
    for stored in ["photo.jpg", ".tmp-photo"] {
        std::fs::write(media.join(stored), "stored").unwrap();
    }

    remove_leftovers(project.path()).unwrap();

    let mut kept = [live_name.as_str(), ".tmp-folder", "notes.txt"];
    kept.sort();
    until_names(&receiving, &kept).await;
    assert_eq!(names(&media), [".tmp-photo", "photo.jpg"]);
    drop(live);
    until_names(&receiving, &[".tmp-folder", "notes.txt"]).await;
}

#[tokio::test]
async fn an_arriving_file_is_not_in_the_media_folder() {
    let project = tempfile::tempdir().unwrap();
    let _file = ReceivedFile::create(project.path(), "a.pdf", 0)
        .await
        .unwrap();
    assert_eq!(names(project.path()), [".sakka-receiving"]);
}

/// Windows: a folder made without the private access list. Unix: `chmod 755`.
#[tokio::test]
async fn a_folder_open_to_others_still_takes_uploads_they_cannot_read() {
    let project = tempfile::tempdir().unwrap();
    let receiving = directory(project.path());
    std::fs::create_dir(&receiving).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&receiving, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let file = ReceivedFile::create(project.path(), "a.pdf", 0)
        .await
        .unwrap();
    let file = file.append(b"private".to_vec()).await.unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(file.temporary.path()).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o077, 0);
    }
    assert_eq!(&file.into_bytes().unwrap()[..], b"private");
    until_names(&receiving, &[]).await;
}

#[test]
fn an_unusable_folder_is_named_in_the_error() {
    let project = tempfile::tempdir().unwrap();
    let receiving = directory(project.path());
    std::fs::write(&receiving, "a file").unwrap();
    let error = format!("{:#}", open_directory(project.path()).unwrap_err());
    let folder = format!("cannot use the upload folder {}", receiving.display());
    assert!(error.starts_with(&folder), "{error}");
    assert!(!error.contains("Journal"), "{error}");
}

#[test]
fn startup_without_a_receiving_folder_changes_nothing() {
    let project = tempfile::tempdir().unwrap();
    remove_leftovers(project.path()).unwrap();
    assert!(names(project.path()).is_empty());
}
