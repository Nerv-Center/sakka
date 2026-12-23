//! Disk checks while a file arrives, and the cleanup of a server that crashed.

use super::*;
use axum::http::StatusCode;

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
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
    assert!(names(&directory(project.path())).is_empty());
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
    assert!(names(&directory(project.path())).is_empty());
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
    for stored in ["photo.jpg", ".tmp-photo"] {
        std::fs::write(media.join(stored), "stored").unwrap();
    }

    remove_leftovers(project.path()).unwrap();

    let mut kept = vec![live_name, ".tmp-folder".into(), "notes.txt".into()];
    kept.sort();
    assert_eq!(names(&receiving), kept);
    assert_eq!(names(&media), [".receiving", ".tmp-photo", "photo.jpg"]);
    drop(live);
    assert_eq!(names(&receiving), [".tmp-folder", "notes.txt"]);
}

#[test]
fn startup_without_a_receiving_folder_changes_nothing() {
    let project = tempfile::tempdir().unwrap();
    remove_leftovers(project.path()).unwrap();
    assert!(names(project.path()).is_empty());
}
