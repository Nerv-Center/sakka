//! What a development server allows without a credential.
//!
//! A server without an instance token gives administrator rights to local
//! requests, and one without accounts lets a local request create the first
//! administrator. The name of another website can resolve to this machine, so
//! a request counts as local only under one of the machine's own names.

use super::*;

const OWN_NAMES: [&str; 5] = [
    "localhost:4444",
    "LOCALHOST",
    "site.localhost:4444",
    "127.0.0.1:4444",
    "[::1]:4444",
];
const OTHER_NAMES: [&str; 5] = [
    "other-site.example:4444",
    "localhost.example",
    "192.168.1.10:4444",
    "[2001:db8::1]:4444",
    "not a name",
];

/// `request` as a browser sends it to `host`.
fn sent_to(mut request: Request<Body>, host: &'static str) -> Request<Body> {
    request
        .headers_mut()
        .insert(header::HOST, axum::http::HeaderValue::from_static(host));
    request
}

#[tokio::test]
async fn a_server_without_a_token_is_open_under_its_own_names_only() {
    let h = Harness::with(|state| {
        state.api_token_hash = None;
        state.dev_mode = true;
    })
    .await;
    let users = || request(Method::GET, "/admin/users", LOCAL, None, None);
    let settings = || request(Method::GET, "/settings", LOCAL, None, None);
    let mut wrong = Vec::new();
    for (hosts, status) in [
        (OWN_NAMES, StatusCode::OK),
        (OTHER_NAMES, StatusCode::UNAUTHORIZED),
    ] {
        for host in hosts {
            let reply = h.send(sent_to(users(), host)).await;
            if reply.status != status {
                wrong.push(format!("users, {host}: {}", reply.status));
            }
            let reply = h.send(sent_to(settings(), host)).await;
            let shows_project = reply.json().get("project_root_uri").is_some();
            if reply.status != StatusCode::OK || shows_project != (status == StatusCode::OK) {
                wrong.push(format!("settings, {host}: {}", reply.body));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn first_admin_setup_needs_the_setup_token_under_another_name() {
    let h = Harness::without_accounts("[server]\ndev_mode = true\n").await;
    let status = || request(Method::GET, "/auth/bootstrap", LOCAL, None, None);
    let mut wrong = Vec::new();
    for host in OTHER_NAMES {
        let reply = h.send(sent_to(status(), host)).await;
        if reply.json()["needs_setup"] != false {
            wrong.push(format!("status, {host}: {}", reply.body));
        }
        let register = request(
            Method::POST,
            "/auth/register",
            LOCAL,
            None,
            Some(serde_json::json!({ "username": "first-admin", "password": PASSWORD })),
        );
        let reply = h.send(sent_to(register, host)).await;
        if reply.status != StatusCode::FORBIDDEN {
            wrong.push(format!("registration, {host}: {}", reply.status));
        }
    }
    for host in OWN_NAMES {
        let reply = h.send(sent_to(status(), host)).await;
        if reply.json()["needs_setup"] != true {
            wrong.push(format!("status, {host}: {}", reply.body));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
