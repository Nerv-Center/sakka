//! A fake OIDC provider on a local listener, and the browser side of a
//! sign-in flow through the harness router.
//!
//! The provider checks PKCE like a real one: an authorization code names
//! the nonce and the code challenge it was issued for, and the token
//! endpoint answers `invalid_grant` unless the `code_verifier` hashes to
//! that challenge. Its ID token and UserInfo answer can each break one rule
//! on purpose; a test chooses which with [`Provider::answer_with`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use sha2::{Digest, Sha256};

use super::base64url;
use crate::api::admission_attacks::{Harness, Reply, WAN, request};

/// The provider's issuer, as the harness configures it.
pub(super) const ISSUER: &str = "https://provider.test";
/// The client id the harness registers with the provider.
pub(super) const CLIENT_ID: &str = "client";
/// The subject of the provider account linked to the local user `alice`.
pub(super) const SUBJECT: &str = "alice-sub";

/// The one rule the provider's answer breaks, if any.
#[derive(Debug, Clone, Copy)]
pub(super) enum Broken {
    Nothing,
    /// The ID token carries a nonce the flow did not send.
    Nonce,
    /// The ID token names another issuer.
    Issuer,
    /// The ID token is for another client.
    Audience,
    /// The ID token expired an hour ago.
    Expiry,
    /// The ID token names another subject than UserInfo, which names the
    /// linked one.
    UserInfoSubject,
}

/// The provider serving until this value is dropped.
pub(super) struct Provider {
    pub(super) url: String,
    broken: Arc<Mutex<Broken>>,
    task: tokio::task::JoinHandle<()>,
}

impl Provider {
    /// Break `broken` in every answer from now on.
    pub(super) fn answer_with(&self, broken: Broken) {
        *self.broken.lock().unwrap() = broken;
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn s256(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

/// A provider that answers by the rules until told otherwise.
pub(super) async fn provider() -> Provider {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let broken = Arc::new(Mutex::new(Broken::Nothing));
    let token_broken = broken.clone();
    let app = Router::new()
        .route(
            "/token",
            post(move |body: axum::body::Bytes| async move {
                let broken = *token_broken.lock().unwrap();
                let fields: HashMap<String, String> =
                    url::form_urlencoded::parse(&body).into_owned().collect();
                let Some((nonce, challenge)) =
                    fields.get("code").and_then(|code| code.split_once('.'))
                else {
                    return Json(serde_json::json!({"error": "invalid_grant"}));
                };
                let verified = fields
                    .get("code_verifier")
                    .is_some_and(|verifier| s256(verifier) == challenge);
                if !verified {
                    return Json(serde_json::json!({"error": "invalid_grant"}));
                }
                let now = sakka_content::dates::now_seconds();
                let issuer = match broken {
                    Broken::Issuer => "https://other-provider.test",
                    _ => ISSUER,
                };
                let audience = match broken {
                    Broken::Audience => "other-client",
                    _ => CLIENT_ID,
                };
                let nonce = match broken {
                    Broken::Nonce => "not-the-flow-nonce",
                    _ => nonce,
                };
                let expiry = match broken {
                    Broken::Expiry => now - 3600,
                    _ => now + 3600,
                };
                let subject = match broken {
                    Broken::UserInfoSubject => "mallory-sub",
                    _ => SUBJECT,
                };
                let claims = serde_json::json!({
                    "iss": issuer,
                    "sub": subject,
                    "aud": audience,
                    "nonce": nonce,
                    "exp": expiry,
                });
                let id_token =
                    format!("e30.{}.signature", base64url(claims.to_string().as_bytes()));
                Json(serde_json::json!({"access_token": SUBJECT, "id_token": id_token}))
            }),
        )
        .route(
            "/userinfo",
            get(|| async {
                Json(serde_json::json!({"sub": SUBJECT, "preferred_username": "alice"}))
            }),
        );
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Provider { url, broken, task }
}

/// A harness whose single OIDC provider `test` is `provider`, with the
/// local user `alice` linked to the provider account [`SUBJECT`]. Returns
/// the harness and alice's id.
pub(super) async fn harness_for(provider: &Provider) -> (Harness, i64) {
    let token_url = format!("{}/token", provider.url);
    let userinfo_url = format!("{}/userinfo", provider.url);
    let h = Harness::with(move |state| {
        state.oidc_providers = vec![crate::serve::OidcProviderMeta {
            name: "test".into(),
            display_name: "Test".into(),
            client_id: CLIENT_ID.into(),
            client_secret: zeroize::Zeroizing::new("secret".into()),
            auth_url: format!("{ISSUER}/authorize"),
            token_url,
            userinfo_url,
            scopes: vec!["openid".into()],
            issuer: Some(ISSUER.into()),
        }];
    })
    .await;
    let alice = h.user("alice", sakka_db::users::Role::User).await;
    sakka_db::oidc::link(h.pool(), alice, "test", SUBJECT)
        .await
        .unwrap();
    (h, alice)
}

/// One started flow, as the browser holds it.
pub(super) struct Flow {
    pub(super) state: String,
    pub(super) nonce: String,
    pub(super) challenge: String,
    /// The `Cookie` header value the browser sends back.
    pub(super) cookies: String,
}

impl Flow {
    /// The authorization code the provider issues for this flow.
    pub(super) fn code(&self) -> String {
        format!("{}.{}", self.nonce, self.challenge)
    }
}

/// Start a sign-in with provider `test` from the WAN.
pub(super) async fn start(h: &Harness) -> Flow {
    let reply = h
        .send(request(
            Method::GET,
            "/auth/oidc/start/test",
            WAN,
            None,
            None,
        ))
        .await;
    let location = reply
        .location
        .as_deref()
        .unwrap_or_else(|| panic!("start did not redirect: {} {}", reply.status, reply.body));
    let location = url::Url::parse(location)
        .unwrap_or_else(|_| panic!("start redirected to {location}, not to the provider"));
    let query = |name: &str| {
        location
            .query_pairs()
            .find(|(key, _)| key == name)
            .unwrap_or_else(|| panic!("no {name} in {location}"))
            .1
            .into_owned()
    };
    assert_eq!(query("code_challenge_method"), "S256");
    let cookies = reply
        .set_cookies
        .iter()
        .filter_map(|cookie| cookie.split(';').next())
        .collect::<Vec<_>>()
        .join("; ");
    Flow {
        state: query("state"),
        nonce: query("nonce"),
        challenge: query("code_challenge"),
        cookies,
    }
}

/// The provider's redirect back for `flow` with `code`, sent by the
/// browser that started `flow`.
pub(super) async fn callback(h: &Harness, flow: &Flow, code: &str) -> Reply {
    let code = url::form_urlencoded::byte_serialize(code.as_bytes()).collect::<String>();
    let mut redirect = request(
        Method::GET,
        &format!("/auth/oidc/callback?code={code}&state={}", flow.state),
        WAN,
        None,
        None,
    );
    redirect
        .headers_mut()
        .insert(header::COOKIE, flow.cookies.parse().unwrap());
    let reply = h.send(redirect).await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER, "{}", reply.body);
    reply
}

/// Where a callback sends the browser.
pub(super) fn landing(reply: &Reply) -> &str {
    reply.location.as_deref().unwrap_or("")
}
