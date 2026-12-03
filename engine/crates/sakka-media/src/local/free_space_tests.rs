//! Free-space readings for the local media directory.

use super::*;

#[tokio::test]
async fn local_backend_reports_free_space() {
    let root = tempfile::TempDir::new().unwrap();
    let media_dir = root.path().join("media");
    std::fs::create_dir(&media_dir).unwrap();
    let backend = LocalBackend::new(root.path());

    let free_space = backend.free_space().await;
    assert!(free_space.is_some_and(|bytes| bytes > 0));

    let missing_root = tempfile::TempDir::new().unwrap();
    let missing_media_dir = missing_root.path().join("media");
    std::fs::create_dir(&missing_media_dir).unwrap();
    let missing_backend = LocalBackend::new(missing_root.path());
    std::fs::remove_dir_all(&missing_media_dir).unwrap();

    assert!(
        missing_backend
            .free_space()
            .await
            .is_some_and(|bytes| bytes > 0)
    );
}
