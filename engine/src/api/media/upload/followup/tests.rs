//! Pause a derivative write to exercise filename mutation and uncertain outcomes.

use super::*;
use sakka_db::media::{MediaRow, uploads};
use sakka_media::MediaEntry;
use std::sync::atomic::{AtomicBool, Ordering};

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
    let (row, claim) = uploads::publish_held(claim, &row, uploads::UploadAuditor::Requester(None))
        .await
        .unwrap();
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
async fn uncertain_derivative_write_retains_private_original_authority() {
    let (pool, row, mut claim) = original().await;
    let (started, ready) = tokio::sync::oneshot::channel();
    let backend = Arc::new(PausedBackend {
        started: std::sync::Mutex::new(Some(started)),
        release: tokio::sync::Notify::new(),
        wrote: AtomicBool::new(false),
        unknown: true,
    });
    let worker_backend = backend.clone();
    let name = row.filename.clone();
    let worker = tokio::spawn(async move {
        assert!(
            write_outputs(
                &mut claim,
                worker_backend.as_ref(),
                &name,
                Some(vec![1, 2, 3]),
                None
            )
            .await
            .is_err()
        );
        claim.uncertain().await.unwrap();
    });
    ready.await.unwrap();
    backend.release.notify_one();
    worker.await.unwrap();
    assert!(uploads::read_blocked(&pool, &row.filename).await.unwrap());
    assert_eq!(
        uploads::owner(&pool, &row.filename).await.unwrap(),
        row.uploaded_by
    );
    assert!(
        uploads::acquire(
            &pool,
            std::slice::from_ref(&row.filename),
            row.uploaded_by,
            false,
            false,
            false
        )
        .await
        .unwrap()
        .is_none(),
        "uncertain derivative authority must prevent ordinary visibility changes"
    );
}
