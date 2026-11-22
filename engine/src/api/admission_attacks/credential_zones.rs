//! Credentials with no second factor presented from zones where the policy
//! would refuse that admin a sign-in without MFA: the instance API token on
//! an admin route, and an LSP ticket minted on localhost.
//!
//! The LSP WebSocket needs a real connection upgrade, so its attacks serve the
//! router on a local listener that trusts its loopback peer as a proxy and set
//! the client address with `X-Forwarded-For`.

use super::*;
use sakka_db::users::Role;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Statuses that mean the request was refused before the credential did
/// anything.
fn refused(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN
}

#[tokio::test]
async fn instance_token_works_on_admin_route_from_localhost() {
    let h = Harness::new().await;
    let reply = h
        .send(bearer_request(
            Method::GET,
            "/admin/users",
            LOCAL,
            GLOBAL_TOKEN,
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
}

/// The instance token carries the admin role and no second factor. The
/// default policy refuses an admin without MFA outside localhost.
#[tokio::test]
#[ignore = "the instance token works on an admin route from the WAN"]
async fn instance_token_refused_on_admin_route_from_wan() {
    let h = Harness::new().await;
    let reply = h
        .send(bearer_request(
            Method::GET,
            "/admin/users",
            WAN,
            GLOBAL_TOKEN,
        ))
        .await;
    eprintln!(
        "GET /admin/users from {WAN} with the instance token: {}",
        reply.status
    );
    assert!(refused(reply.status), "{} {}", reply.status, reply.body);
}

/// The administrator MFA floor covers the LAN as well.
#[tokio::test]
#[ignore = "the instance token works on an admin route from the LAN"]
async fn instance_token_refused_on_admin_route_from_lan() {
    let h = Harness::new().await;
    let reply = h
        .send(bearer_request(
            Method::GET,
            "/admin/users",
            LAN,
            GLOBAL_TOKEN,
        ))
        .await;
    eprintln!(
        "GET /admin/users from {LAN} with the instance token: {}",
        reply.status
    );
    assert!(refused(reply.status), "{} {}", reply.status, reply.body);
}

/// A harness that trusts its loopback peer as a proxy, with one space the
/// admin `ticket-admin` (no TOTP) can write to. Returns that admin's session,
/// signed in on localhost.
async fn ticket_harness() -> (Harness, String) {
    let h = Harness::with(|state| {
        state.trusted_proxies = Arc::new(crate::api::client_ip::TrustedProxies::from_strings(&[
            "127.0.0.1".to_owned(),
        ]));
    })
    .await;
    crate::api::rbac_http_test::seed_space(h.pool(), &h.state.project_dir, "alpha", "public").await;
    let id = h.user("ticket-admin", Role::Admin).await;
    sakka_db::permissions::set(h.pool(), id, "alpha", "author")
        .await
        .unwrap();
    let session = super::lan_credentials::sign_in(&h, "ticket-admin", LOCAL).await;
    (h, session)
}

async fn mint_lsp_ticket(h: &Harness, session: &str) -> String {
    let reply = h
        .send(request(
            Method::POST,
            "/auth/lsp-ticket",
            LOCAL,
            Some(session),
            Some(serde_json::json!({"space": "alpha"})),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.json()["ticket"].as_str().unwrap().to_owned()
}

/// Open `/lsp?token=` on a real connection as client `ip` and return the
/// response status. A refusal is 401 or 403; anything else (101, or 503 when
/// tinymist is unavailable) means the ticket was accepted.
async fn redeem_lsp_ticket(h: &Harness, ticket: &str, ip: &str) -> StatusCode {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = h.app.clone();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let handshake = format!(
        "GET /lsp?token={ticket} HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: {ip}\r\n\
         Upgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(handshake.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), async {
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0u8];
            stream.read_exact(&mut byte).await.unwrap();
            head.push(byte[0]);
            assert!(head.len() < 8192, "response head too long");
        }
    })
    .await
    .expect("LSP response head");
    server.abort();
    let line = String::from_utf8_lossy(&head);
    let code: u16 = line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status in {line:?}"));
    eprintln!("GET /lsp from {ip}: {code}");
    StatusCode::from_u16(code).unwrap()
}

#[tokio::test]
async fn lsp_ticket_minted_on_localhost_works_from_localhost() {
    let (h, session) = ticket_harness().await;
    let ticket = mint_lsp_ticket(&h, &session).await;
    let status = redeem_lsp_ticket(&h, &ticket, LOCAL).await;
    assert!(!refused(status), "ticket refused on localhost: {status}");
}

/// An admin without TOTP signs in on localhost and mints an LSP ticket, then
/// redeems it from the LAN, where that admin cannot sign in without MFA.
#[tokio::test]
#[ignore = "an LSP ticket minted on localhost without MFA works from the LAN"]
async fn lsp_ticket_minted_on_localhost_refused_from_lan() {
    let (h, session) = ticket_harness().await;
    let ticket = mint_lsp_ticket(&h, &session).await;
    let status = redeem_lsp_ticket(&h, &ticket, LAN).await;
    assert!(refused(status), "ticket accepted from {LAN}: {status}");
}

/// The same ticket redeemed from the WAN.
#[tokio::test]
#[ignore = "an LSP ticket minted on localhost without MFA works from the WAN"]
async fn lsp_ticket_minted_on_localhost_refused_from_wan() {
    let (h, session) = ticket_harness().await;
    let ticket = mint_lsp_ticket(&h, &session).await;
    let status = redeem_lsp_ticket(&h, &ticket, WAN).await;
    assert!(refused(status), "ticket accepted from {WAN}: {status}");
}
