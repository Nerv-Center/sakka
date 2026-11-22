//! Credentials admitted on localhost or the LAN, then presented from the WAN
//! where the policy refuses that admin a sign-in.

use super::*;
use sakka_db::users::Role;

/// Sign in through the real endpoints from `ip` and return the session cookie.
/// Completes the TOTP step when the password step asks for it.
pub(super) async fn sign_in(h: &Harness, username: &str, ip: &str) -> String {
    let reply = h
        .send(request(
            Method::POST,
            "/auth/login",
            ip,
            None,
            Some(login_body(username)),
        ))
        .await;
    let reply = if reply.status == StatusCode::ACCEPTED {
        let mfa = reply.json()["mfa_token"].as_str().unwrap().to_owned();
        h.send(request(
            Method::POST,
            "/auth/totp/verify",
            ip,
            None,
            Some(serde_json::json!({"mfa_token": mfa, "code": totp_code(TOTP_SECRET)})),
        ))
        .await
    } else {
        reply
    };
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "sign-in from {ip}: {}",
        reply.body
    );
    reply.session_cookie.expect("sign-in set a session cookie")
}

async fn mint_token(h: &Harness, session: &str, ip: &str) -> String {
    let reply = h
        .send(request(
            Method::POST,
            "/auth/tokens",
            ip,
            Some(session),
            Some(serde_json::json!({"name": "laptop"})),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.json()["token"].as_str().unwrap().to_owned()
}

async fn admin_route_from(
    h: &Harness,
    ip: &str,
    session: &str,
    token: &str,
) -> (StatusCode, StatusCode) {
    let by_cookie = h
        .send(request(
            Method::GET,
            "/admin/users",
            ip,
            Some(session),
            None,
        ))
        .await;
    let by_token = h
        .send(bearer_request(Method::GET, "/admin/users", ip, token))
        .await;
    eprintln!(
        "GET /admin/users from {ip}: cookie {} {}; token {} {}",
        by_cookie.status,
        &by_cookie.body[..by_cookie.body.len().min(120)],
        by_token.status,
        &by_token.body[..by_token.body.len().min(120)]
    );
    (by_cookie.status, by_token.status)
}

/// An admin without TOTP signs in on localhost, where the admin MFA floor
/// does not apply, mints a personal token, then uses both credentials from
/// the WAN, where that admin cannot sign in at all without MFA.
#[tokio::test]
#[ignore = "a localhost admin session and token work from the WAN without MFA"]
async fn localhost_admin_credentials_refused_from_wan_without_mfa() {
    let h = Harness::new().await;
    let id = h.user("local-admin", Role::Admin).await;
    let session = sign_in(&h, "local-admin", LOCAL).await;
    let token = mint_token(&h, &session, LOCAL).await;
    let wan_login = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("local-admin")),
        ))
        .await;
    assert_eq!(
        wan_login.status,
        StatusCode::FORBIDDEN,
        "{}",
        wan_login.body
    );

    let (cookie, bearer) = admin_route_from(&h, WAN, &session, &token).await;
    assert!(h.sessions_of(id).await >= 1);
    assert!(
        !cookie.is_success() && !bearer.is_success(),
        "admin route from WAN without MFA: cookie {cookie}, token {bearer}"
    );
}

/// The same localhost credentials presented from the LAN, where the
/// administrator MFA floor also applies.
#[tokio::test]
#[ignore = "a localhost admin session and token work from the LAN without MFA"]
async fn localhost_admin_credentials_refused_from_lan_without_mfa() {
    let h = Harness::new().await;
    h.user("local-lan-admin", Role::Admin).await;
    let session = sign_in(&h, "local-lan-admin", LOCAL).await;
    let token = mint_token(&h, &session, LOCAL).await;
    let (cookie, bearer) = admin_route_from(&h, LAN, &session, &token).await;
    assert!(
        !cookie.is_success() && !bearer.is_success(),
        "admin route from LAN without MFA: cookie {cookie}, token {bearer}"
    );
}

/// An admin with TOTP signs in on the LAN (password and TOTP), mints a
/// personal token, then the policy denies admins on the WAN. Both credentials
/// are then used from the WAN.
#[tokio::test]
#[ignore = "a LAN admin session and token work from a WAN the policy denies"]
async fn lan_admin_credentials_refused_from_wan_after_wan_deny() {
    let h = Harness::new().await;
    let id = h.user("lan-admin", Role::Admin).await;
    sakka_db::totp::set_secret(h.pool(), id, TOTP_SECRET)
        .await
        .unwrap();
    let session = sign_in(&h, "lan-admin", LAN).await;
    let token = mint_token(&h, &session, LAN).await;
    h.set_network_policy(DENY_ADMIN_WAN).await;
    let wan_login = h
        .send(request(
            Method::POST,
            "/auth/login",
            WAN,
            None,
            Some(login_body("lan-admin")),
        ))
        .await;
    assert_eq!(
        wan_login.status,
        StatusCode::FORBIDDEN,
        "{}",
        wan_login.body
    );

    let (cookie, bearer) = admin_route_from(&h, WAN, &session, &token).await;
    assert!(
        !cookie.is_success() && !bearer.is_success(),
        "admin route from denied WAN: cookie {cookie}, token {bearer}"
    );
}

/// Public routes resolve an optional signed-in user for private content. A
/// localhost admin session without MFA, presented from the WAN, must not
/// count as that user there either.
#[tokio::test]
#[ignore = "a localhost admin session lists a private space from the WAN without MFA"]
async fn localhost_admin_session_lists_no_private_space_from_wan_without_mfa() {
    let h = Harness::new().await;
    crate::api::rbac_http_test::seed_space(h.pool(), &h.state.project_dir, "hidden", "private")
        .await;
    let id = h.user("optional-admin", Role::Admin).await;
    sakka_db::permissions::set(h.pool(), id, "hidden", "author")
        .await
        .unwrap();
    let session = sign_in(&h, "optional-admin", LOCAL).await;
    let local = h
        .send(request(Method::GET, "/spaces", LOCAL, Some(&session), None))
        .await;
    assert!(local.body.contains("\"hidden\""), "{}", local.body);
    let wan = h
        .send(request(Method::GET, "/spaces", WAN, Some(&session), None))
        .await;
    eprintln!("GET /spaces from {WAN}: {} {}", wan.status, wan.body);
    assert!(!wan.body.contains("\"hidden\""), "{}", wan.body);
}
