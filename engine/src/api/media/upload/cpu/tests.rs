//! Deterministic scheduling, cancellation and validation regressions.

use super::*;
use std::sync::Arc;
use tokio::sync::Semaphore;

#[tokio::test(flavor = "current_thread")]
async fn cpu_work_leaves_the_async_worker_responsive() {
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.acquire_owned().await.unwrap();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let job = tokio::spawn(run(permit, move || {
        started.send(()).unwrap();
        wait.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
    }));
    ready.await.unwrap();
    // Only the async worker can release this CPU task. Inline execution would
    // leave it blocked until the blocking-side timeout makes this test fail.
    release.send(()).unwrap();
    drop(job.await.unwrap().unwrap());
}

#[tokio::test]
async fn cancelling_the_awaiter_keeps_running_cpu_work_admitted() {
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.clone().acquire_owned().await.unwrap();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let job = tokio::spawn(run(permit, move || {
        started.send(()).unwrap();
        wait.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
    }));
    ready.await.unwrap();
    job.abort();
    assert!(job.await.unwrap_err().is_cancelled());
    assert!(semaphore.clone().try_acquire_owned().is_err());
    release.send(()).unwrap();
    let _released = semaphore.acquire_owned().await.unwrap();
}

#[tokio::test]
async fn sanitized_bytes_and_digest_are_preserved() {
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.clone().acquire_owned().await.unwrap();
    // A one-pixel 24-bit BMP, including the padded four-byte pixel row.
    let mut polyglot = vec![0_u8; 58];
    polyglot[..2].copy_from_slice(b"BM");
    for (offset, value) in [(2, 58_u32), (10, 54), (14, 40), (18, 1), (22, 1), (34, 4)] {
        polyglot[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    polyglot[26..28].copy_from_slice(&1_u16.to_le_bytes());
    polyglot[28..30].copy_from_slice(&24_u16.to_le_bytes());
    polyglot.extend_from_slice(b"<script>untrusted()</script>");
    let (clean, digest, permit) = prepare(permit, polyglot.into(), "image.bmp".into())
        .await
        .unwrap();
    assert!(!clean.windows(8).any(|part| part == b"<script>"));
    let expected_digest = Sha256::digest(&clean)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(digest, expected_digest);
    assert_eq!(semaphore.available_permits(), 0);
    drop(permit);
    assert_eq!(semaphore.available_permits(), 1);
}

#[tokio::test]
async fn busy_upload_rejects_before_polling_the_file_payload() {
    use axum::{
        Extension, Router,
        body::Body,
        http::{Request, StatusCode},
        routing::post,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio_stream::StreamExt;
    use tower::ServiceExt;

    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(project.path(), pool).await;
    state.upload_semaphore = Arc::new(Semaphore::new(0));
    let state = Arc::new(state);
    let app = Router::new()
        .route("/upload", post(crate::api::media::upload))
        .layer(Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "owner".into(),
            role: "admin".into(),
        }))
        .with_state(state.clone());
    let headers = Ok::<_, std::io::Error>(Bytes::from_static(
        b"--audit\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.pdf\"\r\nContent-Type: application/pdf\r\n\r\n",
    ));
    let polled = Arc::new(AtomicBool::new(false));
    let payload_polled = polled.clone();
    let payload = std::iter::once_with(move || {
        payload_polled.store(true, Ordering::SeqCst);
        Ok::<_, std::io::Error>(Bytes::from_static(b"%PDF-1.4 data\r\n--audit--\r\n"))
    });
    let stream = tokio_stream::iter([headers]).chain(tokio_stream::iter(payload));
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/upload")
                .header("content-type", "multipart/form-data; boundary=audit")
                .body(Body::from_stream(stream))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        !polled.load(Ordering::SeqCst),
        "busy upload buffered its payload before admission"
    );
    assert!(
        sakka_db::media::find(&state.pool, "test.pdf")
            .await
            .unwrap()
            .is_none()
    );
}

async fn multipart_batch() -> (
    tempfile::TempDir,
    Arc<crate::serve::AppState>,
    axum::Router,
    axum::http::Request<axum::body::Body>,
) {
    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(project.path(), pool).await;
    state.upload_semaphore = Arc::new(Semaphore::new(1));
    state.conversion_semaphore = Arc::new(Semaphore::new(1));
    let state = Arc::new(state);
    let app = axum::Router::new()
        .route("/upload", axum::routing::post(crate::api::media::upload))
        .layer(axum::Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "owner".into(),
            role: "admin".into(),
        }))
        .with_state(state.clone());
    let body = "--batch\r\nContent-Disposition: form-data; name=\"file\"; filename=\"one.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 first\r\n--batch\r\nContent-Disposition: form-data; name=\"file\"; filename=\"two.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 second\r\n--batch--\r\n";
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/upload")
        .header("content-type", "multipart/form-data; boundary=batch")
        .body(axum::body::Body::from(body))
        .unwrap();
    (project, state, app, request)
}

#[tokio::test]
async fn admitted_batch_waits_for_cpu_capacity_and_reaches_eof() {
    use std::{future::Future, task::Poll};
    use tower::ServiceExt;
    let (_project, state, app, request) = multipart_batch().await;
    let cpu_busy = state
        .conversion_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let mut response = Box::pin(app.oneshot(request));
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(response.as_mut().poll(cx)))
            .await
            .is_pending(),
        "admitted batch must backpressure while CPU work is busy"
    );
    assert_eq!(state.upload_semaphore.available_permits(), 0);
    drop(cpu_busy);
    let response = tokio::time::timeout(std::time::Duration::from_secs(5), response)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    for name in ["one.pdf", "two.pdf"] {
        assert!(
            sakka_db::media::find(&state.pool, name)
                .await
                .unwrap()
                .is_some()
        );
    }
    assert_eq!(state.upload_semaphore.available_permits(), 1);
    assert_eq!(state.conversion_semaphore.available_permits(), 1);
}

#[tokio::test]
async fn cancelled_parser_releases_request_admission_while_waiting_for_cpu() {
    use std::{future::Future, task::Poll};
    use tower::ServiceExt;
    let (_project, state, app, request) = multipart_batch().await;
    let cpu_busy = state
        .conversion_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let mut response = Box::pin(app.oneshot(request));
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(response.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert_eq!(state.upload_semaphore.available_permits(), 0);
    drop(response);
    assert_eq!(state.upload_semaphore.available_permits(), 1);
    assert!(
        sakka_db::media::find(&state.pool, "one.pdf")
            .await
            .unwrap()
            .is_none()
    );
    drop(cpu_busy);
    assert_eq!(state.conversion_semaphore.available_permits(), 1);
}
