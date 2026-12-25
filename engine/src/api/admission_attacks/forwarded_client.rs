//! Attacks on the client address a trusted proxy reports in
//! `X-Forwarded-For`, and on limits counted per client address.

use super::*;
use axum::http::HeaderValue;
use sakka_db::users::Role;

const X_FORWARDED_FOR: &str = "x-forwarded-for";

/// A harness that trusts `proxies` as its reverse proxies.
pub(super) async fn behind(proxies: &[&str]) -> Harness {
    let rows: Vec<String> = proxies.iter().map(|proxy| proxy.to_string()).collect();
    Harness::with(|state| {
        state.trusted_proxies =
            Arc::new(crate::api::client_ip::TrustedProxies::from_strings(&rows));
    })
    .await
}

/// `request` with the `X-Forwarded-For` line the proxy sends to Sakka.
fn forwarded(mut request: Request<Body>, line: &[u8]) -> Request<Body> {
    request
        .headers_mut()
        .insert(X_FORWARDED_FOR, HeaderValue::from_bytes(line).unwrap());
    request
}

/// nginx appends the address it saw to the line the client sent. When the
/// whole line was unreadable, the request resolved to the proxy's address, so
/// the block on the client's address did not apply.
#[tokio::test]
async fn a_blocked_client_stays_blocked_whatever_its_proxy_line_holds() {
    let mut admitted = Vec::new();
    for proxy in [LOCAL, "10.0.0.2"] {
        let h = behind(&[proxy]).await;
        h.block_ip(WAN).await;
        h.block_ip("2001:db8::80").await;
        for line in [
            b"203.0.113.80".as_slice(),
            b"\xff, 203.0.113.80",
            b"192.168.1.80, \xff, 203.0.113.80",
            b"[2001:db8::80]",
        ] {
            let reply = h
                .send(forwarded(
                    request(Method::GET, "/health", proxy, None, None),
                    line,
                ))
                .await;
            if reply.status != StatusCode::FORBIDDEN {
                admitted.push(format!(
                    "{:?} from {proxy}: {}",
                    String::from_utf8_lossy(line),
                    reply.status
                ));
            }
        }
    }
    assert!(admitted.is_empty(), "{admitted:#?}");
}

/// The policy accepts the instance token without a second factor from
/// localhost only.
#[tokio::test]
async fn a_byte_that_is_not_text_does_not_make_an_instance_token_local() {
    let h = behind(&[LOCAL]).await;
    let reply = h
        .send(forwarded(
            bearer_request(Method::GET, "/admin/users", LOCAL, GLOBAL_TOKEN),
            b"\xff, 203.0.113.80",
        ))
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{}", reply.body);
}

/// An administrator without a second factor can sign in on localhost only.
#[tokio::test]
async fn a_byte_that_is_not_text_does_not_make_an_admin_sign_in_local() {
    let h = behind(&[LOCAL]).await;
    let id = h.user("remote-admin", Role::Admin).await;
    let reply = h
        .send(forwarded(
            request(
                Method::POST,
                "/auth/login",
                LOCAL,
                None,
                Some(login_body("remote-admin")),
            ),
            b"\xff, 203.0.113.80",
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(h.sessions_of(id).await, 0);
}

/// A proxy that cannot name its client writes `unknown` or nothing. The
/// entries before that are the client's own, so they say nothing about where
/// it connects from.
#[tokio::test]
async fn a_client_its_proxy_cannot_name_does_not_choose_its_network_zone() {
    let h = behind(&[WAN]).await;
    let id = h.user("zone-chooser", Role::User).await;
    h.set_network_policy(DENY_USER_WAN).await;
    for line in [b"192.168.1.80, unknown".as_slice(), b"192.168.1.80,"] {
        let reply = h
            .send(forwarded(
                request(
                    Method::POST,
                    "/auth/login",
                    WAN,
                    None,
                    Some(login_body("zone-chooser")),
                ),
                line,
            ))
            .await;
        assert_eq!(
            reply.status,
            StatusCode::FORBIDDEN,
            "{}: {}",
            String::from_utf8_lossy(line),
            reply.body
        );
        assert_eq!(h.sessions_of(id).await, 0);
    }
}

/// One host usually controls a whole IPv6 /64, so each of its addresses must
/// not get its own allowance of instance token checks.
#[tokio::test]
async fn instance_token_checks_are_counted_per_ipv6_network() {
    let h = Harness::with(|state| {
        state.auth_rate_limiter =
            mamori::rate_limit::RateLimiter::new(1, std::time::Duration::from_secs(3600));
    })
    .await;
    // The token is right, so a check that ran ends at the MFA rule.
    for (client, checked) in [
        ("[2001:db8:1:2::1]", true),
        ("[2001:db8:1:2:ffff::2]", false),
        ("[2001:db8:1:3::1]", true),
    ] {
        let reply = h
            .send(bearer_request(
                Method::GET,
                "/admin/users",
                client,
                GLOBAL_TOKEN,
            ))
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{client}");
        assert_eq!(
            reply.body.contains("MFA is required"),
            checked,
            "{client}: {}",
            reply.body
        );
    }
}
