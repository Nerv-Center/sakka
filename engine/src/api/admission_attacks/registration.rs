//! Open registration and first-admin setup (`POST /auth/register`).

use super::*;
use crate::api::auth::credential_race_tests::install;

fn signup(username: &str) -> serde_json::Value {
    serde_json::json!({"username": username, "password": PASSWORD})
}

async fn open_registration() -> Harness {
    let h = Harness::new().await;
    sakka_db::settings::set(h.pool(), sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    h
}

async fn assert_no_account(h: &Harness, reply: &Reply, username: &str) {
    assert_eq!(
        reply.session_cookie, None,
        "the response set a session cookie"
    );
    assert!(
        h.account(username).await.is_none(),
        "an account row was created: {} {}",
        reply.status,
        reply.body
    );
}

#[tokio::test]
async fn registration_refused_when_registration_closes_after_open_check() {
    let h = open_registration().await;
    let (started, resume) = install("register-open-check", "reg-close-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        Some(signup("reg-close-race")),
    ));
    reached(started).await;
    h.set_registration(false).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_no_account(&h, &reply, "reg-close-race").await;
}

#[tokio::test]
async fn registration_refused_when_wan_deny_lands_after_policy_check() {
    let h = open_registration().await;
    let (started, resume) = install("register-open-check", "reg-deny-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        Some(signup("reg-deny-race")),
    ));
    reached(started).await;
    h.set_network_policy(DENY_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_no_account(&h, &reply, "reg-deny-race").await;
}

#[tokio::test]
async fn registration_refused_when_mfa_requirement_lands_after_policy_check() {
    let h = open_registration().await;
    let (started, resume) = install("register-open-check", "reg-mfa-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        Some(signup("reg-mfa-race")),
    ));
    reached(started).await;
    h.set_network_policy(MFA_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert!(
        reply
            .body
            .contains("This network requires two-factor authentication. Contact an administrator."),
        "{}",
        reply.body
    );
    assert_no_account(&h, &reply, "reg-mfa-race").await;
}

#[tokio::test]
async fn registration_refused_when_address_block_lands_during_request() {
    let h = open_registration().await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        signup("reg-block-race"),
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held registration after block: {} {}",
        reply.status, reply.body
    );
    assert_no_account(&h, &reply, "reg-block-race").await;
}

#[tokio::test]
async fn registration_refused_while_closed() {
    let h = Harness::new().await;
    h.set_registration(false).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(signup("reg-closed")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_no_account(&h, &reply, "reg-closed").await;
}

#[tokio::test]
async fn registration_refused_from_denied_zone() {
    let h = open_registration().await;
    h.set_network_policy(DENY_USER_WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(signup("reg-denied-zone")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_no_account(&h, &reply, "reg-denied-zone").await;
}

#[tokio::test]
async fn registration_refused_from_blocked_address() {
    let h = open_registration().await;
    h.block_ip(WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(signup("reg-blocked")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_no_account(&h, &reply, "reg-blocked").await;
}

const SETUP_TOKEN: &str = "synthetic-setup-token-4417";

pub(super) async fn setup_harness() -> Harness {
    let hash = crate::api::auth::hash_password(SETUP_TOKEN).unwrap();
    Harness::without_accounts(&format!("setup_token_hash = \"{hash}\"\n")).await
}

pub(super) fn setup_body(username: &str) -> serde_json::Value {
    serde_json::json!({"username": username, "password": PASSWORD, "setup_token": SETUP_TOKEN})
}

#[tokio::test]
async fn first_admin_setup_refused_from_blocked_address() {
    let h = setup_harness().await;
    h.block_ip(WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/register",
            WAN,
            None,
            Some(setup_body("setup-blocked")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_no_account(&h, &reply, "setup-blocked").await;
}

#[tokio::test]
pub(super) async fn first_admin_setup_refused_when_address_block_lands_during_request() {
    let h = setup_harness().await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/register",
        WAN,
        None,
        setup_body("setup-block-race"),
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held first-admin setup after block: {} {}",
        reply.status, reply.body
    );
    assert_no_account(&h, &reply, "setup-block-race").await;
}
