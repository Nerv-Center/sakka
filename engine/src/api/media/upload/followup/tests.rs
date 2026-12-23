//! Pause a derivative write to exercise filename mutation and uncertain outcomes.

use super::*;
use crate::api::media::destination::{lease::DestinationLease, lease_named};
use crate::compiler_process::supervisor::CompilerService;
use crate::compiler_process::tests::support::test_png;
use crate::compiler_process::{MAX_RASTER_INPUT_BYTES, ProcessLimits};
use sakka_db::media::{MediaRow, uploads};
use sakka_media::MediaEntry;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct PausedBackend {
    started: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: tokio::sync::Notify,
    wrote: AtomicBool,
    unknown: bool,
}

#[async_trait::async_trait]
impl MediaBackend for PausedBackend {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> anyhow::Result<MediaEntry> {
        unreachable!()
    }
    async fn upload_new(
        &self,
        filename: &str,
        data: &[u8],
        _: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.started
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(())
            .unwrap();
        self.release.notified().await;
        self.wrote.store(true, Ordering::SeqCst);
        if self.unknown {
            return Err(UploadNewError::Unknown(anyhow::anyhow!(
                "lost response after remote write"
            )));
        }
        Ok(MediaEntry {
            name: filename.into(),
            url: format!("/media/{filename}"),
            size: data.len() as u64,
        })
    }
    async fn get(&self, _: &str) -> anyhow::Result<Vec<u8>> {
        unreachable!()
    }
    async fn delete(&self, _: &str) -> anyhow::Result<()> {
        unreachable!()
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        unreachable!()
    }
    async fn rename(&self, _: &str, _: &str) -> anyhow::Result<MediaEntry> {
        unreachable!()
    }
}

async fn original() -> (sakka_db::Pool, MediaRow, Claim) {
    let pool = sakka_db::test_support::pool().await;
    let owner = sakka_db::users::create(
        &pool,
        "private-owner",
        "unused",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let row = MediaRow {
        filename: "private.png".into(),
        content_type: "image/png".into(),
        size: 8,
        sha256: "private-original".into(),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    let (claim, _) = uploads::reserve(&pool, &row, Some(owner), false)
        .await
        .unwrap()
        .unwrap();
    let (row, claim) = uploads::publish_held(claim, &row, None).await.unwrap();
    (pool, row, claim)
}

#[tokio::test]
async fn derivative_write_blocks_delete_and_filename_reuse_until_completion() {
    let (pool, row, mut claim) = original().await;
    let (started, ready) = tokio::sync::oneshot::channel();
    let backend = Arc::new(PausedBackend {
        started: std::sync::Mutex::new(Some(started)),
        release: tokio::sync::Notify::new(),
        wrote: AtomicBool::new(false),
        unknown: false,
    });
    let worker_backend = backend.clone();
    let name = row.filename.clone();
    let worker = tokio::spawn(async move {
        write_outputs(
            &mut claim,
            worker_backend.as_ref(),
            &name,
            Some(b"old private derivative".to_vec()),
            None,
        )
        .await
        .unwrap();
        claim.finish().await.unwrap();
    });
    ready.await.unwrap();
    assert!(
        !uploads::read_blocked(&pool, &row.filename).await.unwrap(),
        "confirmed original must remain readable during follow-up"
    );
    let delete = uploads::acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        row.uploaded_by,
        false,
        true,
        false,
    )
    .await
    .unwrap();
    assert!(
        delete.is_none(),
        "delete superseded a live derivative write, allowing old private bytes to follow a reused public filename"
    );
    assert!(!backend.wrote.load(Ordering::SeqCst));
    backend.release.notify_one();
    worker.await.unwrap();
    let delete = uploads::acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        row.uploaded_by,
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    delete.finish().await.unwrap();
}

#[tokio::test]
async fn a_variant_whose_write_got_no_answer_leaves_the_original_in_use() {
    let project = tempfile::tempdir().unwrap();
    let (pool, row, claim) = original().await;
    let (started, ready) = tokio::sync::oneshot::channel();
    let backend = Arc::new(PausedBackend {
        started: std::sync::Mutex::new(Some(started)),
        release: tokio::sync::Notify::new(),
        wrote: AtomicBool::new(false),
        unknown: true,
    });
    schedule(
        admit_followup(project.path(), &pool, &row).await,
        Bytes::from(test_png(256, 256)),
        backend.clone(),
        row.filename.clone(),
        webp_options(),
        claim,
        CompilerService::standalone_raster_uploads(),
    )
    .await
    .unwrap();
    let timeout = sakka_db::test_support::HANG_LIMIT;
    tokio::time::timeout(timeout, ready).await.unwrap().unwrap();
    backend.release.notify_one();
    destination_released(project.path(), &row).await;

    assert!(!uploads::read_blocked(&pool, &row.filename).await.unwrap());
    assert_eq!(
        uploads::owner(&pool, &row.filename).await.unwrap(),
        row.uploaded_by
    );
    let claim = uploads::acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        row.uploaded_by,
        false,
        false,
        false,
    )
    .await
    .unwrap()
    .expect("the owner can change the file");
    // The variant may still arrive, so a later file of this name is private.
    // This one is in order.
    assert!(claim.retained());
    assert!(!claim.fully_retained());
    claim.finish_unchanged().await.unwrap();
}

struct RecordingBackend {
    written: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl MediaBackend for RecordingBackend {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> anyhow::Result<MediaEntry> {
        unreachable!()
    }
    async fn upload_new(
        &self,
        filename: &str,
        data: &[u8],
        _: &str,
    ) -> Result<MediaEntry, UploadNewError> {
        self.written.lock().unwrap().push(filename.into());
        Ok(MediaEntry {
            name: filename.into(),
            url: format!("/media/{filename}"),
            size: data.len() as u64,
        })
    }
    async fn get(&self, _: &str) -> anyhow::Result<Vec<u8>> {
        unreachable!()
    }
    async fn delete(&self, _: &str) -> anyhow::Result<()> {
        unreachable!()
    }
    async fn list(&self) -> anyhow::Result<Vec<MediaEntry>> {
        unreachable!()
    }
    async fn rename(&self, _: &str, _: &str) -> anyhow::Result<MediaEntry> {
        unreachable!()
    }
}

fn webp_options() -> Options {
    Options {
        webp: Some(baitai_media::ConvertConfig {
            webp_enabled: true,
            webp_quality: 80.0,
            avif_enabled: false,
            avif_quality: 80,
            jxl_enabled: false,
            generate_video_thumbnails: false,
        }),
        ..Options::default()
    }
}

async fn admit_followup(
    project: &std::path::Path,
    pool: &sakka_db::Pool,
    row: &MediaRow,
) -> UploadAdmission {
    std::fs::write(
        project.join("sakka.toml"),
        "title = 'Follow-up'\nbase_url = ''\n",
    )
    .unwrap();
    let state = crate::serve::test_app_state(project, pool.clone()).await;
    let gate = crate::mutation_store::recovery::read(project, pool)
        .await
        .unwrap();
    UploadAdmission {
        permit: state
            .conversion_semaphore
            .clone()
            .acquire_owned()
            .await
            .unwrap(),
        destination: lease_named(&state, &gate, &row.backend).await.unwrap(),
    }
}

/// Schedules a follow-up for `source` and returns the names written once the
/// claim has finished, which a delete can acquire only after that.
async fn run_followup(source: Vec<u8>, raster: CompilerService) -> Vec<String> {
    let project = tempfile::tempdir().unwrap();
    let (pool, row, claim) = original().await;
    let backend = Arc::new(RecordingBackend {
        written: std::sync::Mutex::new(Vec::new()),
    });
    schedule(
        admit_followup(project.path(), &pool, &row).await,
        Bytes::from(source),
        backend.clone(),
        row.filename.clone(),
        webp_options(),
        claim,
        raster,
    )
    .await
    .unwrap();
    for _ in 0..600 {
        let acquired = uploads::acquire(
            &pool,
            std::slice::from_ref(&row.filename),
            row.uploaded_by,
            false,
            true,
            false,
        )
        .await
        .unwrap();
        if let Some(claim) = acquired {
            claim.finish().await.unwrap();
            return backend.written.lock().unwrap().clone();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the follow-up never finished its claim");
}

/// Waits for the end of the variant task, which holds its destination until then.
async fn destination_released(project: &std::path::Path, row: &MediaRow) {
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        loop {
            match DestinationLease::exclusive(project, &row.backend).await {
                Ok(_) => break,
                Err(error) => assert_eq!(error.status(), axum::http::StatusCode::CONFLICT),
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the variant task must release its destination");
}

#[tokio::test]
async fn scheduled_variant_holds_its_destination_until_the_write_finishes() {
    let project = tempfile::tempdir().unwrap();
    let (pool, row, claim) = original().await;
    let (started, ready) = tokio::sync::oneshot::channel();
    let backend = Arc::new(PausedBackend {
        started: std::sync::Mutex::new(Some(started)),
        release: tokio::sync::Notify::new(),
        wrote: AtomicBool::new(false),
        unknown: false,
    });
    schedule(
        admit_followup(project.path(), &pool, &row).await,
        Bytes::from(test_png(256, 256)),
        backend.clone(),
        row.filename.clone(),
        webp_options(),
        claim,
        CompilerService::standalone_raster_uploads(),
    )
    .await
    .unwrap();
    let timeout = sakka_db::test_support::HANG_LIMIT;
    tokio::time::timeout(timeout, ready).await.unwrap().unwrap();
    assert!(matches!(
        DestinationLease::exclusive(project.path(), &row.backend).await,
        Err(error) if error.status() == axum::http::StatusCode::CONFLICT
    ));
    backend.release.notify_one();
    destination_released(project.path(), &row).await;
    assert!(backend.wrote.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_webp_variant_comes_from_the_worker() {
    let raster = CompilerService::standalone_raster_uploads();
    let written = run_followup(test_png(256, 256), raster.clone()).await;
    assert_eq!(
        written,
        vec![sakka_media::variants::image_variant_paths("private.png").webp]
    );
    assert_ne!(raster.last_pid(), 0, "no worker made the variant");
}

#[tokio::test]
async fn a_failed_webp_worker_keeps_the_original_without_a_variant() {
    let raster = CompilerService::fixture_limited(
        crate::compiler_process::tests::support::probe_path(),
        vec!["--fault-worker".into(), "crash".into()],
        ProcessLimits::RASTER,
        crate::compiler_process::tests::support::WORKER_FAILURE_WAIT,
    );
    let written = run_followup(test_png(64, 48), raster.clone()).await;
    assert!(written.is_empty(), "a variant was written: {written:?}");
    assert_ne!(raster.last_pid(), 0, "no worker was asked for the variant");
}

#[tokio::test]
async fn an_image_the_worker_cannot_decode_keeps_the_original_without_a_variant() {
    let raster = CompilerService::standalone_raster_uploads();
    let written = run_followup(test_png(30_001, 1), raster.clone()).await;
    assert!(written.is_empty(), "a variant was written: {written:?}");
    assert_ne!(raster.last_pid(), 0, "no worker was asked for the variant");
}

/// Log lines written while `work` runs on this thread.
fn logged(work: impl FnOnce()) -> String {
    let logs = crate::log_capture::LogCapture::start();
    work();
    logs.text()
}

#[test]
fn webp_failures_are_logged_and_a_variant_not_smaller_is_not() {
    let logs = logged(|| {
        let refused = WebpOutcome::Refused("WebP encoder init failed".into());
        assert_eq!(webp_variant(Ok(refused), "a.png"), None);
    });
    assert!(logs.contains("WARN"), "{logs}");
    assert!(logs.contains("WebP encoder init failed"), "{logs}");
    assert!(logs.contains("a.png"), "{logs}");

    let logs = logged(|| {
        assert_eq!(
            webp_variant(Err(CompileError::ResourceLimit), "b.png"),
            None
        );
    });
    assert!(logs.contains("WARN") && logs.contains("b.png"), "{logs}");

    let logs = logged(|| {
        assert_eq!(webp_variant(Ok(WebpOutcome::NotSmaller), "c.png"), None);
        assert_eq!(
            webp_variant(Ok(WebpOutcome::Variant(vec![1])), "d.png"),
            Some(vec![1])
        );
    });
    assert_eq!(logs, "");
}

#[tokio::test]
async fn a_source_over_the_worker_limit_gets_no_variant_and_starts_no_worker() {
    let raster = CompilerService::standalone_raster_uploads();
    let written = run_followup(vec![0; MAX_RASTER_INPUT_BYTES + 1], raster.clone()).await;
    assert!(written.is_empty(), "a variant was written: {written:?}");
    assert_eq!(
        raster.last_pid(),
        0,
        "a worker started for an oversized source"
    );
}
