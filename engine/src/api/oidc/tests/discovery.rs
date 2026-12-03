//! Reading a provider's discovery document gives up on a server that never
//! answers.

use std::time::Duration;

use crate::api::oidc::fetch_discovery_document;

/// Only for a call that never returns. The read under test gives up after
/// 200 ms; this limit does not measure it.
const HANG_LIMIT: Duration = Duration::from_secs(30);

#[test]
fn discovery_gives_up_on_a_provider_that_never_answers() {
    // The kernel completes the connection, and nothing ever reads the
    // request or writes a response.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/.well-known/openid-configuration",
        listener.local_addr().unwrap()
    );
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(fetch_discovery_document(&url, Duration::from_millis(200)));
    });
    let result = finished
        .recv_timeout(HANG_LIMIT)
        .unwrap_or_else(|_| panic!("the discovery read did not return within {HANG_LIMIT:?}"));
    assert!(
        result.is_err(),
        "a provider that never answers gave a document"
    );
    drop(listener);
}
