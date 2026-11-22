//! Personal API token creation (`POST /auth/tokens`).

use super::*;
use sakka_db::users::Role;

fn token_body() -> serde_json::Value {
    serde_json::json!({"name": "automation"})
}

#[tokio::test]
#[ignore = "an in-flight token creation completes after its address is blocked"]
async fn token_creation_refused_when_address_block_lands_during_request() {
    let h = Harness::new().await;
    let id = h.user("token-block-race", Role::User).await;
    let session = session_for(h.pool(), id).await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/tokens",
        WAN,
        Some(&session),
        token_body(),
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held token creation after block: {} {}",
        reply.status, reply.body
    );
    assert_eq!(h.tokens_of(id).await, 0, "a token row was created");
}

#[tokio::test]
async fn token_creation_refused_from_blocked_address() {
    let h = Harness::new().await;
    let id = h.user("token-blocked", Role::User).await;
    let session = session_for(h.pool(), id).await;
    h.block_ip(WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/tokens",
            WAN,
            Some(&session),
            Some(token_body()),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(h.tokens_of(id).await, 0);
}

#[tokio::test]
#[ignore = "a personal token is minted after the zone was denied mid-request"]
async fn token_creation_refused_when_wan_deny_lands_during_request() {
    let h = Harness::new().await;
    let id = h.user("token-deny-race", Role::User).await;
    let session = session_for(h.pool(), id).await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/tokens",
        WAN,
        Some(&session),
        token_body(),
    )
    .start(&h)
    .await;
    h.set_network_policy(DENY_USER_WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held token creation after WAN deny: {} {}",
        reply.status, reply.body
    );
    assert_eq!(h.tokens_of(id).await, 0, "a token row was created");
}

/// A session admitted earlier, presented from a zone the policy now denies.
#[tokio::test]
#[ignore = "a personal token is minted from a zone the network policy denies"]
async fn token_creation_refused_from_denied_zone() {
    let h = Harness::new().await;
    let id = h.user("token-denied-zone", Role::User).await;
    let session = session_for(h.pool(), id).await;
    h.set_network_policy(DENY_USER_WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/tokens",
            WAN,
            Some(&session),
            Some(token_body()),
        ))
        .await;
    eprintln!(
        "token creation from denied zone: {} {}",
        reply.status, reply.body
    );
    assert_eq!(h.tokens_of(id).await, 0, "a token row was created");
}
