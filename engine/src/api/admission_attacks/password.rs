//! Password sign-in (`POST /auth/login`).

use super::*;
use crate::api::auth::credential_race_tests::install;
use sakka_db::users::Role;

#[tokio::test]
async fn account_access_password_login_requires_a_fresh_request_after_enable() {
    use sakka_db::{
        grant_authority::GrantActor,
        users::{AccessUpdate, set_disabled_authorized},
    };

    let h = Harness::new().await;
    let username = "access-password";
    let id = h.user(username, Role::User).await;
    let login = || {
        request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body(username)),
        )
    };
    let (started, resume) = install("login-session", username);
    let pending = h.spawn(login());
    reached(started).await;
    assert_eq!(
        set_disabled_authorized(h.pool(), id, true, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    let disabled = h.send(login()).await;
    assert_eq!(disabled.status, StatusCode::UNAUTHORIZED);
    assert!(disabled.session_cookie.is_none());
    assert_eq!(
        set_disabled_authorized(h.pool(), id, false, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    resume.send(()).unwrap();
    let stale = joined(pending).await;
    assert_eq!(stale.status, StatusCode::UNAUTHORIZED);
    assert!(stale.session_cookie.is_none());
    assert_eq!(h.sessions_of(id).await, 0);
    let fresh = h.send(login()).await;
    assert_eq!(fresh.status, StatusCode::OK);
    assert!(fresh.session_cookie.is_some());
}

#[tokio::test]
pub(super) async fn password_session_refused_when_wan_deny_lands_after_policy_check() {
    let h = Harness::new().await;
    let id = h.user("pw-deny-race", Role::User).await;
    let (started, resume) = install("login-session", "pw-deny-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/login",
        WAN,
        None,
        Some(login_body("pw-deny-race")),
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
async fn password_session_refused_when_mfa_requirement_lands_after_policy_check() {
    let h = Harness::new().await;
    let id = h.user("pw-mfa-race", Role::User).await;
    let (started, resume) = install("login-session", "pw-mfa-race");
    let task = h.spawn(request(
        Method::POST,
        "/auth/login",
        WAN,
        None,
        Some(login_body("pw-mfa-race")),
    ));
    reached(started).await;
    h.set_network_policy(MFA_USER_WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
pub(super) async fn password_session_refused_when_address_block_lands_during_request() {
    let h = Harness::new().await;
    let id = h.user("pw-block-race", Role::User).await;
    let held = HeldRequest::new(
        Method::POST,
        "/auth/login",
        WAN,
        None,
        login_body("pw-block-race"),
    )
    .start(&h)
    .await;
    h.block_ip(WAN).await;
    let reply = held.finish().await;
    eprintln!("held login after block: {} {}", reply.status, reply.body);
    assert_eq!(
        reply.session_cookie, None,
        "the response set a session cookie"
    );
    assert_eq!(h.sessions_of(id).await, 0, "a session row was created");
}

#[tokio::test]
async fn password_login_refused_from_blocked_address() {
    let h = Harness::new().await;
    let id = h.user("pw-blocked", Role::User).await;
    h.block_ip(WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("pw-blocked")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn password_login_refused_from_denied_zone() {
    let h = Harness::new().await;
    let id = h.user("pw-denied-zone", Role::User).await;
    h.set_network_policy(DENY_USER_WAN).await;
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("pw-denied-zone")),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert_eq!(reply.session_cookie, None);
    assert_eq!(h.sessions_of(id).await, 0);
}

#[tokio::test]
async fn password_login_refuses_admin_without_mfa_outside_localhost() {
    let h = Harness::new().await;
    let id = h.user("pw-admin-nomfa", Role::Admin).await;
    for ip in [WAN, LAN] {
        let reply = h
            .send(request(
                Method::POST,
                "/auth/login",
                ip,
                None,
                Some(login_body("pw-admin-nomfa")),
            ))
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{ip}: {}", reply.body);
        assert_eq!(reply.session_cookie, None, "{ip}");
    }
    assert_eq!(h.sessions_of(id).await, 0);
}
