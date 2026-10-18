//! Original-file publication must never replace an existing or racing writer.

use super::*;

#[tokio::test]
async fn create_only_preserves_existing_original() {
    let (tmp, backend) = setup();
    backend
        .upload_new("original.pdf", b"original", "application/pdf")
        .await
        .unwrap();
    assert!(matches!(
        backend
            .upload_new("original.pdf", b"replacement", "application/pdf")
            .await,
        Err(UploadNewError::Conflict)
    ));
    assert_eq!(
        std::fs::read(tmp.path().join("media/original.pdf")).unwrap(),
        b"original"
    );
}

#[test]
fn racing_create_only_uploads_publish_exactly_one_complete_original() {
    let tmp = tempfile::TempDir::new().unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let mut tasks = Vec::new();
    for value in 0..8u8 {
        let root = tmp.path().to_path_buf();
        let barrier = barrier.clone();
        tasks.push(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let backend = LocalBackend::new(&root);
            let data = vec![value; 64 * 1024];
            barrier.wait();
            (
                value,
                runtime.block_on(backend.upload_new("racing.pdf", &data, "application/pdf")),
            )
        }));
    }
    let mut winner = None;
    for task in tasks {
        let (value, result) = task.join().unwrap();
        match result {
            Ok(_) => assert!(
                winner.replace(value).is_none(),
                "only one publication may succeed"
            ),
            Err(UploadNewError::Conflict) => {}
            Err(error) => panic!("unexpected upload error: {error}"),
        }
    }
    let winner = winner.expect("one upload must succeed");
    let directory = tmp.path().join("media");
    assert_eq!(
        std::fs::read(directory.join("racing.pdf")).unwrap(),
        vec![winner; 64 * 1024]
    );
    assert!(std::fs::read_dir(directory).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".tmp-")
    }));
}
