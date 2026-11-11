//! Media reads wait for the stored file without holding the runtime thread.

use sakka_media::MediaBackend;

#[tokio::test]
async fn local_backend_reads_media_off_the_runtime_thread() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("media")).unwrap();
    let file = tmp.path().join("media/held.jpg");
    std::fs::write(&file, b"held media bytes").unwrap();
    let backend = sakka_media::local::LocalBackend::new(tmp.path());
    let request = async move { backend.get("held.jpg").await };
    let bytes = crate::test_fifo::assert_opens_file_off_runtime(&file, request)
        .await
        .unwrap();
    assert_eq!(bytes, b"held media bytes");
}
