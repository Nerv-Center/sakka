//! Exercise Sakka's actual classified API over a local listener with fake accounts.
use super::*;
use axum::{Extension, Router, routing::get};
use sakka_db::test_support::HANG_LIMIT;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
async fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let mut message = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\n");
    for (key, value) in headers {
        message.push_str(&format!("{key}: {value}\r\n"));
    }
    message.push_str("Connection: close\r\nContent-Length: 0\r\n\r\n");
    stream.write_all(message.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    tokio::time::timeout(HANG_LIMIT, stream.take(128 * 1024).read_to_end(&mut bytes))
        .await
        .unwrap_or_else(|_| panic!("{method} {path}: no complete response after {HANG_LIMIT:?}"))
        .unwrap();
    let response = String::from_utf8(bytes).unwrap();
    let status = response.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, response)
}

type Server = tokio::task::JoinHandle<Result<(), kiban::server::ServeError>>;

/// Serve the API of `state` on a local port until the sender is used.
async fn listen(state: &Arc<AppState>) -> (SocketAddr, tokio::sync::oneshot::Sender<()>, Server) {
    let (api, maintenance) = crate::api::protected_router(state.clone()).into_parts();
    let routes = Router::new().nest("/api", api).route(
        "/client",
        get(
            |Extension(ip): Extension<crate::api::ClientIp>| async move {
                ip.0.unwrap_or("unknown".into())
            },
        ),
    );
    let headers = axum::http::HeaderMap::from_iter([(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    )]);
    let app = crate::serve::web_config::outer(
        routes,
        state.clone(),
        headers,
        maintenance,
        &Default::default(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(kiban::server::serve(listener, app, async {
        let _ = stop_rx.await;
    }));
    (address, stop_tx, server)
}

#[tokio::test]
async fn native_sakka_uses_current_sessions_policy_and_transport_identity() {
    let (state, token, user_id, _tmp) = fixture().await;
    let (address, stop_tx, server) = listen(&state).await;
    assert_eq!(request(address, "GET", "/api/health", &[]).await.0, 200);
    assert_eq!(
        request(address, "GET", "/api/auth/me", &[("x-role", "admin")])
            .await
            .0,
        401
    );
    let cookie = format!("sakka_session={token}");
    let authenticated = [("cookie", cookie.as_str())];
    let (status, me) = request(address, "GET", "/api/auth/me", &authenticated).await;
    assert_eq!(status, 200);
    assert!(me.contains("boundary-user"));
    assert_eq!(
        request(address, "GET", "/api/settings/instance", &authenticated)
            .await
            .0,
        403
    );
    assert_eq!(
        request(
            address,
            "POST",
            "/api/auth/logout",
            &[
                ("cookie", cookie.as_str()),
                ("origin", "https://foreign.example")
            ]
        )
        .await
        .0,
        403
    );
    let (_, ip) = request(address, "GET", "/client", &[]).await;
    assert!(ip.ends_with("127.0.0.1"), "{ip}");
    // No proxy is trusted, so the address it names is not believed. The
    // client of a request that a proxy passed on is not on localhost either.
    let (_, ip) = request(
        address,
        "GET",
        "/client",
        &[("x-forwarded-for", "203.0.113.9")],
    )
    .await;
    assert!(ip.ends_with("unknown"), "{ip}");
    sakka_db::sessions::delete(&state.pool, &token)
        .await
        .unwrap();
    let (status, denied) = request(address, "GET", "/api/auth/me", &authenticated).await;
    assert_eq!(status, 401);
    assert!(denied.contains("x-content-type-options: nosniff"));
    let expired = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &expired, user_id, -1)
        .await
        .unwrap();
    let expired_cookie = format!("sakka_session={expired}");
    assert_eq!(
        request(
            address,
            "GET",
            "/api/auth/me",
            &[("cookie", &expired_cookie)]
        )
        .await
        .0,
        401
    );
    stop_tx.send(()).unwrap();
    server.await.unwrap().unwrap();
}

/// The headers with which a browser opens a WebSocket.
const UPGRADE: [(&str, &str); 4] = [
    ("connection", "upgrade"),
    ("upgrade", "websocket"),
    ("sec-websocket-version", "13"),
    ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ=="),
];

/// Ask a server without an instance token for the language server, once with
/// each of `headers` added, and return the answers. The language server opens
/// the whole project for a local request. It is switched off here, so a
/// request that gets that far is answered with 503.
async fn open_language_server(headers: &[Option<(&str, &str)>]) -> Vec<(u16, String)> {
    let (state, _, _, tmp) = fixture().await;
    let config =
        "title = \"Test\"\nbase_url = \"http://localhost\"\n[editor]\ntinymist_lsp = false\n";
    std::fs::write(tmp.path().join("sakka.toml"), config).unwrap();
    let Ok(mut open) = Arc::try_unwrap(state) else {
        panic!("the fixture keeps the state")
    };
    open.api_token_hash = None;
    open.dev_mode = true;
    let (address, stop_tx, server) = listen(&Arc::new(open)).await;
    let mut replies = Vec::new();
    for header in headers {
        let sent: Vec<_> = UPGRADE.into_iter().chain(*header).collect();
        replies.push(request(address, "GET", "/api/lsp", &sent).await);
    }
    stop_tx.send(()).unwrap();
    server.await.unwrap().unwrap();
    replies
}

#[tokio::test]
async fn the_language_server_needs_a_token_through_a_proxy() {
    let replies = open_language_server(&[None, Some(("x-forwarded-for", "203.0.113.9"))]).await;
    assert_eq!(replies[0].0, 503, "{}", replies[0].1);
    assert_eq!(replies[1].0, 401, "{}", replies[1].1);
}

/// A browser lets every page open a WebSocket to this machine and read from it.
#[tokio::test]
async fn the_language_server_needs_a_token_for_a_page_from_elsewhere() {
    let pages = [
        ("http://localhost:5173", 503),
        ("http://127.0.0.1:4444", 503),
        ("https://other-site.example", 401),
        ("http://localhost.example", 401),
        ("null", 401),
    ];
    let replies = open_language_server(&pages.map(|(page, _)| Some(("origin", page)))).await;
    for ((page, status), reply) in pages.iter().zip(replies) {
        assert_eq!(reply.0, *status, "{page}: {}", reply.1);
    }
}
