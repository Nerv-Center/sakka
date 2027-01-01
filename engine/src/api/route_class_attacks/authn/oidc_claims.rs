//! The OIDC callback at `GET /auth/oidc/callback` against a fake provider,
//! for a user `alice` already linked to her provider account.
//!
//! Each test first completes one sign-in by the rules, which proves the
//! setup, then sends one callback that breaks one rule: a replayed `state`,
//! a code issued for another flow's PKCE challenge, or an ID token or
//! UserInfo answer with a wrong nonce, issuer, audience, expiry or subject.
//! Asserts that the broken callback ends in `oidc_error=...` and leaves no
//! exchange code and no session behind.

use super::oidc_provider::{Broken, Flow, callback, harness_for, landing, provider, start};
use crate::api::admission_attacks::Harness;

const SIGNED_IN: &str = "/_kanri/login?oidc_code=";
const REFUSED: &str = "/_kanri/login?oidc_error=";

async fn exchange_codes(h: &Harness) -> usize {
    h.state.oidc_exchange_codes.lock().await.len()
}

/// Sign in by the rules once; returns the number of exchange codes after.
async fn sign_in_by_the_rules(h: &Harness) -> (Flow, usize) {
    let flow = start(h).await;
    let reply = callback(h, &flow, &flow.code()).await;
    assert!(
        landing(&reply).starts_with(SIGNED_IN),
        "a sign-in by the rules did not complete: {}",
        landing(&reply)
    );
    let codes = exchange_codes(h).await;
    assert_eq!(
        codes, 1,
        "a sign-in by the rules left {codes} exchange codes"
    );
    (flow, codes)
}

/// The broken callback was refused and changed nothing.
async fn assert_refused(h: &Harness, alice: i64, location: &str, codes_before: usize, what: &str) {
    assert!(
        location.starts_with(REFUSED),
        "a callback with {what} signed in: {location}"
    );
    assert_eq!(
        exchange_codes(h).await,
        codes_before,
        "a callback with {what} created an exchange code"
    );
    assert_eq!(
        h.sessions_of(alice).await,
        0,
        "a callback with {what} created a session"
    );
}

#[tokio::test]
async fn a_replayed_oidc_state_is_refused() {
    let provider = provider().await;
    let (h, alice) = harness_for(&provider).await;
    let (flow, codes) = sign_in_by_the_rules(&h).await;
    let replay = callback(&h, &flow, &flow.code()).await;
    assert_refused(&h, alice, landing(&replay), codes, "a replayed state").await;
}

#[tokio::test]
async fn a_code_issued_for_another_flows_pkce_challenge_is_refused() {
    let provider = provider().await;
    let (h, alice) = harness_for(&provider).await;
    let (_, codes) = sign_in_by_the_rules(&h).await;
    let victim = start(&h).await;
    let attacker = start(&h).await;
    assert_ne!(
        victim.challenge, attacker.challenge,
        "two flows share a PKCE challenge"
    );
    // The attacker's flow redeems a code bound to the victim's challenge.
    let injected = format!("{}.{}", attacker.nonce, victim.challenge);
    let reply = callback(&h, &attacker, &injected).await;
    assert_refused(
        &h,
        alice,
        landing(&reply),
        codes,
        "a code issued for another flow's PKCE challenge",
    )
    .await;
}

/// Sign in by the rules, then let the provider break `broken` and send one
/// more callback.
async fn assert_broken_answer_refused(broken: Broken, what: &str) {
    let provider = provider().await;
    let (h, alice) = harness_for(&provider).await;
    let (_, codes) = sign_in_by_the_rules(&h).await;
    provider.answer_with(broken);
    let flow = start(&h).await;
    let reply = callback(&h, &flow, &flow.code()).await;
    assert_refused(&h, alice, landing(&reply), codes, what).await;
}

#[tokio::test]
async fn an_id_token_with_another_nonce_is_refused() {
    assert_broken_answer_refused(Broken::Nonce, "an ID token nonce the flow did not send").await;
}

#[tokio::test]
async fn an_id_token_from_another_issuer_is_refused() {
    assert_broken_answer_refused(Broken::Issuer, "an ID token from another issuer").await;
}

#[tokio::test]
async fn an_id_token_for_another_client_is_refused() {
    assert_broken_answer_refused(Broken::Audience, "an ID token for another client").await;
}

#[tokio::test]
async fn an_expired_id_token_is_refused() {
    assert_broken_answer_refused(Broken::Expiry, "an ID token that expired an hour ago").await;
}

#[tokio::test]
async fn a_userinfo_answer_for_another_subject_is_refused() {
    assert_broken_answer_refused(
        Broken::UserInfoSubject,
        "a UserInfo subject other than the ID token's",
    )
    .await;
}
