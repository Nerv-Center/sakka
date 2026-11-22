//! Exercise Sakka's actual classified API over a local listener with fake accounts.
use super::*;
use axum::{Extension, Router, routing::get};
use std::{net::SocketAddr, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
/// Only for a response that never ends, such as a connection the server keeps
/// open. How long an answer takes depends on the machine and its load, so the
/// test does not limit it.
const HANG_LIMIT: Duration = Duration::from_secs(30);
async fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let mut message = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n"
    );
    for (key, value) in headers {
        message.push_str(&format!("{key}: {value}\r\n"));
    }
    message.push_str("\r\n");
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
#[tokio::test]
async fn native_sakka_uses_current_sessions_policy_and_transport_identity() {
    let (state, token, user_id, _tmp) = fixture().await;
    let (api, maintenance) = crate::api::protected_router(state.clone()).into_parts();
    let routes = Router::new().nest("/api", api).route(
        "/client",
        get(|Extension(ip): Extension<crate::api::ClientIp>| async move { ip.0.unwrap() }),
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
    let (_, ip) = request(
        address,
        "GET",
        "/client",
        &[("x-forwarded-for", "203.0.113.9")],
    )
    .await;
    assert!(ip.ends_with("127.0.0.1"));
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
