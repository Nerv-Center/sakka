//! Startup imports wait for their files without holding the runtime thread.

use crate::test_fifo::assert_reads_off_runtime;

#[tokio::test]
async fn space_ingest_reads_config_files_off_the_runtime_thread() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let space = tmp.path().join("content/held-space");
    std::fs::create_dir_all(space.join("general")).unwrap();
    let request = {
        let (pool, content) = (pool.clone(), tmp.path().join("content"));
        async move { sakka_db::spaces::ingest_from_filesystem(&pool, &content).await }
    };
    let config = b"name = \"Held Space\"\n";
    let added = assert_reads_off_runtime(&space.join("_space.toml"), config, request)
        .await
        .unwrap();
    assert_eq!(added, (1, 1));
    let row = sakka_db::spaces::get(&pool, "held-space").await.unwrap();
    assert_eq!(row.unwrap().name, "Held Space");
}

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
