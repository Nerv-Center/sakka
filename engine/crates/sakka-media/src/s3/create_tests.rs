//! Exercise conditional S3 PUT headers against a bounded local HTTP fixture.

use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

fn request(stream: &mut TcpStream) -> String {
    // Accepted sockets inherit nonblocking mode on Windows. The listener polls
    // for a bounded arrival; each accepted request uses bounded blocking I/O.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(crate::tests::HANG_LIMIT))
        .unwrap();
    stream
        .set_write_timeout(Some(crate::tests::HANG_LIMIT))
        .unwrap();
    let mut data = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "request must contain complete headers");
        data.extend_from_slice(&buffer[..read]);
        assert!(data.len() < 64 * 1024);
        if let Some(end) = data.windows(4).position(|part| part == b"\r\n\r\n") {
            let headers = String::from_utf8(data[..end].to_vec()).unwrap();
            let length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            assert!(length < 1024);
            if data.len() >= end + 4 + length {
                return headers.to_ascii_lowercase();
            }
        }
    }
}

fn fixture(statuses: Vec<u16>) -> (S3Backend, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let mut headers = Vec::new();
        for status in statuses {
            let deadline = Instant::now() + crate::tests::HANG_LIMIT;
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(error) => panic!("S3 request did not arrive: {error}"),
                }
            };
            headers.push(request(&mut stream));
            write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: 0\r\nConnection: close\r\nETag: \"fixture\"\r\n\r\n").unwrap();
        }
        headers
    });
    let backend = S3Backend::from_backend_config(
        &BackendConfig {
            backend_type: "s3".into(),
            endpoint: Some(endpoint.clone()),
            bucket: Some("fixture".into()),
            region: Some("us-east-1".into()),
            access_key: Some("fixture-access".into()),
            secret_key: Some("fixture-secret".into()),
            public_url: Some(endpoint),
            path_style: true,
        },
        "fixture",
    )
    .unwrap();
    (backend, worker)
}

#[tokio::test]
async fn originals_send_conditional_put_without_changing_variant_writes() {
    let (backend, worker) = fixture(vec![200, 412, 200]);
    backend
        .upload_new("original.pdf", b"original", "application/pdf")
        .await
        .unwrap();
    assert!(matches!(
        backend
            .upload_new("original.pdf", b"replacement", "application/pdf")
            .await,
        Err(UploadNewError::Conflict)
    ));
    backend
        .upload(".variants/original.webp", b"variant", "image/webp")
        .await
        .unwrap();
    let requests = worker.join().unwrap();
    assert!(requests[0].lines().any(|line| line == "if-none-match: *"));
    assert!(requests[1].lines().any(|line| line == "if-none-match: *"));
    assert!(!requests[2].contains("if-none-match:"));
}

#[tokio::test]
async fn server_errors_preserve_uncertain_write_outcomes() {
    let (backend, worker) = fixture(vec![500]);
    assert!(matches!(
        backend
            .upload_new("original.pdf", b"original", "application/pdf")
            .await,
        Err(UploadNewError::Unknown(_))
    ));
    worker.join().unwrap();
}

#[tokio::test]
async fn a_rename_only_copies() {
    let (backend, worker) = fixture(vec![200, 200]);
    let entry = backend.rename("from.mp4", "to.mp4").await.unwrap();
    assert_eq!(entry.name, "to.mp4");
    assert!(backend.rename_copies());
    let requests = worker.join().unwrap();
    assert!(requests[0].starts_with("get /fixture/from.mp4 "));
    assert!(requests[1].starts_with("put /fixture/to.mp4 "));
}

#[tokio::test]
async fn only_a_404_says_that_a_file_does_not_exist() {
    let (backend, worker) = fixture(vec![404, 500, 403]);
    for (missing, denied) in [(true, false), (false, false), (false, true)] {
        let error = backend.get("original.pdf").await.unwrap_err();
        assert_eq!(crate::is_missing(&error), missing, "{error}");
        assert_eq!(crate::is_denied(&error), denied, "{error}");
    }
    worker.join().unwrap();
}
