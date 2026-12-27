//! Requests that a reverse proxy on the server passed on.
//!
//! They arrive from localhost, but their client can be anywhere, so nothing
//! that Sakka allows on localhost only may apply to them.

use super::forwarded_client::behind;
use super::lan_credentials::{mint_token, sign_in};
use super::*;
use axum::http::{HeaderName, HeaderValue};
use sakka_db::users::Role;

/// Headers a proxy adds to a request. Each marks the request on its own.
const PROXY_HEADERS: [(&str, &str); 8] = [
    ("x-forwarded-for", WAN),
    ("x-forwarded-for", LOCAL),
    ("x-forwarded-for", "unknown"),
    ("x-forwarded-proto", "https"),
    ("x-forwarded-host", "site.example"),
    ("forwarded", "for=127.0.0.1"),
    ("x-real-ip", LOCAL),
    ("cf-connecting-ip", LOCAL),
];
/// A server that does not know about its proxy, and one that trusts it.
const TRUSTED: [&[&str]; 2] = [&[], &[LOCAL]];
/// Every address, so only a request exempt from the firewall gets past it.
const EVERY_ADDRESS: [&str; 2] = ["0.0.0.0/0", "::/0"];

/// `request` with a header the proxy added.
fn proxied(mut request: Request<Body>, header: (&'static str, &'static str)) -> Request<Body> {
    request.headers_mut().insert(
        HeaderName::from_static(header.0),
        HeaderValue::from_static(header.1),
    );
    request
}

fn login(username: &str, ip: &str) -> Request<Body> {
    request(
        Method::POST,
        "/auth/login",
        ip,
        None,
        Some(login_body(username)),
    )
}

#[tokio::test]
async fn an_admin_without_a_second_factor_cannot_sign_in_through_a_proxy() {
    let mut wrong = Vec::new();
    for trusted in TRUSTED {
        let h = behind(trusted).await;
        let id = h.user("proxied-admin", Role::Admin).await;
        for header in PROXY_HEADERS {
            let reply = h.send(proxied(login("proxied-admin", LOCAL), header)).await;
            if reply.status != StatusCode::FORBIDDEN {
                wrong.push(format!("{header:?}, trusted {trusted:?}: {}", reply.status));
            }
        }
        let sessions = h.sessions_of(id).await;
        if sessions != 0 {
            wrong.push(format!("trusted {trusted:?}: {sessions} sessions"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The refusal names the command that sets up a second factor on the server.
/// With it, the same administrator signs in through the proxy.
#[tokio::test]
async fn an_admin_signs_in_through_a_proxy_after_setting_up_totp_on_the_server() {
    let h = behind(&[LOCAL]).await;
    let id = h.user("enrolling-admin", Role::Admin).await;
    let from_wan = |request| proxied(request, ("x-forwarded-for", WAN));
    let reply = h.send(from_wan(login("enrolling-admin", LOCAL))).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    assert!(
        reply.body.contains("sakka setup totp enrolling-admin"),
        "{}",
        reply.body
    );

    let mut secret = String::new();
    let saved = crate::commands::enroll_account(
        h.pool(),
        &h.state.project_dir,
        "enrolling-admin",
        || panic!("there is no authenticator to replace"),
        |authenticator| {
            secret.clone_from(&authenticator.secret);
            Ok(totp_code(&secret))
        },
    )
    .await
    .unwrap();
    assert!(saved);

    sign_in_from_wan(&h, "enrolling-admin", &secret).await;
    assert_eq!(h.sessions_of(id).await, 1);
}

/// Sign in through the proxy with password and code and return the session.
async fn sign_in_from_wan(h: &Harness, username: &str, secret: &str) -> String {
    let from_wan = |request| proxied(request, ("x-forwarded-for", WAN));
    let reply = h.send(from_wan(login(username, LOCAL))).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    let verify = request(
        Method::POST,
        "/auth/totp/verify",
        LOCAL,
        None,
        Some(serde_json::json!({
            "mfa_token": reply.json()["mfa_token"],
            "code": totp_code(secret),
        })),
    );
    let reply = h.send(from_wan(verify)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.session_cookie.expect("sign-in set a session cookie")
}

/// An API token made after a sign-in with a second factor works through the
/// proxy. The instance token and an older API token work on localhost only.
#[tokio::test]
async fn an_admin_token_made_with_a_second_factor_works_through_a_proxy() {
    let h = behind(&[LOCAL]).await;
    let id = h.user("token-admin", Role::Admin).await;
    let session = sign_in(&h, "token-admin", LOCAL).await;
    let old = mint_token(&h, &session, LOCAL).await;
    sakka_db::totp::set_secret(h.pool(), id, TOTP_SECRET)
        .await
        .unwrap();
    let session = sign_in_from_wan(&h, "token-admin", TOTP_SECRET).await;
    let from_wan = |request| proxied(request, ("x-forwarded-for", WAN));
    let mint = request(
        Method::POST,
        "/auth/tokens",
        LOCAL,
        Some(&session),
        Some(serde_json::json!({"name": "proxied"})),
    );
    let reply = h.send(from_wan(mint)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let new = reply.json()["token"].as_str().unwrap().to_owned();

    for (name, token, through_the_proxy) in [
        ("new token", new.as_str(), StatusCode::OK),
        ("old token", old.as_str(), StatusCode::UNAUTHORIZED),
        ("instance token", GLOBAL_TOKEN, StatusCode::UNAUTHORIZED),
    ] {
        let users = || bearer_request(Method::GET, "/admin/users", LOCAL, token);
        let reply = h.send(from_wan(users())).await;
        assert_eq!(reply.status, through_the_proxy, "{name}: {}", reply.body);
        let reply = h.send(users()).await;
        assert_eq!(reply.status, StatusCode::OK, "{name}: {}", reply.body);
    }
}

/// A proxy at another address that is not in `trusted_proxies` yet: the
/// sign-in's audit entry holds the address to add.
#[tokio::test]
async fn the_audit_log_names_a_proxy_that_is_not_trusted() {
    let h = Harness::new().await;
    let id = h.user("audited-user", Role::User).await;
    let reply = h
        .send(proxied(
            login("audited-user", "10.88.0.1"),
            ("x-forwarded-for", WAN),
        ))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let addresses: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT ip_addr FROM audit_log WHERE user_id = $1 AND action = 'user.login'",
    )
    .bind(id)
    .fetch_all(h.pool())
    .await
    .unwrap();
    assert_eq!(addresses, [Some("10.88.0.1".to_owned())]);
}

/// The instance token and the credentials an administrator got on localhost
/// carry no second factor.
#[tokio::test]
async fn admin_credentials_without_a_second_factor_are_refused_through_a_proxy() {
    let mut wrong = Vec::new();
    for trusted in TRUSTED {
        let h = behind(trusted).await;
        h.user("local-admin", Role::Admin).await;
        let session = sign_in(&h, "local-admin", LOCAL).await;
        let token = mint_token(&h, &session, LOCAL).await;
        for header in PROXY_HEADERS {
            for (credential, request) in [
                (
                    "instance token",
                    bearer_request(Method::GET, "/admin/users", LOCAL, GLOBAL_TOKEN),
                ),
                (
                    "personal token",
                    bearer_request(Method::GET, "/admin/users", LOCAL, &token),
                ),
                (
                    "session",
                    request(Method::GET, "/admin/users", LOCAL, Some(&session), None),
                ),
            ] {
                let reply = h.send(proxied(request, header)).await;
                if reply.status != StatusCode::UNAUTHORIZED
                    || !reply.body.contains("MFA is required")
                {
                    wrong.push(format!(
                        "{credential}, {header:?}, trusted {trusted:?}: {}",
                        reply.status
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn the_firewall_applies_through_a_proxy() {
    let mut wrong = Vec::new();
    for trusted in TRUSTED {
        let h = behind(trusted).await;
        for range in EVERY_ADDRESS {
            h.block_ip(range).await;
        }
        for header in PROXY_HEADERS {
            let health = request(Method::GET, "/health", LOCAL, None, None);
            let reply = h.send(proxied(health, header)).await;
            if reply.status != StatusCode::FORBIDDEN {
                wrong.push(format!("{header:?}, trusted {trusted:?}: {}", reply.status));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The policy for the internet decides sign-in and registration.
#[tokio::test]
async fn the_internet_policy_applies_through_a_proxy() {
    let mut wrong = Vec::new();
    for trusted in TRUSTED {
        let h = behind(trusted).await;
        h.user("proxied-user", Role::User).await;
        h.set_registration(true).await;
        h.set_network_policy(DENY_USER_WAN).await;
        for header in PROXY_HEADERS {
            let register = request(
                Method::POST,
                "/auth/register",
                LOCAL,
                None,
                Some(login_body("proxied-signup")),
            );
            for (route, request) in [
                ("sign-in", login("proxied-user", LOCAL)),
                ("registration", register),
            ] {
                let reply = h.send(proxied(request, header)).await;
                if reply.status != StatusCode::FORBIDDEN {
                    wrong.push(format!(
                        "{route}, {header:?}, trusted {trusted:?}: {}",
                        reply.status
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// In development mode the first administrator needs no setup token on
/// localhost.
#[tokio::test]
async fn first_admin_setup_needs_the_setup_token_through_a_proxy() {
    let h = Harness::without_accounts("[server]\ndev_mode = true\n").await;
    let status = || request(Method::GET, "/auth/bootstrap", LOCAL, None, None);
    let mut wrong = Vec::new();
    for header in PROXY_HEADERS {
        let reply = h.send(proxied(status(), header)).await;
        if reply.json()["needs_setup"] != false {
            wrong.push(format!("status, {header:?}: {}", reply.body));
        }
        let register = request(
            Method::POST,
            "/auth/register",
            LOCAL,
            None,
            Some(login_body("proxied-first")),
        );
        let reply = h.send(proxied(register, header)).await;
        if reply.status != StatusCode::FORBIDDEN {
            wrong.push(format!("registration, {header:?}: {}", reply.status));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let reply = h.send(status()).await;
    assert_eq!(reply.json()["needs_setup"], true, "{}", reply.body);
}

/// Without an instance token, a development server treats every local
/// request as the administrator's.
#[tokio::test]
async fn a_server_without_a_token_signs_nobody_in_through_a_proxy() {
    let h = Harness::with(|state| {
        state.api_token_hash = None;
        state.dev_mode = true;
    })
    .await;
    let users = || request(Method::GET, "/admin/users", LOCAL, None, None);
    let settings = || request(Method::GET, "/settings", LOCAL, None, None);
    let mut wrong = Vec::new();
    for header in PROXY_HEADERS {
        let reply = h.send(proxied(users(), header)).await;
        if reply.status != StatusCode::UNAUTHORIZED {
            wrong.push(format!("users, {header:?}: {}", reply.status));
        }
        let reply = h.send(proxied(settings(), header)).await;
        if reply.status != StatusCode::OK || reply.json().get("project_root_uri").is_some() {
            wrong.push(format!("settings, {header:?}: {}", reply.body));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let reply = h.send(users()).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let reply = h.send(settings()).await;
    assert!(reply.json().get("project_root_uri").is_some());
}

/// An account still uses such a server through a proxy with its own token.
#[tokio::test]
async fn a_personal_token_works_through_a_proxy_on_a_server_without_a_token() {
    let h = Harness::with(|state| {
        state.api_token_hash = None;
        state.dev_mode = true;
    })
    .await;
    h.user("token-user", Role::User).await;
    let session = sign_in(&h, "token-user", LOCAL).await;
    let token = mint_token(&h, &session, LOCAL).await;
    let me = bearer_request(Method::GET, "/auth/me", LOCAL, &token);
    let reply = h.send(proxied(me, ("x-forwarded-for", WAN))).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(reply.body.contains("token-user"), "{}", reply.body);
}

#[tokio::test]
async fn a_direct_request_from_localhost_stays_local() {
    for trusted in TRUSTED {
        let h = behind(trusted).await;
        h.user("direct-admin", Role::Admin).await;
        for range in EVERY_ADDRESS {
            h.block_ip(range).await;
        }
        for ip in [LOCAL, "[::1]"] {
            let reply = h.send(login("direct-admin", ip)).await;
            assert_eq!(reply.status, StatusCode::OK, "{ip}: {}", reply.body);
            let users = bearer_request(Method::GET, "/admin/users", ip, GLOBAL_TOKEN);
            let reply = h.send(users).await;
            assert_eq!(reply.status, StatusCode::OK, "{ip}: {}", reply.body);
        }
    }
}
