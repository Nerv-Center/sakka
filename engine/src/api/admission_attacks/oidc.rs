//! OIDC sign-in: the callback for a linked account, provisioning of a new
//! account, and the exchange that hands the browser its session cookie.

use super::*;
use crate::api::auth::credential_race_tests::install;
use axum::routing::{get, post};
use sakka_db::users::Role;
use std::time::Duration;

pub(super) const SUBJECT: &str = "provider-subject-1";

/// A harness with one OIDC provider whose token and UserInfo endpoints run on
/// a local listener. UserInfo answers with `SUBJECT` and `username`.
pub(super) async fn oidc_harness(username: &str) -> (Harness, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let username = username.to_owned();
    let provider = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/token",
                    // Reads the form: a connection that closes with unread
                    // data can lose the answer, most often on Windows.
                    post(|_form: axum::body::Bytes| async {
                        axum::Json(serde_json::json!({"access_token": "synthetic"}))
                    }),
                )
                .route(
                    "/userinfo",
                    get(move || {
                        let username = username.clone();
                        async move {
                            axum::Json(serde_json::json!({
                                "sub": SUBJECT,
                                "preferred_username": username,
                            }))
                        }
                    }),
                ),
        )
        .await
        .unwrap();
    });
    let h = Harness::with(|state| {
        state.oidc_providers = vec![crate::serve::OidcProviderMeta {
            name: "test".into(),
            display_name: "Test".into(),
            client_id: "client".into(),
            client_secret: zeroize::Zeroizing::new("secret".into()),
            auth_url: "https://provider.test/authorize".into(),
            token_url: format!("{base}/token"),
            userinfo_url: format!("{base}/userinfo"),
            scopes: vec!["openid".into()],
            issuer: None,
        }];
    })
    .await;
    (h, provider)
}

#[derive(Default)]
pub(super) struct Cookies(Vec<(String, String)>);

impl Cookies {
    fn receive(&mut self, reply: &Reply) {
        for raw in &reply.set_cookies {
            let (name, value) = raw.split(';').next().unwrap().split_once('=').unwrap();
            self.0.retain(|(existing, _)| existing != name);
            if !value.is_empty() {
                self.0.push((name.into(), value.into()));
            }
        }
    }

    pub(super) fn header(&self) -> String {
        self.0
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

fn with_cookies(mut request: Request<Body>, cookies: &Cookies) -> Request<Body> {
    request
        .headers_mut()
        .insert(header::COOKIE, cookies.header().parse().unwrap());
    request
}

/// Start the flow from `ip` and return the callback request a browser sends
/// back from the provider.
pub(super) async fn begin(
    h: &Harness,
    ip: &str,
    cookies: &mut Cookies,
) -> Result<Request<Body>, Reply> {
    let start = h
        .send(request(
            Method::GET,
            "/auth/oidc/start/test",
            ip,
            None,
            None,
        ))
        .await;
    let Some(location) = start.location.clone() else {
        return Err(start);
    };
    cookies.receive(&start);
    let url = url::Url::parse(&location).unwrap();
    let state = url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    Ok(with_cookies(
        request(
            Method::GET,
            &format!("/auth/oidc/callback?code=synthetic&state={state}"),
            ip,
            None,
            None,
        ),
        cookies,
    ))
}

/// Redeem the exchange code a callback redirect carries, from `ip`.
pub(super) async fn exchange(
    h: &Harness,
    callback: &Reply,
    ip: &str,
    cookies: &Cookies,
) -> Option<Reply> {
    let location = callback.location.as_deref()?;
    let code = location.strip_prefix("/_kanri/login?oidc_code=")?;
    Some(
        h.send(with_cookies(
            request(
                Method::POST,
                "/auth/oidc/exchange",
                ip,
                None,
                Some(serde_json::json!({"code": code})),
            ),
            cookies,
        ))
        .await,
    )
}

pub(super) async fn linked(h: &Harness, username: &str) -> i64 {
    let id = h.user(username, Role::User).await;
    sakka_db::oidc::link(h.pool(), id, "test", SUBJECT)
        .await
        .unwrap();
    id
}

async fn assert_no_new_account(h: &Harness, username: &str, callback: &Reply) {
    assert!(
        h.account(username).await.is_none(),
        "an account row was created; callback redirect: {:?}",
        callback.location
    );
    assert_eq!(
        sakka_db::oidc::find_by_subject(h.pool(), "test", SUBJECT)
            .await
            .unwrap(),
        None,
        "an identity link was created"
    );
}

/// Hold a callback at `flow` after its policy check, send `change` to
/// `PATCH /settings/instance`, and report whether the change committed while
/// the callback was held. Settings writes take the project write gate and
/// every GET request holds the read gate until it finishes, so the change is
/// expected to wait for the callback.
async fn change_during_callback(
    h: &Harness,
    callback: Request<Body>,
    flow: &'static str,
    username: &str,
    change: serde_json::Value,
) -> (bool, Reply, Reply) {
    let (started, resume) = install(flow, username);
    let task = h.spawn(callback);
    reached(started).await;
    let patch = h.spawn(request(
        Method::PATCH,
        "/settings/instance",
        LOCAL,
        Some(&h.operator_session),
        Some(change),
    ));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let committed_while_held = patch.is_finished();
    resume.send(()).unwrap();
    let callback = joined(task).await;
    let patch = joined(patch).await;
    eprintln!(
        "{flow}: change committed while held: {committed_while_held}; callback {:?}; change {}",
        callback.location, patch.status
    );
    (committed_while_held, callback, patch)
}

// ── Linked account: callback session ───────────────────────────────────────

#[tokio::test]
pub(super) async fn oidc_session_network_policy_change_waits_for_in_flight_callback() {
    let (h, provider) = oidc_harness("oidc-deny-race").await;
    let id = linked(&h, "oidc-deny-race").await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let (committed, _callback, patch) = change_during_callback(
        &h,
        callback,
        "oidc-session",
        "oidc-deny-race",
        serde_json::json!({"security.mac_config": DENY_USER_WAN}),
    )
    .await;
    assert!(
        !committed,
        "the WAN deny committed between the callback's check and its session insert"
    );
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.body);
    eprintln!("sessions after the callback: {}", h.sessions_of(id).await);
    provider.abort();
}

#[tokio::test]
pub(super) async fn oidc_session_refused_when_address_block_lands_during_callback() {
    let (h, provider) = oidc_harness("oidc-block-race").await;
    let id = linked(&h, "oidc-block-race").await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let (started, resume) = install("oidc-session", "oidc-block-race");
    let task = h.spawn(callback);
    reached(started).await;
    h.block_ip(WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    let from_blocked = exchange(&h, &reply, WAN, &cookies).await;
    let from_elsewhere = exchange(&h, &reply, "198.51.100.20", &cookies).await;
    eprintln!(
        "callback after block: {:?}; exchange from blocked address: {:?}; exchange from another address: {:?}",
        reply.location,
        from_blocked
            .as_ref()
            .map(|r| (r.status, r.session_cookie.is_some())),
        from_elsewhere
            .as_ref()
            .map(|r| (r.status, r.session_cookie.is_some())),
    );
    assert_eq!(h.sessions_of(id).await, 0, "a session row was created");
    provider.abort();
}

#[tokio::test]
async fn oidc_sign_in_refused_from_blocked_address() {
    let (h, provider) = oidc_harness("oidc-blocked").await;
    let id = linked(&h, "oidc-blocked").await;
    h.block_ip(WAN).await;
    let mut cookies = Cookies::default();
    let start = begin(&h, WAN, &mut cookies).await;
    let start = start.expect_err("a blocked address started an OIDC sign-in");
    assert_eq!(start.status, StatusCode::FORBIDDEN, "{}", start.body);
    assert_eq!(h.sessions_of(id).await, 0);
    provider.abort();
}

#[tokio::test]
async fn oidc_session_refused_from_denied_zone() {
    let (h, provider) = oidc_harness("oidc-denied-zone").await;
    let id = linked(&h, "oidc-denied-zone").await;
    h.set_network_policy(DENY_USER_WAN).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let reply = h.send(callback).await;
    assert_eq!(
        reply.location.as_deref(),
        Some("/_kanri/login?oidc_error=zone_denied")
    );
    assert_eq!(h.sessions_of(id).await, 0);
    provider.abort();
}

#[tokio::test]
async fn oidc_session_refused_for_admin_without_mfa_outside_localhost() {
    let (h, provider) = oidc_harness("oidc-admin").await;
    let id = h.user("oidc-admin", Role::Admin).await;
    sakka_db::oidc::link(h.pool(), id, "test", SUBJECT)
        .await
        .unwrap();
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let reply = h.send(callback).await;
    assert_eq!(
        reply.location.as_deref(),
        Some("/_kanri/login?oidc_error=mfa_not_set_up")
    );
    assert_eq!(h.sessions_of(id).await, 0);
    provider.abort();
}

/// A failed lookup says nothing about the account, so the sign-in page must
/// not tell its owner to set up two-factor authentication.
#[tokio::test]
async fn oidc_authenticator_lookup_failure_is_a_server_error() {
    let (h, provider) = oidc_harness("oidc-lookup").await;
    let id = h.user("oidc-lookup", Role::Admin).await;
    sakka_db::oidc::link(h.pool(), id, "test", SUBJECT)
        .await
        .unwrap();
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    sqlx::query("ALTER TABLE user_totp RENAME TO user_totp_unavailable")
        .execute(h.pool())
        .await
        .unwrap();
    let reply = h.send(callback).await;
    assert_eq!(
        reply.location.as_deref(),
        Some("/_kanri/login?oidc_error=server_error")
    );
    assert_eq!(h.sessions_of(id).await, 0);
    provider.abort();
}

/// The callback admits the session; the policy then denies the zone before
/// the browser redeems its exchange code.
#[tokio::test]
async fn oidc_exchange_sets_no_cookie_after_zone_denied_since_callback() {
    let (h, provider) = oidc_harness("oidc-exchange-deny").await;
    linked(&h, "oidc-exchange-deny").await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let reply = h.send(callback).await;
    assert!(
        reply
            .location
            .as_deref()
            .is_some_and(|location| location.starts_with("/_kanri/login?oidc_code=")),
        "{:?}",
        reply.location
    );
    h.set_network_policy(DENY_USER_WAN).await;
    let redeemed = exchange(&h, &reply, WAN, &cookies).await.unwrap();
    eprintln!(
        "exchange after zone deny: {} cookie set: {}",
        redeemed.status,
        redeemed.session_cookie.is_some()
    );
    assert_eq!(
        redeemed.session_cookie, None,
        "the exchange set a session cookie"
    );
    provider.abort();
}

// ── New account: provisioning ──────────────────────────────────────────────

async fn open(h: &Harness) {
    sakka_db::settings::set(h.pool(), sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
}

#[tokio::test]
async fn oidc_provisioning_registration_close_waits_for_in_flight_callback() {
    let (h, provider) = oidc_harness("oidc-new-close").await;
    open(&h).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let (committed, _callback, patch) = change_during_callback(
        &h,
        callback,
        "oidc-provision",
        "oidc-new-close",
        serde_json::json!({"registration_open": false}),
    )
    .await;
    assert!(
        !committed,
        "registration closed between the callback's check and its account insert"
    );
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.body);
    provider.abort();
}

#[tokio::test]
async fn oidc_provisioning_network_policy_change_waits_for_in_flight_callback() {
    let (h, provider) = oidc_harness("oidc-new-deny").await;
    open(&h).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let (committed, _callback, patch) = change_during_callback(
        &h,
        callback,
        "oidc-provision",
        "oidc-new-deny",
        serde_json::json!({"security.mac_config": DENY_USER_WAN}),
    )
    .await;
    assert!(
        !committed,
        "the WAN deny committed between the callback's check and its account insert"
    );
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.body);
    provider.abort();
}

#[tokio::test]
async fn oidc_provisioning_refused_when_address_block_lands_during_callback() {
    let (h, provider) = oidc_harness("oidc-new-block").await;
    open(&h).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let (started, resume) = install("oidc-provision", "oidc-new-block");
    let task = h.spawn(callback);
    reached(started).await;
    h.block_ip(WAN).await;
    resume.send(()).unwrap();
    let reply = joined(task).await;
    eprintln!("provisioning callback after block: {:?}", reply.location);
    assert_no_new_account(&h, "oidc-new-block", &reply).await;
    provider.abort();
}

#[tokio::test]
async fn oidc_provisioning_refused_while_registration_closed() {
    let (h, provider) = oidc_harness("oidc-new-closed").await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let reply = h.send(callback).await;
    assert_eq!(
        reply.location.as_deref(),
        Some("/_kanri/login?oidc_error=registration_closed")
    );
    assert_no_new_account(&h, "oidc-new-closed", &reply).await;
    provider.abort();
}

#[tokio::test]
async fn oidc_provisioning_refused_from_denied_zone() {
    let (h, provider) = oidc_harness("oidc-new-zone").await;
    open(&h).await;
    h.set_network_policy(DENY_USER_WAN).await;
    let mut cookies = Cookies::default();
    let callback = begin(&h, WAN, &mut cookies).await.unwrap();
    let reply = h.send(callback).await;
    assert_eq!(
        reply.location.as_deref(),
        Some("/_kanri/login?oidc_error=zone_denied")
    );
    assert_no_new_account(&h, "oidc-new-zone", &reply).await;
    provider.abort();
}
