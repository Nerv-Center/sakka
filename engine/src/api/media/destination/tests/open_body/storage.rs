//! Uploads to a storage that is full, slow or failing.

use super::*;
use sakka_media::{MediaBackend, MediaEntry, UploadNewError};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Semaphore;

/// Storage outside the project folder, as S3 or another disk is.
struct TestStorage {
    inner: Arc<dyn MediaBackend>,
    free: Option<u64>,
    begun: AtomicUsize,
    /// How many more writes may finish.
    writes: Semaphore,
    /// What the next write ends with instead of storing the file.
    failure: Mutex<Option<UploadNewError>>,
}

impl TestStorage {
    async fn until_begun(&self, writes: usize) {
        until(|| self.begun.load(Ordering::SeqCst) == writes).await;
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
        let failure = self.failure.lock().unwrap().take();
        if let Some(error) = failure {
            return Err(error);
        }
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
    let storage = hold_writes(&mut state, free, &["local"]);
    (project, state, session, storage)
}

/// Replaces the storages `names` with one [`TestStorage`].
fn hold_writes(state: &mut Arc<AppState>, free: Option<u64>, names: &[&str]) -> Arc<TestStorage> {
    let shared = Arc::get_mut(state).unwrap();
    let inner = shared.backend("local").unwrap().clone();
    let storage = Arc::new(TestStorage {
        inner,
        free,
        begun: AtomicUsize::new(0),
        writes: Semaphore::new(0),
        failure: Mutex::new(None),
    });
    for name in names {
        let storage = storage.clone();
        shared.media_backends.insert((*name).into(), storage);
    }
    storage
}

#[tokio::test]
async fn a_private_upload_locks_the_storage_it_uses() {
    let media = format!("{}{BOTH_BACKENDS}", private_space::COLD_DEFAULT);
    let (project, mut state, session) = private_space::fixture(&media).await;
    let storage = hold_writes(&mut state, None, &["local", "cold"]);
    tokio::time::pause();
    let file = file_start("first.pdf");
    let upload = OpenUpload::open(
        crate::api::router(state.clone()),
        request(&session, Body::empty()).map(|_| ()),
        format!("{}{file}{END}", text_part("space", "vault")),
    )
    .await;
    storage.until_begun(1).await;
    let refused = working(DestinationLease::exclusive(project.path(), "local")).await;
    assert_eq!(refused.unwrap_err().status(), StatusCode::CONFLICT);
    let other = working(DestinationLease::exclusive(project.path(), "cold")).await;
    assert!(other.is_ok());

    storage.writes.add_permits(1);
    let (status, body) = upload.answered().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_nothing_locked(project.path(), &state).await;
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
    storage.until_begun(1).await;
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
    storage.until_begun(1).await;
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

/// Uploads `failed.pdf` to a storage that ends the write with `failure` after
/// 100 seconds, and expects the answer `message` and nothing to stay locked.
async fn after_a_failed_store(
    failure: UploadNewError,
    message: &str,
) -> (tempfile::TempDir, Arc<AppState>, String, Arc<TestStorage>) {
    let (project, state, session, storage) = storage_fixture(None).await;
    *storage.failure.lock().unwrap() = Some(failure);
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "failed.pdf").await;
    upload.send(END).await;
    storage.until_begun(1).await;
    tokio::time::sleep(Duration::from_secs(100)).await;
    storage.writes.add_permits(1);
    let (status, body) = upload.answered().await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    let answer: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(answer["error"], message);
    assert_nothing_locked(project.path(), &state).await;
    (project, state, session, storage)
}

#[tokio::test]
async fn a_refused_store_leaves_no_file_and_its_name_free() {
    let refused = UploadNewError::Rejected(anyhow::anyhow!("no such bucket"));
    let (_project, state, session, storage) =
        after_a_failed_store(refused, "The upload failed. Try again.").await;
    assert!(!is_stored(&state, "failed.pdf").await);
    assert_eq!(claims(&state).await, 0);

    storage.writes.add_permits(1);
    let retry = OpenUpload::receiving(&state, &session, "failed.pdf").await;
    let (status, body) = retry.finish().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(r#""name":"failed.pdf""#), "{body}");
}

#[tokio::test]
async fn a_store_with_an_unknown_end_keeps_its_row_and_claim() {
    let unknown = UploadNewError::Unknown(anyhow::anyhow!("no answer"));
    let message = "The upload failed. Try again, or delete the file.";
    let (_project, state, _session, _storage) = after_a_failed_store(unknown, message).await;
    assert!(is_stored(&state, "failed.pdf").await);
    assert_eq!(claims(&state).await, 1);
}

#[tokio::test]
async fn a_public_file_is_public_after_a_retry_of_a_store_with_an_unknown_end() {
    let unknown = UploadNewError::Unknown(anyhow::anyhow!("no answer"));
    let message = "The upload failed. Try again, or delete the file.";
    let (_project, state, session, storage) = after_a_failed_store(unknown, message).await;

    storage.writes.add_permits(1);
    let retry = OpenUpload::receiving(&state, &session, "failed.pdf").await;
    let (status, body) = retry.finish().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(r#""name":"failed.pdf""#), "{body}");
    let stored = working(sakka_db::media::find(&state.pool, "failed.pdf")).await;
    assert!(!stored.unwrap().unwrap().is_private);
}

#[tokio::test]
async fn a_visitor_can_open_a_file_sent_again_after_its_failed_upload_was_deleted() {
    let unknown = UploadNewError::Unknown(anyhow::anyhow!("no answer"));
    let message = "The upload failed. Try again, or delete the file.";
    let (_project, state, session, storage) = after_a_failed_store(unknown, message).await;
    let delete = Request::delete("/media/failed.pdf")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let app = crate::api::router(state.clone());
    let deleted = working(app.oneshot(delete)).await.unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);

    storage.writes.add_permits(1);
    let again = OpenUpload::receiving(&state, &session, "failed.pdf").await;
    let (status, body) = again.finish().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(r#""name":"failed-2.pdf""#), "{body}");
    let site = crate::serve::test_public_site(state.clone());
    let visit = Request::get("/media/failed-2.pdf").body(Body::empty());
    let visited = working(site.oneshot(visit.unwrap())).await.unwrap();
    assert_eq!(visited.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_file_sent_again_during_its_write_is_stored_under_a_second_name() {
    let (project, state, session, storage) = storage_fixture(None).await;
    tokio::time::pause();
    let mut uploads = Vec::new();
    for writes in [1, 2] {
        let upload = OpenUpload::receiving(&state, &session, "twice.pdf").await;
        upload.send(END).await;
        storage.until_begun(writes).await;
        uploads.push(upload);
    }
    storage.writes.add_permits(2);
    for (upload, name) in uploads.into_iter().zip(["twice.pdf", "twice-2.pdf"]) {
        let (status, body) = upload.answered().await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.contains(&format!(r#""name":"{name}""#)), "{body}");
        assert!(is_stored(&state, name).await);
    }
    assert_eq!(claims(&state).await, 0);
    assert_nothing_locked(project.path(), &state).await;
}
