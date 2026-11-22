//! TOTP step after a password first factor (`POST /auth/totp/verify`).

use super::*;
use crate::api::auth::credential_race_tests::install;
use sakka_db::users::Role;

/// An account with a password and TOTP, and the MFA token its password step
/// returned when signing in from `ip`.
async fn challenged(h: &Harness, username: &str, role: Role, ip: &str) -> (i64, String) {
    let id = h.user(username, role).await;
    sakka_db::totp::set_secret(h.pool(), id, TOTP_SECRET)
        .await
        .unwrap();
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            ip,
            None,
            Some(login_body(username)),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    let token = reply.json()["mfa_token"].as_str().unwrap().to_owned();
    (id, token)
}

fn verify_body(mfa_token: &str) -> serde_json::Value {
    serde_json::json!({"mfa_token": mfa_token, "code": totp_code(TOTP_SECRET)})
}

#[tokio::test]
async fn totp_session_refused_when_wan_deny_lands_after_policy_check() {
    let h = Harness::new().await;
    let (id, mfa) = challenged(&h, "totp-deny-race", Role::User, WAN).await;
    let (started, resume) = install("totp-session", "totp-deny-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/totp/verify",
        WAN,
        None,
        Some(verify_body(&mfa)),
    ));
    reached(started).await;
    h.set_network_policy(DENY_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn totp_session_refused_when_admin_wan_deny_lands_after_policy_check() {
    let h = Harness::new().await;
    let (id, mfa) = challenged(&h, "totp-admin-race", Role::Admin, WAN).await;
    let (started, resume) = install("totp-session", "totp-admin-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/totp/verify",
        WAN,
        None,
        Some(verify_body(&mfa)),
    ));
    reached(started).await;
    h.set_network_policy(DENY_ADMIN_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
#[ignore = "an in-flight TOTP step creates a session after its address is blocked"]
async fn totp_session_refused_when_address_block_lands_during_request() {
    let h = Harness::new().await;
    let (id, mfa) = challenged(&h, "totp-block-race", Role::User, WAN).await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/totp/verify",
        WAN,
        None,
        verify_body(&mfa),
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!(
        "held TOTP verify after block: {} {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.session_cookie, None,
        "the response set a session cookie"
    );
    assert_eq!(h.sessions_of(id).await, 0, "a session row was created");
}

#[tokio::test]
async fn totp_step_refused_from_address_blocked_after_password_step() {
    let h = Harness::new().await;
    let (id, mfa) = challenged(&h, "totp-blocked", Role::User, WAN).await;
    h.block_ip(WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/totp/verify",
            WAN,
            None,
            Some(verify_body(&mfa)),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn totp_step_refused_after_zone_denied_since_password_step() {
    let h = Harness::new().await;
    let (id, mfa) = challenged(&h, "totp-denied-zone", Role::User, WAN).await;
    h.set_network_policy(DENY_USER_WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/totp/verify",
            WAN,
            None,
            Some(verify_body(&mfa)),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

/// A challenge issued on the LAN and completed from a WAN address the policy
/// denies for this role.
#[tokio::test]
async fn totp_step_refused_when_completed_from_a_denied_zone() {
    let h = Harness::new().await;
    h.set_network_policy(DENY_USER_WAN).await;
    let (id, mfa) = challenged(&h, "totp-zone-hop", Role::User, LAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/totp/verify",
            WAN,
            None,
            Some(verify_body(&mfa)),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}
