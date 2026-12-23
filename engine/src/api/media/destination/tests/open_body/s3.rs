//! Writes to an S3 storage that loses an answer or never sends one.

use super::*;
use sakka_media::s3::S3Backend;
use sakka_media::{MediaBackend, UploadNewError};
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

mod moves;

async fn listen() -> (TcpListener, S3Backend) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let config = sakka_content::config::BackendConfig {
        backend_type: "s3".into(),
        endpoint: Some(endpoint.clone()),
        bucket: Some("fixture".into()),
        region: Some("us-east-1".into()),
        access_key: Some("fixture-access".into()),
        secret_key: Some("fixture-secret".into()),
        public_url: Some(endpoint),
        path_style: true,
    };
    let backend = S3Backend::from_backend_config(&config, "fixture").unwrap();
    (listener, backend)
}

/// [`upload_fixture`] with the storage of [`listen`].
async fn s3_fixture() -> (tempfile::TempDir, Arc<AppState>, String, TcpListener) {
    let (project, mut state, session) = upload_fixture().await;
    let (listener, backend) = listen().await;
    Arc::get_mut(&mut state)
        .unwrap()
        .media_backends
        .insert("local".into(), Arc::new(backend));
    (project, state, session, listener)
}

/// Reads one request to its end and returns its head in lower case.
async fn read_request(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    loop {
        assert_ne!(stream.read_buf(&mut data).await.unwrap(), 0);
        let Some(end) = data.windows(4).position(|part| part == b"\r\n\r\n") else {
            continue;
        };
        let head = std::str::from_utf8(&data[..end])
            .unwrap()
            .to_ascii_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .map_or(0, |length| length.trim().parse().unwrap());
        if data.len() >= end + 4 + length {
            return head;
        }
    }
}

/// The path a create-only write goes to.
async fn put_path(stream: &mut TcpStream) -> String {
    let head = read_request(stream).await;
    assert!(head.contains("\r\nif-none-match: *"), "{head}");
    let path = head.strip_prefix("put ").expect("a write");
    path.split(' ').next().unwrap().to_owned()
}

/// Stores objects, refuses taken names and drops the answer to its first write.
async fn serve(listener: TcpListener, objects: Arc<Mutex<Vec<String>>>) {
    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let path = put_path(&mut stream).await;
        let status = {
            let mut objects = objects.lock().unwrap();
            if objects.contains(&path) {
                412
            } else {
                objects.push(path);
                if objects.len() == 1 {
                    continue;
                }
                200
            }
        };
        let answer =
            format!("HTTP/1.1 {status} Fixture\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        stream.write_all(answer.as_bytes()).await.unwrap();
    }
}

#[tokio::test]
async fn a_write_whose_answer_is_lost_keeps_its_row_and_makes_no_second_file() {
    let (project, state, session, listener) = s3_fixture().await;
    let objects = Arc::new(Mutex::new(Vec::new()));
    let server = tokio::spawn(serve(listener, objects.clone()));
    tokio::time::pause();

    let (status, body) = upload_whole(&state, &session, "lost.pdf").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(*objects.lock().unwrap(), ["/fixture/lost.pdf"]);
    assert!(is_stored(&state, "lost.pdf").await);
    assert!(!is_stored(&state, "lost-2.pdf").await);
    // The kept claim marks the outcome as unknown.
    assert_eq!(claims(&state).await, 1);
    assert_nothing_locked(project.path(), &state).await;
    server.abort();
}

#[tokio::test]
async fn only_a_write_with_more_time_waits_longer_than_60_seconds() {
    // Connections are open once the system has them, without an accept.
    let (_listener, backend) = listen().await;
    tokio::time::pause();
    let whole_seconds = |started: Instant| started.elapsed().as_secs();

    let started = Instant::now();
    let written = backend
        .upload_new_with_more_time("a.pdf", b"a", "application/pdf")
        .await;
    assert!(matches!(written, Err(UploadNewError::Unknown(_))));
    assert_eq!(whole_seconds(started), 300);

    let started = Instant::now();
    let written = backend.upload_new("a.pdf", b"a", "application/pdf").await;
    assert!(matches!(written, Err(UploadNewError::Unknown(_))));
    assert_eq!(whole_seconds(started), 60);

    let started = Instant::now();
    let variant = backend.upload(".variants/a.webp", b"a", "image/webp").await;
    assert!(variant.is_err());
    assert_eq!(whole_seconds(started), 60);

    let started = Instant::now();
    assert!(backend.get("a.pdf").await.is_err());
    assert_eq!(whole_seconds(started), 60);
}

#[tokio::test]
async fn an_upload_waits_5_minutes_for_its_write() {
    let (_project, state, session, listener) = s3_fixture().await;
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "slow.pdf").await;
    upload.send(END).await;
    let (mut stream, _) = working(listener.accept()).await.unwrap();
    assert_eq!(working(put_path(&mut stream)).await, "/fixture/slow.pdf");
    // Less than the limit: the end of the upload needs a clock without jumps.
    tokio::time::sleep(Duration::from_secs(299)).await;
    assert!(!upload.answer.is_finished());
    let (status, body) = upload.answered().await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
}

#[tokio::test]
async fn a_move_on_s3_lets_the_project_go_after_60_seconds() {
    let (project, state, session, listener) = s3_fixture().await;
    let row = sakka_db::media::MediaRow {
        filename: "from.pdf".into(),
        content_type: "application/pdf".into(),
        size: 1,
        sha256: "from".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
    let request = Request::post("/admin/media/move")
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"from":"from.pdf","to":"to.pdf"}"#))
        .unwrap();
    tokio::time::pause();
    let _answer = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let (mut read, _) = working(listener.accept()).await.unwrap();
    let head = working(read_request(&mut read)).await;
    assert!(head.starts_with("get /fixture/from.pdf "), "{head}");
    let file = b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\na";
    working(read.write_all(file)).await.unwrap();
    let (mut write, _) = working(listener.accept()).await.unwrap();
    assert_eq!(working(put_path(&mut write)).await, "/fixture/to.pdf");

    let held = Instant::now();
    tokio::time::sleep(Duration::from_secs(59)).await;
    // A save takes this lock and waits while a move holds the project.
    working(crate::mutation_store::recovery::acquire(
        project.path(),
        &state.pool,
    ))
    .await
    .expect("the project is free");
    assert!(held.elapsed() < Duration::from_secs(65));
}
