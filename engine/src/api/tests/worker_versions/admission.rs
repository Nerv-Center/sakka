//! Reject unauthorized or unadmitted worker writes before consuming body data.

use super::*;
use http_body_util::BodyExt;
use std::sync::atomic::{AtomicUsize, Ordering};

fn counted_body() -> (Body, Arc<AtomicUsize>) {
    let polls = Arc::new(AtomicUsize::new(0));
    let counter = polls.clone();
    let body = http_body_util::Full::new(axum::body::Bytes::from_static(b"worker result"))
        .map_frame(move |frame| {
            counter.fetch_add(1, Ordering::SeqCst);
            frame
        });
    (Body::new(body), polls)
}

#[tokio::test]
async fn invalid_capability_rejects_without_polling_the_body() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, _, _) = original(tmp.path()).await;
    let (body, polls) = counted_body();
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/media-cap/invalid")
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        polls.load(Ordering::SeqCst),
        0,
        "invalid capabilities must not buffer unauthenticated uploads"
    );
}

#[tokio::test]
async fn saturated_capability_upload_rejects_without_polling_the_body() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, _, row) = original(tmp.path()).await;
    let job = submit(&state, &row).await;
    let outputs = job.outputs.clone();
    let permits = state.upload_semaphore.available_permits() as u32;
    let _busy = state
        .upload_semaphore
        .clone()
        .acquire_many_owned(permits)
        .await
        .unwrap();
    let (body, polls) = counted_body();
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&outputs[0].url)
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        polls.load(Ordering::SeqCst),
        0,
        "saturated uploads must not consume another buffered body"
    );
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

async fn worker_token(state: &Arc<AppState>, owner: i64) -> (i64, &'static str) {
    let raw = "admission-worker";
    let id = sakka_db::api_tokens::create(
        &state.pool,
        owner,
        "worker",
        &crate::api::auth::sha256_hex(raw),
        "baitai",
        None,
    )
    .await
    .unwrap();
    (id, raw)
}

#[tokio::test]
async fn nonexistent_legacy_job_rejects_without_polling_the_body() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, _) = original(tmp.path()).await;
    let (_, raw) = worker_token(&state, user.id).await;
    let (body, polls) = counted_body();
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/v1/baitai/jobs/99999/variant/avif")
                .header("authorization", format!("Bearer {raw}"))
                .header("x-baitai-claim", "nonexistent-claim")
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        polls.load(Ordering::SeqCst),
        0,
        "job authorization must precede body buffering"
    );
}

#[tokio::test]
async fn saturated_legacy_worker_upload_rejects_without_polling_the_body() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original(tmp.path()).await;
    let job = queue(&state, &row).await;
    let (token, raw) = worker_token(&state, user.id).await;
    let claim = sakka_db::baitai_jobs::claim_next(&state.pool, token, 600, &[])
        .await
        .unwrap()
        .unwrap();
    let permits = state.upload_semaphore.available_permits() as u32;
    let _busy = state
        .upload_semaphore
        .clone()
        .acquire_many_owned(permits)
        .await
        .unwrap();
    let (body, polls) = counted_body();
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/v1/baitai/jobs/{}/variant/avif", job.id))
                .header("authorization", format!("Bearer {raw}"))
                .header("x-baitai-claim", claim.claim_token.clone().unwrap())
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(polls.load(Ordering::SeqCst), 0);
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn admitted_output_consumes_body_and_returns_its_capacity_after_success() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, _, row) = original(tmp.path()).await;
    let job = submit(&state, &row).await;
    let outputs = job.outputs.clone();
    let available = state.upload_semaphore.available_permits();
    let (body, polls) = counted_body();
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&outputs[0].url)
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(polls.load(Ordering::SeqCst), 1);
    assert_eq!(state.upload_semaphore.available_permits(), available);
    assert_eq!(
        state
            .default_media_backend()
            .get(&sakka_media::variants::image_variant_paths(&row.filename).avif)
            .await
            .unwrap(),
        b"worker result"
    );
}

struct PausedWrite {
    inner: Arc<dyn sakka_media::MediaBackend>,
    started: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl sakka_media::MediaBackend for PausedWrite {
    fn local_directory(&self) -> Option<&std::path::Path> {
        self.inner.local_directory()
    }
    async fn upload(
        &self,
        name: &str,
        data: &[u8],
        content_type: &str,
    ) -> anyhow::Result<sakka_media::MediaEntry> {
        self.started
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(())
            .unwrap();
        self.release.notified().await;
        self.inner.upload(name, data, content_type).await
    }
    async fn upload_new(
        &self,
        name: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<sakka_media::MediaEntry, sakka_media::UploadNewError> {
        self.inner.upload_new(name, data, content_type).await
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.inner.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.inner.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<sakka_media::MediaEntry>> {
        self.inner.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<sakka_media::MediaEntry> {
        self.inner.rename(from, to).await
    }
}

#[tokio::test]
async fn cancelling_the_http_request_keeps_the_admitted_storage_task_owned() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (mut state, user, row) = original(tmp.path()).await;
    let (started, ready) = tokio::sync::oneshot::channel();
    let paused = Arc::new(PausedWrite {
        inner: state.default_media_backend().clone(),
        started: std::sync::Mutex::new(Some(started)),
        release: tokio::sync::Notify::new(),
    });
    let owned = Arc::get_mut(&mut state).unwrap();
    owned.upload_semaphore = Arc::new(tokio::sync::Semaphore::new(1));
    owned.media_backends.insert("local".into(), paused.clone());
    let job = submit(&state, &row).await;
    let outputs = job.outputs.clone();
    let request = tokio::spawn(
        crate::api::router(state.clone()).oneshot(
            Request::builder()
                .method("PUT")
                .uri(&outputs[0].url)
                .body(Body::from("owned worker result"))
                .unwrap(),
        ),
    );
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, ready)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.upload_semaphore.available_permits(), 0);
    request.abort();
    let _ = request.await;
    assert_eq!(
        state.upload_semaphore.available_permits(),
        0,
        "HTTP cancellation must not release a body still owned by storage"
    );
    let denied = media::delete(
        State(state.clone()),
        Extension(user.clone()),
        media::test_session_headers(&state.pool, user.id).await,
        Path(row.filename.clone()),
    )
    .await;
    assert_eq!(denied.err().unwrap().0, StatusCode::CONFLICT);
    paused.release.notify_one();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while state.upload_semaphore.available_permits() != 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        paused
            .inner
            .get(&sakka_media::variants::image_variant_paths(&row.filename).avif)
            .await
            .unwrap(),
        b"owned worker result"
    );
    assert!(
        !sakka_db::media::uploads::read_blocked(&state.pool, &row.filename)
            .await
            .unwrap()
    );
}

/// A storage where the next `delete` or `upload` ends without an answer.
struct LostAnswer {
    inner: Arc<dyn sakka_media::MediaBackend>,
    request: std::sync::Mutex<Option<&'static str>>,
}

impl LostAnswer {
    fn loses(&self, request: &str) -> bool {
        let mut lost = self.request.lock().unwrap();
        lost.take_if(|lost| *lost == request).is_some()
    }

    fn answer(&self, request: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.loses(request), "connection closed");
        Ok(())
    }
}

#[async_trait::async_trait]
impl sakka_media::MediaBackend for LostAnswer {
    fn local_directory(&self) -> Option<&std::path::Path> {
        self.inner.local_directory()
    }
    async fn upload(
        &self,
        name: &str,
        data: &[u8],
        content_type: &str,
    ) -> anyhow::Result<sakka_media::MediaEntry> {
        self.answer("upload")?;
        self.inner.upload(name, data, content_type).await
    }
    async fn get(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        self.inner.get(name).await
    }
    async fn delete(&self, name: &str) -> anyhow::Result<()> {
        self.answer("delete")?;
        self.inner.delete(name).await
    }
    async fn list(&self) -> anyhow::Result<Vec<sakka_media::MediaEntry>> {
        self.inner.list().await
    }
    async fn rename(&self, from: &str, to: &str) -> anyhow::Result<sakka_media::MediaEntry> {
        self.inner.rename(from, to).await
    }
}

#[tokio::test]
async fn an_output_whose_write_got_no_answer_leaves_the_original_in_use() {
    for request in ["delete", "upload"] {
        let tmp = tempfile::TempDir::new().unwrap();
        let (mut state, _, row) = original(tmp.path()).await;
        let storage = Arc::new(LostAnswer {
            inner: state.default_media_backend().clone(),
            request: std::sync::Mutex::new(Some(request)),
        });
        Arc::get_mut(&mut state)
            .unwrap()
            .media_backends
            .insert("local".into(), storage);
        let job = submit(&state, &row).await;
        for expected in [StatusCode::INTERNAL_SERVER_ERROR, StatusCode::NO_CONTENT] {
            let response = crate::api::router(state.clone())
                .oneshot(
                    Request::builder()
                        .method("PUT")
                        .uri(&job.outputs[0].url)
                        .body(Body::from("worker result"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{request}");
            let blocked = sakka_db::media::uploads::read_blocked(&state.pool, &row.filename)
                .await
                .unwrap();
            assert!(!blocked, "{request}");
        }
        let names = std::slice::from_ref(&row.filename);
        let claim = sakka_db::media::uploads::acquire(&state.pool, names, None, true, false, false)
            .await
            .unwrap()
            .expect("the name is free");
        // The first output may still arrive.
        assert!(claim.retained(), "{request}");
        assert!(!claim.fully_retained(), "{request}");
        claim.finish_unchanged().await.unwrap();
    }
}
