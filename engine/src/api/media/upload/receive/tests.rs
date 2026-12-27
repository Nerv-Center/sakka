//! What the receiver takes from a client, and when it gives up.

use super::*;
use crate::hang_guard::ending;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio_stream::StreamExt;

const FRAME: usize = 64 * 1024;

/// An upload request. The server gives the upload route a body limit of its
/// own; without one, axum ends a form after 2 MB.
fn post(body: Body) -> Request {
    let mut request = axum::http::Request::post("/media")
        .header("content-type", "multipart/form-data; boundary=b")
        .body(body)
        .unwrap();
    DefaultBodyLimit::max(MAX_FILE_SIZE).apply(&mut request);
    request
}

/// `head` followed by frames without an end, and the number of frames read.
fn endless(head: &'static str) -> (Body, Arc<AtomicUsize>) {
    let taken = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&taken);
    let frame = Bytes::from(vec![b'a'; FRAME]);
    let frames = std::iter::repeat_with(move || {
        counter.fetch_add(1, Ordering::Relaxed);
        frame.clone()
    });
    let frames = tokio_stream::once(Bytes::from_static(head.as_bytes()))
        .chain(tokio_stream::iter(frames))
        .map(Ok::<_, std::io::Error>);
    (Body::from_stream(frames), taken)
}

async fn open(body: Body) -> (Form, watch::Sender<bool>) {
    let stop = watch::Sender::new(false);
    let form = Form::open(post(body), stop.subscribe()).await.unwrap();
    (form, stop)
}

const FILE: &str =
    "--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.pdf\"\r\n\r\n";
const TEXT: &str = "--b\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n";

#[tokio::test]
async fn a_fast_client_is_not_read_ahead_of_its_file() {
    let (body, taken) = endless(FILE);
    let (mut form, _stop) = open(body).await;
    let mut part = form.next_part().await.unwrap().unwrap();
    assert!(taken.load(Ordering::Relaxed) <= 2);
    let mut received = 0;
    for _ in 0..50 {
        received += part.chunk().await.unwrap().unwrap().len();
        let read = taken.load(Ordering::Relaxed) * FRAME;
        assert!(read - received <= 2 * FRAME, "{read} read, {received} used");
    }
}

#[tokio::test]
async fn a_field_header_without_an_end_is_refused() {
    let (body, taken) = endless("--b\r\nContent-Disposition: form-data; name=\"");
    let (mut form, _stop) = open(body).await;
    let error = form.next_part().await.err().unwrap();
    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
    assert!(taken.load(Ordering::Relaxed) * FRAME <= MAX_UNPARSED_BYTES + FRAME);
}

#[tokio::test]
async fn a_text_field_over_its_limit_is_refused() {
    let (body, _) = endless(TEXT);
    let (mut form, _stop) = open(body).await;
    let part = form.next_part().await.unwrap().unwrap();
    let error = part.text().await.unwrap_err();
    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn a_stalled_text_field_ends_after_the_idle_limit() {
    let started = Instant::now();
    let head = tokio_stream::once(Ok::<_, std::io::Error>(Bytes::from_static(TEXT.as_bytes())));
    let (mut form, _stop) = open(Body::from_stream(head.chain(tokio_stream::pending()))).await;
    let part = form.next_part().await.unwrap().unwrap();
    let error = ending(part.text()).await.unwrap_err();
    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error.1, "The upload stopped sending data. Try again.");
    assert!(started.elapsed() >= BODY_IDLE_TIMEOUT);
    assert!(started.elapsed() < BODY_IDLE_TIMEOUT + Duration::from_secs(1));
}

/// Time the server spends on a file is not counted against the client.
#[tokio::test(start_paused = true)]
async fn the_idle_limit_starts_again_after_the_servers_own_work() {
    let head = tokio_stream::once(Ok::<_, std::io::Error>(Bytes::from_static(TEXT.as_bytes())));
    let (mut form, _stop) = open(Body::from_stream(head.chain(tokio_stream::pending()))).await;
    let part = form.next_part().await.unwrap().unwrap();
    tokio::time::sleep(BODY_IDLE_TIMEOUT * 2).await;
    let waiting = Instant::now();
    assert!(ending(part.text()).await.is_err());
    assert!(waiting.elapsed() >= BODY_IDLE_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn a_server_shutdown_ends_a_waiting_upload() {
    let (mut form, stop) = open(Body::from_stream(tokio_stream::pending::<
        Result<Bytes, std::io::Error>,
    >()))
    .await;
    let started = Instant::now();
    let stopping = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        stop.send_replace(true);
    };
    let (part, ()) = ending(async { tokio::join!(form.next_part(), stopping) }).await;
    assert_eq!(
        part.err().unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}
