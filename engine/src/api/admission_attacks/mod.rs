//! Attacks on session, account and credential admission through the full router.
//!
//! Every attack request goes through `crate::api::router` wrapped in the global
//! network boundary, with the client address set by `ConnectInfo`. Policy
//! changes made during an attack go through their real HTTP endpoints as a
//! signed-in operator on localhost. Setup and assertions read and write the
//! database directly. Each test asserts the safe outcome, so a test that fails
//! is an attack that worked.

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use std::sync::Arc;
use tower::ServiceExt;

mod audit_rows;
mod coverage;
mod credential_zones;
mod development_server;
mod forwarded_client;
mod inviter_authority;
mod lan_credentials;
mod lookup_failure;
mod mfa_binding;
mod oidc;
mod origin_check;
mod passkey;
mod passkey_signer;
mod password;
mod registration;
mod sign_in_rows;
mod through_a_proxy;
mod tokens;
mod totp;

/// A public address outside every private range.
pub(super) const WAN: &str = "203.0.113.80";
/// A private-range address.
pub(super) const LAN: &str = "192.168.1.80";
/// The loopback address the operator uses for policy changes.
pub(super) const LOCAL: &str = "127.0.0.1";

/// A WAN deny for the `user` role.
pub(super) const DENY_USER_WAN: &str = r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#;
/// A WAN deny for the `admin` role.
pub(super) const DENY_ADMIN_WAN: &str =
    r#"{"roles":{"admin":{"wan":{"allowed":false}}},"users":{}}"#;
/// MFA required for the `user` role on the WAN.
pub(super) const MFA_USER_WAN: &str =
    r#"{"roles":{"user":{"wan":{"allowed":true,"mfa":"required"}}},"users":{}}"#;

/// The instance-wide API token configured for every harness.
pub(super) const GLOBAL_TOKEN: &str = "synthetic-global-token";

pub(super) const PASSWORD: &str = "Synthetic-Password-8317!";

pub(super) struct Harness {
    _tmp: tempfile::TempDir,
    pub(super) state: crate::api::ApiState,
    pub(super) app: Router,
    pub(super) operator_id: i64,
    pub(super) operator_session: String,
}

impl Harness {
    pub(super) async fn new() -> Self {
        Self::build(true, "", |_| {}).await
    }

    /// Build a harness whose application state is adjusted by `configure`
    /// before the router is built.
    pub(super) async fn with(configure: impl FnOnce(&mut crate::serve::AppState)) -> Self {
        Self::build(true, "", configure).await
    }

    /// A harness with no accounts, whose `sakka.toml` carries `extra_config`.
    pub(super) async fn without_accounts(extra_config: &str) -> Self {
        Self::build(false, extra_config, |_| {}).await
    }

    async fn build(
        with_operator: bool,
        extra_config: &str,
        configure: impl FnOnce(&mut crate::serve::AppState),
    ) -> Self {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            format!("title = \"Admission Test\"\nbase_url = \"http://localhost\"\n{extra_config}"),
        )
        .unwrap();
        std::fs::create_dir_all(tmp.path().join("content")).unwrap();
        let pool = sakka_db::test_support::pool().await;
        let (operator_id, operator_session) = if with_operator {
            let hash = crate::api::auth::hash_password(PASSWORD).unwrap();
            let id = sakka_db::users::create(
                &pool,
                "standing-operator",
                &hash,
                sakka_db::users::Role::Admin,
            )
            .await
            .unwrap();
            sakka_db::operators::grant(&pool, id).await.unwrap();
            (id, session_for(&pool, id).await)
        } else {
            (0, String::new())
        };
        let mut app_state = crate::serve::AppState {
            api_token_hash: Some(crate::api::auth::hash_password(GLOBAL_TOKEN).unwrap()),
            ..crate::serve::test_app_state(tmp.path(), pool).await
        };
        configure(&mut app_state);
        let state = Arc::new(app_state);
        let app = crate::api::apply_global_limits(crate::api::router(state.clone()), state.clone());
        Self {
            _tmp: tmp,
            state,
            app,
            operator_id,
            operator_session,
        }
    }

    pub(super) fn pool(&self) -> &sakka_db::Pool {
        &self.state.pool
    }

    pub(super) async fn send(&self, request: Request<Body>) -> Reply {
        let response = tokio::time::timeout(
            sakka_db::test_support::HANG_LIMIT,
            self.app.clone().oneshot(request),
        )
        .await
        .expect("request finished")
        .unwrap();
        Reply::read(response).await
    }

    /// Start `request` on its own task.
    pub(super) fn spawn(&self, request: Request<Body>) -> tokio::task::JoinHandle<Reply> {
        let app = self.app.clone();
        tokio::spawn(async move { Reply::read(app.oneshot(request).await.unwrap()).await })
    }

    /// Operator request from localhost.
    pub(super) async fn operator(
        &self,
        method: Method,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> Reply {
        self.send(request(
            method,
            uri,
            LOCAL,
            Some(&self.operator_session),
            body,
        ))
        .await
    }

    /// Block `ip` through `POST /admin/firewall/blocklist`.
    pub(super) async fn block_ip(&self, ip: &str) {
        let body = serde_json::json!({"ip": ip, "note": "admission attack"});
        let reply = if self.operator_id == 0 {
            let mut request = bearer_request(
                Method::POST,
                "/admin/firewall/blocklist",
                LOCAL,
                GLOBAL_TOKEN,
            );
            request
                .headers_mut()
                .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
            *request.body_mut() = Body::from(body.to_string());
            self.send(request).await
        } else {
            self.operator(Method::POST, "/admin/firewall/blocklist", Some(body))
                .await
        };
        assert_eq!(
            reply.status,
            StatusCode::CREATED,
            "block {ip}: {}",
            reply.body
        );
    }

    /// Store a network access policy through `PATCH /settings/instance`.
    pub(super) async fn set_network_policy(&self, policy: &str) {
        let reply = self
            .operator(
                Method::PATCH,
                "/settings/instance",
                Some(serde_json::json!({"security.mac_config": policy})),
            )
            .await;
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "network policy: {}",
            reply.body
        );
    }

    /// Open or close registration through `PATCH /settings/instance`.
    pub(super) async fn set_registration(&self, open: bool) {
        let reply = self
            .operator(
                Method::PATCH,
                "/settings/instance",
                Some(serde_json::json!({"registration_open": open})),
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "registration: {}", reply.body);
    }

    pub(super) async fn user(&self, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth::hash_password(PASSWORD).unwrap();
        sakka_db::users::create(self.pool(), username, &hash, role)
            .await
            .unwrap()
    }

    pub(super) async fn sessions_of(&self, user_id: i64) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id=$1")
            .bind(user_id)
            .fetch_one(self.pool())
            .await
            .unwrap()
    }

    pub(super) async fn tokens_of(&self, user_id: i64) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM api_tokens WHERE user_id=$1")
            .bind(user_id)
            .fetch_one(self.pool())
            .await
            .unwrap()
    }

    pub(super) async fn account(&self, username: &str) -> Option<sakka_db::users::UserRow> {
        sakka_db::users::find_by_username(self.pool(), username)
            .await
            .unwrap()
    }
}

/// A session row created by the store, for setup only.
pub(super) async fn session_for(pool: &sakka_db::Pool, user_id: i64) -> String {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, user_id, 3600)
        .await
        .unwrap();
    token
}

#[derive(Debug)]
pub(super) struct Reply {
    pub(super) status: StatusCode,
    pub(super) session_cookie: Option<String>,
    pub(super) set_cookies: Vec<String>,
    pub(super) location: Option<String>,
    pub(super) body: String,
}

impl Reply {
    async fn read(response: axum::response::Response) -> Self {
        let status = response.status();
        let set_cookies: Vec<String> = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect();
        let session_cookie = set_cookies.iter().find_map(|cookie| {
            let pair = cookie.split(';').next()?;
            let (name, value) = pair.split_once('=')?;
            (name.ends_with("sakka_session") && !value.is_empty()).then(|| value.to_owned())
        });
        let location = response
            .headers()
            .get(header::LOCATION)
            .map(|value| value.to_str().unwrap().to_owned());
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        Self {
            status,
            session_cookie,
            set_cookies,
            location,
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    }

    pub(super) fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

fn builder(
    method: Method,
    uri: &str,
    ip: &str,
    session: Option<&str>,
) -> axum::http::request::Builder {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "localhost")
        .extension(ConnectInfo(
            format!("{ip}:41000")
                .parse::<std::net::SocketAddr>()
                .unwrap(),
        ));
    if let Some(session) = session {
        builder = builder
            .header(header::COOKIE, format!("sakka_session={session}"))
            .header("sec-fetch-site", "same-origin");
    }
    builder
}

/// A request from `ip`, with an optional session cookie and JSON body.
pub(super) fn request(
    method: Method,
    uri: &str,
    ip: &str,
    session: Option<&str>,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let builder = builder(method, uri, ip, session);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

/// A request authenticated with a bearer token.
pub(super) fn bearer_request(method: Method, uri: &str, ip: &str, token: &str) -> Request<Body> {
    builder(method, uri, ip, None)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

/// A JSON request whose body stops after its first byte until the returned
/// sender supplies the rest. The network boundary has already admitted the
/// request once `started` fires.
pub(super) struct HeldRequest {
    pub(super) request: Request<Body>,
    rest: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
    body: String,
}

impl HeldRequest {
    pub(super) fn new(
        method: Method,
        uri: &str,
        ip: &str,
        session: Option<&str>,
        body: serde_json::Value,
    ) -> Self {
        let body = body.to_string();
        let (rest, rx) = tokio::sync::mpsc::channel(2);
        rest.try_send(Ok(Bytes::copy_from_slice(&body.as_bytes()[..1])))
            .unwrap();
        let started = Arc::new(tokio::sync::Notify::new());
        let request = builder(method, uri, ip, session)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from_stream(ObservedBody {
                rx,
                started: started.clone(),
            }))
            .unwrap();
        Self {
            request,
            rest,
            started,
            body,
        }
    }

    /// Start the request and wait until its first body byte was read.
    pub(super) async fn start(self, harness: &Harness) -> Release {
        let started = self.started.notified();
        let task = harness.spawn(self.request);
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
            .await
            .expect("held request reached body extraction");
        Release {
            task,
            rest: self.rest,
            tail: self.body[1..].to_owned(),
        }
    }
}

pub(super) struct Release {
    task: tokio::task::JoinHandle<Reply>,
    rest: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    tail: String,
}

impl Release {
    pub(super) async fn finish(self) -> Reply {
        self.rest.send(Ok(Bytes::from(self.tail))).await.unwrap();
        drop(self.rest);
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, self.task)
            .await
            .expect("held request finished")
            .unwrap()
    }
}

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, std::task::Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

/// Wait for a request to reach a `credential_race_tests::pause` point.
pub(super) async fn reached(started: tokio::sync::oneshot::Receiver<()>) {
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("request reached its pause point")
        .unwrap();
}

/// Run a request to completion with a timeout, for requests released from a pause.
pub(super) async fn joined(task: tokio::task::JoinHandle<Reply>) -> Reply {
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, task)
        .await
        .expect("paused request finished")
        .unwrap()
}

pub(super) fn login_body(username: &str) -> serde_json::Value {
    serde_json::json!({"username": username, "password": PASSWORD})
}

/// The current TOTP code for a base32 secret.
pub(super) fn totp_code(secret: &str) -> String {
    let bytes = totp_rs::Secret::Encoded(secret.to_owned())
        .to_bytes()
        .unwrap();
    totp_rs::TOTP::new(
        totp_rs::Algorithm::SHA1,
        6,
        1,
        30,
        bytes,
        None,
        String::new(),
    )
    .unwrap()
    .generate_current()
    .unwrap()
}

/// A fixed base32 TOTP secret for test accounts.
pub(super) const TOTP_SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
