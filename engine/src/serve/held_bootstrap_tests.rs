//! Startup imports wait for their files without holding the runtime thread.

use crate::test_fifo::assert_reads_off_runtime;

#[tokio::test]
async fn media_manifest_import_reads_the_manifest_off_the_runtime_thread() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let media = tmp.path().join("media");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("held.jpg"), b"held").unwrap();
    let manifest = media.join(".manifest.json");
    let request = {
        let (pool, manifest) = (pool.clone(), manifest.clone());
        async move { sakka_db::media::sync_from_manifest(&pool, &manifest).await }
    };
    let contents = br#"{"files": {"held.jpg": "abc123"}}"#;
    assert_reads_off_runtime(&manifest, contents, request)
        .await
        .unwrap();
    let row = sakka_db::media::find(&pool, "held.jpg").await.unwrap();
    assert_eq!(row.unwrap().size, 4);
}
