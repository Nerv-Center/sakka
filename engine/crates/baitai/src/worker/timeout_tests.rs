//! Every worker HTTP call gives up on a server that never answers.

use super::*;

/// Only for a call that never returns. The calls under test give up after
/// 200 ms; this limit does not measure them.
const HANG_LIMIT: Duration = Duration::from_secs(30);

const SHORT: CallTimeouts = CallTimeouts {
    job_call: Duration::from_millis(200),
    byte_transfer: Duration::from_millis(200),
};

/// A listener whose connections the kernel completes and that never reads a
/// request or writes a response, and a client whose job and media URLs both
/// point at it.
fn silent_server() -> (std::net::TcpListener, Client) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let client = Client::with_timeouts(base, None, "worker-key".into(), &[], SHORT).unwrap();
    (listener, client)
}

fn job() -> Job {
    Job {
        id: 1,
        claim_token: Some("claim".into()),
        media_filename: "space/photo.png".into(),
        kind: JobKind::Jxl,
        quality: 80,
        video: None,
        blender: None,
        download_url: "/media-cap/readcap".into(),
        outputs: vec![],
    }
}

/// Run `call` on its own thread and return its result, or fail the test when
/// it has not returned within `HANG_LIMIT`.
fn within_hang_limit<T: Send + 'static>(
    what: &str,
    call: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(call());
    });
    finished
        .recv_timeout(HANG_LIMIT)
        .unwrap_or_else(|_| panic!("{what} did not return within {HANG_LIMIT:?}"))
}

#[test]
fn claim_gives_up_on_a_server_that_never_answers() {
    let (listener, client) = silent_server();
    let result = within_hang_limit("the claim", move || client.claim().map(|_| ()));
    assert!(result.is_err(), "a server that never answers gave a claim");
    drop(listener);
}

#[test]
fn progress_gives_up_on_a_server_that_never_answers() {
    let (listener, client) = silent_server();
    let result = within_hang_limit("the progress report", move || client.progress(&job(), 25));
    assert!(
        result.is_err(),
        "a server that never answers took a progress report"
    );
    drop(listener);
}

#[test]
fn complete_gives_up_on_a_server_that_never_answers() {
    let (listener, client) = silent_server();
    let result = within_hang_limit("the complete report", move || client.complete(&job()));
    assert!(
        result.is_err(),
        "a server that never answers took a complete report"
    );
    drop(listener);
}

#[test]
fn fail_gives_up_on_a_server_that_never_answers() {
    let (listener, client) = silent_server();
    let request = FailRequest {
        error: "encode failed".into(),
        stage: Some("encode".into()),
        exit_code: None,
        log: None,
    };
    let result = within_hang_limit("the fail report", move || client.fail(&job(), request));
    assert!(
        result.is_err(),
        "a server that never answers took a fail report"
    );
    drop(listener);
}

#[test]
fn download_gives_up_on_a_server_that_never_answers() {
    let (listener, client) = silent_server();
    let result = within_hang_limit("the download", move || client.download(&job()).map(|_| ()));
    assert!(
        result.is_err(),
        "a server that never answers gave the original"
    );
    drop(listener);
}

#[test]
fn upload_gives_up_on_a_server_that_never_answers() {
    let (listener, client) = silent_server();
    let result = within_hang_limit("the upload", move || {
        client.upload_variant("/media-cap/writecap", b"variant bytes")
    });
    assert!(
        result.is_err(),
        "a server that never answers took a variant"
    );
    drop(listener);
}
