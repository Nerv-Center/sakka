//! Uploads to a storage that is full.

use super::*;
use sakka_media::{MediaBackend, MediaEntry, UploadNewError};

/// Storage outside the project folder, as S3 or another disk is.
struct TestStorage {
    inner: Arc<dyn MediaBackend>,
    free: Option<u64>,
}

#[async_trait::async_trait]
impl MediaBackend for TestStorage {
    async fn free_space(&self) -> Option<u64> {
        self.free
    }
    async fn upload(&self, name: &str, data: &[u8], mime: &str) -> anyhow::Result<MediaEntry> {
        self.inner.upload(name, data, mime).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        mime: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.inner.upload_new(name, data, mime).await
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.inner.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.inner.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        self.inner.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<MediaEntry> {
        self.inner.rename(from, to).await
    }
}

/// [`upload_fixture`] whose storage has `free` bytes left.
async fn storage_fixture(
    free: Option<u64>,
) -> (tempfile::TempDir, Arc<AppState>, String, Arc<TestStorage>) {
    let (project, mut state, session) = upload_fixture().await;
    let shared = Arc::get_mut(&mut state).unwrap();
    let inner = shared.backend("local").unwrap().clone();
    let storage = Arc::new(TestStorage { inner, free });
    shared
        .media_backends
        .insert("local".into(), storage.clone());
    (project, state, session, storage)
}

#[tokio::test]
async fn a_full_media_disk_refuses_an_upload_before_its_file_arrives() {
    let (project, state, session, _storage) = storage_fixture(Some(0)).await;
    // One byte, which the disk of the temporary file has.
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "1",
    )
    .await
    .unwrap();
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "a.pdf").await;
    let (status, body) = read(upload.answer.await.unwrap()).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{body}");
    assert!(body.contains("the server's disk is too full"), "{body}");
    assert!(temporary_files(project.path()).is_empty());
}
