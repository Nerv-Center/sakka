//! What a client still sends after its upload was refused.

use super::*;
use crate::api::rest_of_body::tests::{Client, LARGE};
use crate::api::web_config::UPLOAD_BODY_BYTES;

const REFUSED: &str = "File type not allowed: 'program.exe'";

fn refused_file() -> String {
    file_part("program.exe")
}

/// An upload that was refused and is still sending.
async fn refused_upload(
    state: &Arc<AppState>,
    session: &str,
) -> mpsc::Sender<Result<Bytes, std::io::Error>> {
    let (app, head) = running_server(state, session);
    let upload = OpenUpload::open(app, head, refused_file()).await;
    let (status, body) = read(working(upload.answer).await.unwrap()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains(REFUSED), "{body}");
    upload.body
}

/// Returns once the server has read the chunk or stopped reading.
async fn send(body: &mpsc::Sender<Result<Bytes, std::io::Error>>, chunk: Bytes) {
    let _ = working(body.send(Ok(chunk))).await;
    until(|| body.is_closed() || body.capacity() == 1).await;
}

#[tokio::test]
async fn a_refused_file_is_answered_after_the_next_one_was_sent_too() {
    let (_project, state, session) = upload_fixture().await;
    let (_, mut head) = running_server(&state, &session);
    let mut body = refused_file().into_bytes();
    body.extend(file_start("next.pdf").into_bytes());
    body.resize(body.len() + LARGE, b'x');
    body.extend(END.as_bytes());
    for connection in ["keep-alive", "close"] {
        head.headers_mut()
            .insert("connection", connection.parse().unwrap());
        let mut client = Client::connect(&state).await;
        let (status, text) = client.exchange(&head, &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{connection}: {text}");
        assert!(text.contains(REFUSED), "{connection}: {text}");
    }
    assert!(!is_stored(&state, "next.pdf").await);
}

#[tokio::test]
async fn a_connection_takes_the_next_upload_after_a_refused_one() {
    let (_project, state, session) = upload_fixture().await;
    let (_, head) = running_server(&state, &session);
    let mut refused = refused_file().into_bytes();
    refused.resize(refused.len() + LARGE, b'x');
    let next = format!("{}{END}", file_start("next.pdf"));
    let mut client = Client::connect(&state).await;
    let (status, text) = client.exchange(&head, &refused).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{text}");
    let (status, text) = client.exchange(&head, next.as_bytes()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(is_stored(&state, "next.pdf").await);
}

#[tokio::test]
async fn the_rest_of_a_refused_upload_is_read_until_30_seconds_pass_without_a_byte() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let body = refused_upload(&state, &session).await;
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_secs(20)).await;
        assert!(!body.is_closed(), "bytes still arrive");
        send(&body, "x".into()).await;
    }
    let quiet = Instant::now();
    body.closed().await;
    let waited = quiet.elapsed();
    assert!(waited > Duration::from_secs(29), "{waited:?}");
    assert!(waited < Duration::from_secs(31), "{waited:?}");
}

#[tokio::test]
async fn the_rest_of_a_refused_upload_is_read_for_30_minutes_in_total() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let started = Instant::now();
    let body = refused_upload(&state, &session).await;
    while !body.is_closed() {
        assert!(started.elapsed() < Duration::from_secs(1900));
        tokio::time::sleep(Duration::from_secs(20)).await;
        send(&body, "x".into()).await;
    }
    assert!(started.elapsed() >= Duration::from_secs(1800));
}

#[tokio::test]
async fn the_rest_of_a_refused_upload_is_read_up_to_the_request_limit() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let body = refused_upload(&state, &session).await;
    let megabyte = Bytes::from(vec![b'x'; 1024 * 1024]);
    let mut sent = refused_file().len();
    while !body.is_closed() {
        send(&body, megabyte.clone()).await;
        sent += megabyte.len();
        assert!(sent <= UPLOAD_BODY_BYTES + megabyte.len());
    }
    assert!(sent > UPLOAD_BODY_BYTES);
}

#[tokio::test]
async fn a_server_shutdown_ends_reading_the_rest_of_a_refused_upload() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let body = refused_upload(&state, &session).await;
    send(&body, "x".into()).await;
    assert!(!body.is_closed());
    let stopping = Instant::now();
    state.upload_stop.send_replace(true);
    body.closed().await;
    assert!(stopping.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn the_rest_of_refused_uploads_holds_nothing() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let mut refused = Vec::new();
    for _ in 0..4 {
        let body = refused_upload(&state, &session).await;
        send(&body, vec![b'x'; 300 * 1024].into()).await;
        assert!(!body.is_closed());
        refused.push(body);
    }
    assert!(temporary_files(project.path()).is_empty());
    assert_eq!(claims(&state).await, 0);
    assert_nothing_locked(project.path(), &state).await;
    let (status, body) = upload_whole(&state, &session, "next.pdf").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn an_upload_that_stopped_sending_is_not_read_on() {
    let (_project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "quiet.pdf").await;
    let answer = upload.answer.await.unwrap();
    let answered = Instant::now();
    assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
    upload.body.closed().await;
    assert!(answered.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn an_upload_without_a_login_is_not_read_on() {
    let (_project, state, _session) = upload_fixture().await;
    tokio::time::pause();
    let (app, head) = running_server(&state, "unknown");
    let upload = OpenUpload::open(app, head, refused_file()).await;
    let answer = working(upload.answer).await.unwrap();
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    let answered = Instant::now();
    upload.body.closed().await;
    assert!(answered.elapsed() < Duration::from_secs(1));
}
