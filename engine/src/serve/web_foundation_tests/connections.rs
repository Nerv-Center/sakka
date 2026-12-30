//! Sakka's connection settings, over a local listener and a paused clock.
use super::*;
use axum::{Router, routing::get};
use sakka_db::test_support::HANG_LIMIT;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::oneshot,
    task::JoinHandle,
};

struct Served {
    client: TcpStream,
    stop: oneshot::Sender<()>,
    server: JoinHandle<Result<(), kiban::server::ServeError>>,
    _tmp: tempfile::TempDir,
}

/// Serve `routes` as Sakka does and open one connection.
async fn serve(routes: Router) -> Served {
    let (state, _, _, tmp) = fixture().await;
    let app = crate::serve::web_config::outer(
        routes,
        state,
        axum::http::HeaderMap::new(),
        Vec::new(),
        &Default::default(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(kiban::server::serve(listener, app, async {
        let _ = stopped.await;
    }));
    Served {
        client: TcpStream::connect(address).await.unwrap(),
        stop,
        server,
        _tmp: tmp,
    }
}

/// Request `/` and read until the response holds `end`.
async fn get_until(client: &mut TcpStream, end: &str) {
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    tokio::time::timeout(HANG_LIMIT, async {
        while !response.contains(end) {
            let mut bytes = [0u8; 1024];
            let read = client.read(&mut bytes).await.unwrap();
            assert_ne!(read, 0, "closed after {response:?}");
            response.push_str(std::str::from_utf8(&bytes[..read]).unwrap());
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {end:?} after {HANG_LIMIT:?}: {response:?}"));
}

/// Caddy sends the next request over a connection that was idle for up to two
/// minutes. If Sakka closed the connection first, that request could fail.
#[tokio::test]
async fn a_connection_idle_for_two_minutes_still_takes_a_request() {
    let mut served = serve(Router::new().route("/", get(|| async { "answered" }))).await;
    get_until(&mut served.client, "answered").await;
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(120)).await;
    tokio::time::resume();
    get_until(&mut served.client, "answered").await;
}

/// The event stream of the admin queue never ends. A shutdown leaves a request
/// more than the 30 seconds it may run and then drops what is still open.
#[tokio::test]
async fn a_shutdown_ends_while_an_event_stream_is_open() {
    let mut served = serve(Router::new().route(
        "/",
        get(|| async {
            Body::from_stream(tokio_stream::StreamExt::chain(
                tokio_stream::once(Ok::<_, std::io::Error>("event")),
                tokio_stream::pending(),
            ))
        }),
    ))
    .await;
    get_until(&mut served.client, "event").await;
    tokio::time::pause();
    let stopping = tokio::time::Instant::now();
    served.stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(60), served.server)
        .await
        .expect("the open stream blocks the shutdown")
        .unwrap()
        .unwrap();
    let waited = stopping.elapsed();
    assert!(waited >= Duration::from_secs(35), "{waited:?}");
    assert!(waited < Duration::from_secs(36), "{waited:?}");
}
