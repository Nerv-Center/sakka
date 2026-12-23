//! Uploads to a storage that is full or slow.

use super::*;
use sakka_media::{MediaBackend, MediaEntry, UploadNewError};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Semaphore;

/// Storage outside the project folder, as S3 or another disk is.
struct TestStorage {
    inner: Arc<dyn MediaBackend>,
    free: Option<u64>,
    begun: AtomicUsize,
    /// How many more writes may finish.
    writes: Semaphore,
}

impl TestStorage {
    async fn until_writing(&self) {
        until(|| self.begun.load(Ordering::SeqCst) > 0).await;
    }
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
        self.begun.fetch_add(1, Ordering::SeqCst);
        self.writes.acquire().await.unwrap().forget();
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

/// [`upload_fixture`] whose storage has `free` bytes left and finishes no
/// write until [`TestStorage::writes`] allows it.
async fn storage_fixture(
    free: Option<u64>,
) -> (tempfile::TempDir, Arc<AppState>, String, Arc<TestStorage>) {
    let (project, mut state, session) = upload_fixture().await;
    let shared = Arc::get_mut(&mut state).unwrap();
    let inner = shared.backend("local").unwrap().clone();
    let storage = Arc::new(TestStorage {
        inner,
        free,
        begun: AtomicUsize::new(0),
        writes: Semaphore::new(0),
    });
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

#[tokio::test]
async fn a_store_that_takes_100_seconds_answers_with_the_file_and_a_retry_finds_it() {
    let (_project, state, session, storage) = storage_fixture(None).await;
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "slow.pdf").await;
    upload.send(END).await;
    drop(upload.body);
    storage.until_writing().await;
    tokio::time::sleep(Duration::from_secs(100)).await;
    storage.writes.add_permits(1);
    let (status, first) = read(working(upload.answer).await.unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert!(first.contains(r#""name":"slow.pdf""#), "{first}");

    let retry = OpenUpload::receiving(&state, &session, "slow.pdf").await;
    let (status, second) = retry.finish().await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert!(second.contains(r#""name":"slow.pdf""#), "{second}");
    assert_eq!(storage.begun.load(Ordering::SeqCst), 1);
    assert_eq!(claims(&state).await, 0);
}

#[tokio::test]
async fn a_client_that_leaves_during_the_store_still_gets_its_encodes_queued() {
    let (_project, state, session, storage) = storage_fixture(None).await;
    for (setting, value) in [
        (sakka_db::settings::MEDIA_CONVERT_WEBP, "false"),
        (sakka_db::settings::MEDIA_CONVERT_AVIF, "true"),
    ] {
        sakka_db::settings::set(&state.pool, setting, value)
            .await
            .unwrap();
    }
    tokio::time::pause();
    let mut body = file_part("photo.png").into_bytes();
    body.truncate(body.len() - "%PDF-1.4 photo.png\r\n".len());
    body.extend(crate::compiler_process::tests::support::test_png(4, 4));
    body.extend(END.as_bytes());
    let upload = OpenUpload::open(
        crate::api::router(state.clone()),
        request(&session, Body::empty()).map(|_| ()),
        body,
    )
    .await;
    storage.until_writing().await;
    upload.answer.abort();
    assert!(working(upload.answer).await.unwrap_err().is_cancelled());
    storage.writes.add_permits(1);

    let job = working(async {
        loop {
            let jobs = sakka_db::baitai_jobs::list_recent(&state.pool, 10).await;
            if let Some(job) = jobs.unwrap().pop() {
                break job;
            }
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert_eq!(
        (job.media_filename.as_str(), job.kind.as_str()),
        ("photo.png", "avif")
    );
    assert!(is_stored(&state, "photo.png").await);
}
