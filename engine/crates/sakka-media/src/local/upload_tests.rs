//! Prove local storage dispatch yields before doing file or hash work.

use super::*;
use std::{future::Future, task::Poll};

#[test]
fn local_upload_does_not_run_filesystem_work_on_the_async_worker() {
    let root = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(root.path());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            started.send(()).unwrap();
            wait.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        });
        ready.await.unwrap();
        let data = vec![42_u8; 1024 * 1024];
        let mut upload =
            std::pin::pin!(backend.upload_new("worker.bin", &data, "application/octet-stream"));
        let first_poll = std::future::poll_fn(|cx| Poll::Ready(upload.as_mut().poll(cx))).await;
        // A blocking pool deliberately occupied by another job must leave the
        // upload pending. Its destination cannot exist before that job runs.
        let yielded = first_poll.is_pending();
        let prematurely_written = root.path().join("media/worker.bin").exists();
        release.send(()).unwrap();
        blocker.await.unwrap();
        if yielded {
            upload.await.unwrap();
        }
        assert!(
            yielded,
            "local upload completed filesystem/hash work inline on the async worker"
        );
        assert!(
            !prematurely_written,
            "local upload wrote files before its blocking worker ran"
        );
    });
}

#[test]
fn cancelled_local_upload_keeps_owned_bytes_admitted_until_worker_finishes() {
    let root = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(root.path());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            started.send(()).unwrap();
            wait.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        });
        ready.await.unwrap();
        let data = vec![42_u8; 1024 * 1024];
        let mut upload =
            Box::pin(backend.upload_new("cancelled.bin", &data, "application/octet-stream"));
        assert!(
            std::future::poll_fn(|cx| Poll::Ready(upload.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        drop(upload);
        assert!(
            backend.write_semaphore.clone().try_acquire_owned().is_err(),
            "dropping the waiter released admission while owned file bytes remained queued"
        );
        release.send(()).unwrap();
        blocker.await.unwrap();
        let _completed = backend
            .write_semaphore
            .clone()
            .acquire_owned()
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(root.path().join("media/cancelled.bin")).unwrap(),
            data
        );
    });
}

#[tokio::test]
async fn concurrent_local_uploads_preserve_both_manifest_entries() {
    let root = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(root.path());
    let (one, two) = tokio::join!(
        backend.upload_new("one.bin", b"one", "application/octet-stream"),
        backend.upload_new("two.bin", b"two", "application/octet-stream"),
    );
    one.unwrap();
    two.unwrap();
    let manifest = backend.load_manifest();
    assert_eq!(manifest.files.len(), 2);
    assert_eq!(manifest.files["one.bin"], LocalBackend::sha256_hex(b"one"));
    assert_eq!(manifest.files["two.bin"], LocalBackend::sha256_hex(b"two"));
}

#[tokio::test]
async fn upload_delete_rename_and_eviction_share_manifest_admission() {
    let root = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(root.path());
    backend
        .upload_new("delete.bin", b"delete", "application/octet-stream")
        .await
        .unwrap();
    backend
        .upload_new("rename.bin", b"rename", "application/octet-stream")
        .await
        .unwrap();
    let variant = crate::variants::image_variant_paths("source.png").webp;
    backend
        .upload_new(&variant, b"old-variant", "image/webp")
        .await
        .unwrap();
    let gate = backend
        .write_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let mut upload = Box::pin(backend.upload_new("new.bin", b"new", "application/octet-stream"));
    let mut delete = Box::pin(backend.delete("delete.bin"));
    let mut rename = Box::pin(backend.rename("rename.bin", "renamed.bin"));
    let mut evict = Box::pin(backend.enforce_variant_budget(1));
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(upload.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(delete.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(rename.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(evict.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    // No operation may mutate files or its manifest ahead of the shared gate.
    assert!(root.path().join("media/delete.bin").exists());
    assert!(root.path().join("media/rename.bin").exists());
    assert!(root.path().join("media").join(&variant).exists());
    assert!(!root.path().join("media/new.bin").exists());
    drop(gate);
    let (uploaded, deleted, renamed, evicted) = tokio::join!(upload, delete, rename, evict);
    uploaded.unwrap();
    deleted.unwrap();
    renamed.unwrap();
    assert_eq!(evicted.unwrap().evicted_files, 1);
    let manifest = backend.load_manifest();
    assert_eq!(manifest.files.len(), 2);
    assert_eq!(manifest.files["new.bin"], LocalBackend::sha256_hex(b"new"));
    assert_eq!(
        manifest.files["renamed.bin"],
        LocalBackend::sha256_hex(b"rename")
    );
    assert!(!manifest.files.contains_key("delete.bin"));
    assert!(!manifest.files.contains_key("rename.bin"));
    assert!(!manifest.files.contains_key(&variant));
}

/// The Windows calls tempfile makes to publish a file refuse paths over 260
/// characters unless they are written in verbatim (`\?\`) form, so a variant
/// in a deep project folder failed with "path not found".
#[cfg(windows)]
#[tokio::test]
async fn upload_new_publishes_past_the_windows_path_limit() {
    let root = tempfile::TempDir::new().unwrap();
    let backend = LocalBackend::new(root.path());
    let name = format!("{}/.variants/{}.png.webp", "s".repeat(100), "f".repeat(150));
    let dest = root.path().join("media").join(&name);
    assert!(
        dest.as_os_str().len() > 260,
        "the test path must pass the limit"
    );

    backend
        .upload_new(&name, b"variant", "image/webp")
        .await
        .unwrap();

    assert_eq!(std::fs::read(&dest).unwrap(), b"variant");
}
