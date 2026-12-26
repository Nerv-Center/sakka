//! A worker that has not sent its output yet does not lock the storage.

use super::*;
use crate::api::media::destination::lease::DestinationLease;
use sakka_db::test_support::HANG_LIMIT;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

#[tokio::test]
async fn an_unfinished_output_body_leaves_the_storage_unlocked() {
    let tmp = TempDir::new().unwrap();
    let state = test_state(tmp.path()).await;
    let backend = state.default_backend.clone();
    let path = "blog/.variants/cat.png.avif";
    let cap = bound_cap(&state, &backend, path, CapOp::Write, now() + 3600).await;
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    let reading = Arc::new(tokio::sync::Notify::new());
    let body = ReceiverStream::new(rx).map({
        let reading = reading.clone();
        move |chunk| {
            reading.notify_one();
            chunk
        }
    });
    let write = tokio::spawn(
        crate::api::router(state.clone()).oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/media-cap/{cap}"))
                .body(Body::from_stream(body))
                .unwrap(),
        ),
    );
    tx.send(Ok(Bytes::from_static(b"AVIF"))).await.unwrap();
    tokio::time::timeout(HANG_LIMIT, reading.notified())
        .await
        .expect("the server reads the output body");
    let edit = DestinationLease::exclusive(tmp.path(), &backend).await;
    drop(edit.expect("the storage is free while the body is open"));

    tx.send(Ok(Bytes::from_static(b"BYTES"))).await.unwrap();
    drop(tx);
    let answer = tokio::time::timeout(HANG_LIMIT, write)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(answer.status(), StatusCode::NO_CONTENT);
    let stored = state.backend(&backend).unwrap().get(path).await.unwrap();
    assert_eq!(&stored[..], b"AVIFBYTES");
}
