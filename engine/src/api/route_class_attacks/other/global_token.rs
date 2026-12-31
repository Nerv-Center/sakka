//! Guesses at the instance API token from an anonymous client: on the LSP
//! WebSocket's `?token=` and in an `Authorization: Bearer` header. Each
//! wrong guess costs the server an Argon2 verification.
//!
//! Asserts that wrong guesses spend an attempt budget every server process
//! shares: the attempt after the budget answers 429, on the same server for
//! the WebSocket and on a second server over the same database for the
//! header. A client that changes its address within one IPv6 /64 spends the
//! same budget. Wrong tokens do not use up the sign-in attempts of people at
//! the same address, and a client whose right token the server has verified
//! once is never refused.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};

use super::quota_pair::{ATTEMPT_BUDGET, QuotaPair, answer, lsp_handshake, serve};
use crate::api::admission_attacks::{GLOBAL_TOKEN, LOCAL, WAN, bearer_request, request};

#[tokio::test]
async fn wrong_lsp_tokens_from_one_address_are_refused_after_the_budget() {
    let pair = QuotaPair::new("").await;
    let served = serve(pair.first.clone()).await;
    for attempt in 0..ATTEMPT_BUDGET {
        let status = lsp_handshake(&served, &format!("wrong-{attempt}"), WAN).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "wrong token {attempt} was not refused as a wrong token"
        );
    }
    let status = lsp_handshake(&served, "wrong-last", WAN).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the server verified a wrong LSP token after {ATTEMPT_BUDGET} wrong tokens from {WAN}"
    );
}

/// A request from a client that is not a browser, so the server checks the
/// header against the instance token.
fn guess(token: &str) -> Request<Body> {
    guess_from(WAN, token)
}

fn guess_from(ip: &str, token: &str) -> Request<Body> {
    let mut request = bearer_request(Method::GET, "/auth/capabilities", ip, token);
    request
        .headers_mut()
        .insert(header::USER_AGENT, "sakka-cli/1.0".parse().unwrap());
    request
}

#[tokio::test]
async fn wrong_bearer_tokens_spend_the_budget_shared_by_every_server() {
    let pair = QuotaPair::new("").await;
    for attempt in 0..ATTEMPT_BUDGET {
        let (status, body) = answer(&pair.first, guess(&format!("wrong-{attempt}"))).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "wrong token {attempt}: {body}"
        );
    }
    let (status, body) = answer(&pair.second, guess("wrong-last")).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the second server verified a wrong bearer token after {ATTEMPT_BUDGET} \
         wrong tokens from {WAN} on the first: {body}"
    );
}

#[tokio::test]
async fn an_ipv6_network_spends_one_budget_for_wrong_tokens() {
    let pair = QuotaPair::new("").await;
    for attempt in 0..ATTEMPT_BUDGET {
        let ip = format!("[2001:db8:7::{:x}]", attempt + 1);
        let (status, body) =
            answer(&pair.first, guess_from(&ip, &format!("wrong-{attempt}"))).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "wrong token {attempt}: {body}"
        );
    }
    let (status, body) = answer(&pair.first, guess_from("[2001:db8:7::ffff]", "wrong-last")).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "a new address in the same /64 got another budget: {body}"
    );
    let (status, body) = answer(&pair.first, guess_from("[2001:db8:7:1::1]", "wrong-other")).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "another /64 found its budget spent: {body}"
    );
}

#[tokio::test]
async fn wrong_bearer_tokens_leave_sign_in_open() {
    let pair = QuotaPair::new("").await;
    for attempt in 0..=ATTEMPT_BUDGET {
        answer(&pair.first, guess(&format!("wrong-{attempt}"))).await;
    }
    let sign_in = request(
        Method::POST,
        "/auth/login",
        WAN,
        None,
        Some(serde_json::json!({"username": "nobody-here", "password": "wrong"})),
    );
    let (status, body) = answer(&pair.first, sign_in).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a script with a wrong token blocked sign-in from its address: {body}"
    );
}

#[tokio::test]
async fn the_right_token_is_not_refused_however_often_it_is_sent() {
    let pair = QuotaPair::new("").await;
    for sent in 0..=2 * ATTEMPT_BUDGET {
        let (status, body) = answer(&pair.first, guess_from(LOCAL, GLOBAL_TOKEN)).await;
        assert_eq!(status, StatusCode::OK, "request {sent}: {body}");
    }
    for attempt in 0..=ATTEMPT_BUDGET {
        answer(&pair.first, guess_from(LOCAL, &format!("wrong-{attempt}"))).await;
    }
    let (status, body) = answer(&pair.first, guess_from(LOCAL, GLOBAL_TOKEN)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "wrong tokens from the same address stopped the right one: {body}"
    );
}
