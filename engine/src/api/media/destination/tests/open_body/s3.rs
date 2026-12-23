//! Requests to an S3 storage that is slow, loses an answer or never sends one.

use super::*;
use crate::api::rbac_http_test::post_request;
use crate::hang_guard::ending;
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

const MB: usize = 1024 * 1024;

/// The library entry of a file in the storage of [`s3_fixture`].
async fn add_row(state: &AppState, name: &str, size: usize) {
    let row = sakka_db::media::MediaRow {
        filename: name.into(),
        content_type: "application/pdf".into(),
        size: size as i64,
        sha256: name.into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &row).await.unwrap();
}

/// An answer to a read: a file with the content "a".
const FILE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\na";

/// Give every library entry the checksum of the file "a".
async fn record_checksum(state: &AppState) {
    let checksum: String = <sha2::Sha256 as sha2::Digest>::digest(b"a")
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    sqlx::query("UPDATE media SET sha256 = $1")
        .bind(checksum)
        .execute(&state.pool)
        .await
        .unwrap();
}

/// The next request, which must read `path`.
async fn next_read(listener: &TcpListener, path: &str) -> TcpStream {
    let (mut stream, _) = working(listener.accept()).await.unwrap();
    let head = working(read_request(&mut stream)).await;
    assert!(head.starts_with(&format!("get {path} ")), "{head}");
    stream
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
async fn a_request_has_60_seconds_and_5_more_for_each_started_mb() {
    // Connections are open once the system has them, without an accept.
    let (_listener, backend) = listen().await;
    tokio::time::pause();
    for (size, limit) in [(0, 60), (1, 65), (MB, 65), (MB + 1, 70), (5 * MB, 85)] {
        let data = vec![b'a'; size];

        let started = Instant::now();
        let written = ending(backend.upload_new("a.pdf", &data, "application/pdf")).await;
        let error = written.unwrap_err();
        assert!(matches!(error, UploadNewError::Unknown(_)));
        assert!(sakka_media::is_unanswered(&error.into()));
        assert_eq!(started.elapsed().as_secs(), limit);

        let started = Instant::now();
        let variant = backend.upload(".variants/a.webp", &data, "image/webp");
        let error = ending(variant).await.unwrap_err();
        assert!(sakka_media::is_unanswered(&error));
        assert_eq!(started.elapsed().as_secs(), limit);

        let started = Instant::now();
        let read = backend.get_sized("a.pdf", Some(size as u64));
        let error = ending(read).await.unwrap_err();
        assert!(sakka_media::is_unanswered(&error));
        assert_eq!(started.elapsed().as_secs(), limit);
    }
    // No request has longer than one for 55 MB, whatever size is recorded.
    let largest = 55 * MB as u64;
    for size in [None, Some(largest), Some(largest + 1), Some(u64::MAX)] {
        let started = Instant::now();
        assert!(ending(backend.get_sized("a.pdf", size)).await.is_err());
        assert_eq!(started.elapsed().as_secs(), 335, "{size:?}");
    }
}

#[tokio::test]
async fn a_list_and_a_delete_without_an_answer_end_after_60_seconds() {
    let (_listener, backend) = listen().await;
    tokio::time::pause();

    let started = Instant::now();
    assert!(ending(backend.list()).await.is_err());
    assert_eq!(started.elapsed().as_secs(), 60);

    let started = Instant::now();
    let error = ending(backend.delete("a.pdf")).await.unwrap_err();
    assert!(sakka_media::is_unanswered(&error));
    assert_eq!(started.elapsed().as_secs(), 60);

    let renamed = backend.rename_sized("a.pdf", "b.pdf", Some(1));
    let error = ending(renamed).await.unwrap_err();
    assert!(sakka_media::is_unanswered(&error));
}

#[tokio::test]
async fn each_page_of_a_list_has_60_seconds() {
    let (listener, backend) = listen().await;
    tokio::time::pause();
    let list = tokio::spawn(async move { backend.list().await });
    for (file, next) in [
        (
            "a.pdf",
            "<NextContinuationToken>more</NextContinuationToken>",
        ),
        ("b.pdf", ""),
    ] {
        let (mut stream, _) = working(listener.accept()).await.unwrap();
        let head = working(read_request(&mut stream)).await;
        let is_second = head.contains("continuation-token=more");
        assert_eq!(is_second, file == "b.pdf", "{head}");
        tokio::time::sleep(Duration::from_secs(45)).await;
        assert!(!list.is_finished());
        let page = format!(
            "<ListBucketResult><Name>fixture</Name><IsTruncated>{}</IsTruncated>{next}\
             <Contents><Key>{file}</Key><LastModified>2026-01-01T00:00:00Z</LastModified>\
             <Size>1</Size></Contents></ListBucketResult>",
            !next.is_empty()
        );
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        working(stream.write_all(answer.as_bytes())).await.unwrap();
    }
    let files = working(list).await.unwrap().unwrap();
    let names: Vec<_> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["a.pdf", "b.pdf"]);
}

#[tokio::test]
async fn a_read_of_unknown_size_may_take_4_minutes() {
    let (listener, backend) = listen().await;
    tokio::time::pause();
    let read = tokio::spawn(async move { backend.get("slow.pdf").await });
    let mut stream = next_read(&listener, "/fixture/slow.pdf").await;
    let half = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\na";
    working(stream.write_all(half)).await.unwrap();
    tokio::time::sleep(Duration::from_secs(4 * 60)).await;
    assert!(!read.is_finished());
    working(stream.write_all(b"b")).await.unwrap();
    assert_eq!(working(read).await.unwrap().unwrap(), b"ab");
}

#[tokio::test]
async fn an_archive_waits_4_minutes_for_a_large_file() {
    let (_project, state, session, listener) = s3_fixture().await;
    add_row(&state, "first.pdf", 1).await;
    add_row(&state, "slow.pdf", 50 * MB).await;
    let request = post_request(
        "/admin/media/download-zip",
        Some(&session),
        serde_json::json!({"filenames": ["first.pdf", "slow.pdf"]}),
    );
    tokio::time::pause();
    let answer = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let mut first = next_read(&listener, "/fixture/first.pdf").await;
    working(first.write_all(FILE)).await.unwrap();
    let answer = working(answer).await.unwrap().unwrap();
    assert_eq!(answer.status(), StatusCode::OK);

    let mut slow = next_read(&listener, "/fixture/slow.pdf").await;
    // The archive is written on a blocking thread, which keeps the paused
    // clock from jumping by itself.
    tokio::time::advance(Duration::from_secs(4 * 60)).await;
    working(slow.write_all(FILE)).await.unwrap();
    let archive = working(to_bytes(answer.into_body(), 64 * 1024))
        .await
        .unwrap();
    let archive = zip::ZipArchive::new(std::io::Cursor::new(archive)).unwrap();
    assert_eq!(archive.len(), 2);
}

#[tokio::test]
async fn an_upload_waits_100_seconds_for_the_write_of_a_file_of_20_mb() {
    let (_project, state, session, listener) = s3_fixture().await;
    tokio::time::pause();
    let upload = OpenUpload::receiving(&state, &session, "slow.pdf").await;
    for _ in 0..20 {
        upload.send(vec![b'a'; MB]).await;
    }
    upload.send(END).await;
    let (mut stream, _) = working(listener.accept()).await.unwrap();
    assert_eq!(working(put_path(&mut stream)).await, "/fixture/slow.pdf");
    // Less than the limit: the end of the upload needs a clock without jumps.
    tokio::time::sleep(Duration::from_secs(100)).await;
    assert!(!upload.answer.is_finished());
    working(stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"))
        .await
        .unwrap();
    let (status, body) = upload.answered().await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Moves a file of `size` bytes while its write gets no answer, and expects
/// the project to be free after `limit` seconds and not before.
async fn move_holds_the_project_for(size: usize, limit: u64) {
    let (project, state, session, listener) = s3_fixture().await;
    add_row(&state, "from.pdf", size).await;
    let request = post_request(
        "/admin/media/move",
        Some(&session),
        serde_json::json!({"from": "from.pdf", "to": "to.pdf"}),
    );
    tokio::time::pause();
    let _answer = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let mut read = next_read(&listener, "/fixture/from.pdf").await;
    let mut file =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n")
            .into_bytes();
    file.resize(file.len() + size, b'a');
    working(read.write_all(&file)).await.unwrap();
    let (mut write, _) = working(listener.accept()).await.unwrap();
    assert_eq!(working(put_path(&mut write)).await, "/fixture/to.pdf");

    let held = Instant::now();
    tokio::time::sleep(Duration::from_secs(limit - 10)).await;
    // The write still waits for its answer.
    let waiting = write.try_read(&mut [0]).unwrap_err();
    assert_eq!(waiting.kind(), std::io::ErrorKind::WouldBlock);
    tokio::time::sleep(Duration::from_secs(9)).await;
    // A save takes this lock and waits while a move holds the project.
    working(crate::mutation_store::recovery::acquire(
        project.path(),
        &state.pool,
    ))
    .await
    .expect("the project is free");
    assert!(held.elapsed() < Duration::from_secs(limit + 5));
}

#[tokio::test]
async fn a_move_of_a_small_file_on_s3_lets_the_project_go_after_65_seconds() {
    move_holds_the_project_for(1, 65).await;
}

#[tokio::test]
async fn a_move_of_a_file_of_5_mb_on_s3_lets_the_project_go_after_85_seconds() {
    move_holds_the_project_for(5 * MB, 85).await;
}

#[tokio::test]
async fn a_storage_move_waits_65_seconds_for_a_version_of_a_small_file() {
    let (project, state, session, listener) = s3_fixture().await;
    add_row(&state, "from.mov", 1).await;
    record_checksum(&state).await;
    let request = post_request(
        "/admin/media/migrate",
        Some(&session),
        serde_json::json!({"source": "local", "destination": "archive", "delete_source": true}),
    );
    tokio::time::pause();
    let _answer = tokio::spawn(crate::api::router(state.clone()).oneshot(request));
    let mut original = next_read(&listener, "/fixture/from.mov").await;
    working(original.write_all(FILE)).await.unwrap();
    let version = next_read(&listener, "/fixture/.variants/from.mov.thumb.jpg").await;

    let held = Instant::now();
    tokio::time::sleep(Duration::from_secs(55)).await;
    // The read still waits for its answer.
    let waiting = version.try_read(&mut [0]).unwrap_err();
    assert_eq!(waiting.kind(), std::io::ErrorKind::WouldBlock);
    tokio::time::sleep(Duration::from_secs(9)).await;
    // The move lets the project go once it has given up. The request itself
    // was answered before, by the limit for a route.
    working(crate::mutation_store::recovery::acquire(
        project.path(),
        &state.pool,
    ))
    .await
    .expect("the project is free");
    assert!(held.elapsed() < Duration::from_secs(70));
    assert!(working(is_stored(&state, "from.mov")).await);
}
