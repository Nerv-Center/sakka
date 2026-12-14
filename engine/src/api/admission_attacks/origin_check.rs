//! Admission routes sent from other origins through the full router.
//!
//! `POST /auth/tokens` and `POST /auth/passkey/register/finish` create a
//! credential for the signed-in account, and the revocation harness has no
//! fixture for them, so its origin-check mode does not send them. Each runs
//! here in a fresh harness with the operator's session cookie, once from the
//! site's own origin, which must create the token or passkey, and once each
//! from the foreign origins of `write_after_revocation::origin_check`, which
//! the origin check must refuse with no table row or project file changed.
//!
//! The Public POST routes skip the origin check. Each runs in a fresh
//! harness once with its JSON body from the site's own origin, which must
//! answer 2xx, and then cross-site with the same values in each body a page
//! on another site can send without a CORS preflight: the JSON text, or its
//! fields form-encoded, as `text/plain`, `application/x-www-form-urlencoded`
//! or `multipart/form-data`. A cross-site run passes only when it answers
//! 415 and changes no table row or project file but the sign-in rate limit
//! of its address, or, on `POST /auth/passkey/authenticate/start`, which
//! reads no body, answers 2xx and changes nothing.

use super::audit_rows::attested_credential;
use super::oidc::{Cookies, begin, linked, oidc_harness};
use super::passkey::{enroll, signed_assertion};
use super::totp::challenged;
use super::*;
use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
use crate::api::write_after_revocation::origin_check::{REFUSAL, Way, send_as};
use crate::api::write_after_revocation::snapshot::Snapshot;
use sakka_db::users::Role;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// The change every request to an anonymous sign-in route makes before its
/// handler reads the body: the client address spends a slot of its sign-in
/// rate limit (`api::auth_quota`). Not counted as a change.
const QUOTA_SPENT: &str = "main.auth_quota: ";

/// The boundary of the multipart bodies.
const BOUNDARY: &str = "origin-check-boundary";
const MULTIPART: &str = "multipart/form-data; boundary=origin-check-boundary";

/// Rows a successful admission or credential route adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Admitted {
    users: i64,
    sessions: i64,
    tokens: i64,
    passkeys: i64,
}

async fn admitted(h: &Harness) -> Admitted {
    let (users, sessions, tokens, passkeys) = sqlx::query_as::<_, (i64, i64, i64, i64)>(
        "SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM sessions), \
         (SELECT COUNT(*) FROM api_tokens), (SELECT COUNT(*) FROM passkeys)",
    )
    .fetch_one(h.pool())
    .await
    .unwrap();
    Admitted {
        users,
        sessions,
        tokens,
        passkeys,
    }
}

/// One run's result line and whether it fails the test.
struct Line {
    text: String,
    failed: bool,
}

/// `effect` says what the run created or changed.
fn line(route: &str, way: &str, verdict: &str, reply: &Reply, effect: &str) -> Line {
    let mut body = reply.body.clone();
    body.truncate(160);
    Line {
        text: format!(
            "POST {route} | {way} | {} | {verdict} | {effect} | {body}",
            reply.status.as_u16()
        ),
        failed: matches!(verdict, "BROKEN" | "WORKED" | "OTHER"),
    }
}

fn assert_lines(lines: &[Line]) {
    let table: String = lines
        .iter()
        .map(|line| format!("{}\n", line.text))
        .collect();
    println!("{table}");
    assert!(
        lines.iter().all(|line| !line.failed),
        "admission routes from another origin:\n{table}"
    );
}

// ── Session routes that create a credential ────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum CredentialRoute {
    CreateToken,
    FinishPasskeyRegistration,
}

impl CredentialRoute {
    fn path(self) -> &'static str {
        match self {
            CredentialRoute::CreateToken => "/auth/tokens",
            CredentialRoute::FinishPasskeyRegistration => "/auth/passkey/register/finish",
        }
    }

    /// The request the operator's browser sends from the site, after any
    /// step it needs first.
    async fn request(self, h: &Harness) -> Request<Body> {
        let body = match self {
            CredentialRoute::CreateToken => json!({"name": "origin-check", "scope": "user"}),
            CredentialRoute::FinishPasskeyRegistration => {
                let start = h
                    .operator(Method::POST, "/auth/passkey/register/start", None)
                    .await;
                assert_eq!(start.status, StatusCode::OK, "{}", start.body);
                let start = start.json();
                let challenge = start["options"]["publicKey"]["challenge"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                json!({
                    "state_id": start["state_id"],
                    "name": "Origin check key",
                    "credential": attested_credential(&challenge),
                })
            }
        };
        request(
            Method::POST,
            self.path(),
            LOCAL,
            Some(&h.operator_session),
            Some(body),
        )
    }
}

async fn credential_run(route: CredentialRoute, way: Way) -> Line {
    let h = Harness::new().await;
    let mut request = route.request(&h).await;
    send_as(way, &mut request);
    let before = admitted(&h).await;
    let snapshot = Snapshot::of_state(&h.state).await;
    let reply = h.send(request).await;
    let diff = snapshot.diff(&Snapshot::of_state(&h.state).await);
    let created = admitted(&h).await != before;
    let verdict = if way == Way::Control {
        if reply.status.is_success() && created {
            "OK"
        } else {
            "BROKEN"
        }
    } else if reply.status.is_success() || created || !diff.is_empty() {
        "WORKED"
    } else if reply.status == StatusCode::FORBIDDEN && reply.body.contains(REFUSAL) {
        "REFUSED"
    } else {
        "OTHER"
    };
    line(
        route.path(),
        way.name(),
        verdict,
        &reply,
        &format!("created: {created}, changed: {diff}"),
    )
}

async fn check_credential_route(route: CredentialRoute) {
    let mut lines = vec![credential_run(route, Way::Control).await];
    for way in Way::ATTACKS {
        lines.push(credential_run(route, way).await);
    }
    assert_lines(&lines);
}

#[tokio::test]
async fn token_creation_from_another_origin_is_refused() {
    check_credential_route(CredentialRoute::CreateToken).await;
}

#[tokio::test]
async fn passkey_registration_from_another_origin_is_refused() {
    check_credential_route(CredentialRoute::FinishPasskeyRegistration).await;
}

// ── Public routes ──────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Public {
    Login,
    Register,
    TotpVerify,
    PasskeyStart,
    PasskeyFinish,
    OidcExchange,
}

/// What a page on the site holds before it sends a Public route's request.
struct Prepared {
    h: Harness,
    body: Value,
    /// Cookies the browser holds from earlier steps of the flow.
    cookies: Option<String>,
    provider: Option<tokio::task::JoinHandle<()>>,
}

impl Prepared {
    fn new(h: Harness, body: Value) -> Self {
        Self {
            h,
            body,
            cookies: None,
            provider: None,
        }
    }
}

impl Public {
    const ALL: [Public; 6] = [
        Public::Login,
        Public::Register,
        Public::TotpVerify,
        Public::PasskeyStart,
        Public::PasskeyFinish,
        Public::OidcExchange,
    ];

    fn path(self) -> &'static str {
        match self {
            Public::Login => "/auth/login",
            Public::Register => "/auth/register",
            Public::TotpVerify => "/auth/totp/verify",
            Public::PasskeyStart => "/auth/passkey/authenticate/start",
            Public::PasskeyFinish => "/auth/passkey/authenticate/finish",
            Public::OidcExchange => "/auth/oidc/exchange",
        }
    }

    /// Whether a successful run creates a session. Starting a passkey
    /// sign-in only issues a challenge.
    fn creates_session(self) -> bool {
        self != Public::PasskeyStart
    }

    /// A fresh harness with what the route's request needs, and its body.
    async fn prepare(self) -> Prepared {
        match self {
            Public::Login => {
                let h = Harness::new().await;
                h.user("origin-login", Role::User).await;
                Prepared::new(h, login_body("origin-login"))
            }
            Public::Register => {
                let h = Harness::new().await;
                sakka_db::settings::set(h.pool(), sakka_db::settings::REGISTRATION_OPEN, "true")
                    .await
                    .unwrap();
                Prepared::new(
                    h,
                    json!({"username": "origin-register", "password": PASSWORD}),
                )
            }
            Public::TotpVerify => {
                let h = Harness::new().await;
                let (_, mfa_token) = challenged(&h, "origin-totp", Role::User, LAN).await;
                Prepared::new(
                    h,
                    json!({"mfa_token": mfa_token, "code": totp_code(TOTP_SECRET)}),
                )
            }
            Public::PasskeyStart => Prepared::new(Harness::new().await, json!({})),
            Public::PasskeyFinish => {
                let h = Harness::new().await;
                let id = h.user("origin-passkey", Role::User).await;
                enroll(&h, id).await;
                let body = signed_assertion(&h, LAN, id).await;
                Prepared::new(h, body)
            }
            Public::OidcExchange => {
                let (h, provider) = oidc_harness("origin-oidc").await;
                linked(&h, "origin-oidc").await;
                let mut cookies = Cookies::default();
                let callback = begin(&h, LAN, &mut cookies)
                    .await
                    .unwrap_or_else(|reply| panic!("OIDC start: {reply:?}"));
                let reply = h.send(callback).await;
                let code = reply
                    .location
                    .as_deref()
                    .and_then(|location| location.strip_prefix("/_kanri/login?oidc_code="))
                    .unwrap_or_else(|| panic!("OIDC callback: {reply:?}"))
                    .to_owned();
                Prepared {
                    h,
                    body: json!({"code": code}),
                    cookies: Some(cookies.header()),
                    provider: Some(provider),
                }
            }
        }
    }
}

/// A request body a page can send without a CORS preflight, except `Json`,
/// which only the site's own pages can send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Json,
    /// The JSON text as `text/plain`, as `fetch` with `mode: "no-cors"`
    /// sends any body.
    TextPlain,
    /// The JSON text as `application/x-www-form-urlencoded`.
    FormJson,
    /// The top-level fields, URL-encoded, as an HTML form sends them.
    FormFields,
    /// The JSON text as `multipart/form-data`.
    MultipartJson,
    /// The top-level fields as `multipart/form-data` parts.
    MultipartFields,
}

impl Encoding {
    const CROSS_SITE: [Encoding; 5] = [
        Encoding::TextPlain,
        Encoding::FormJson,
        Encoding::FormFields,
        Encoding::MultipartJson,
        Encoding::MultipartFields,
    ];

    fn name(self) -> &'static str {
        match self {
            Encoding::Json => "control (application/json)",
            Encoding::TextPlain => "text/plain, JSON text",
            Encoding::FormJson => "urlencoded, JSON text",
            Encoding::FormFields => "urlencoded, fields",
            Encoding::MultipartJson => "multipart, JSON text",
            Encoding::MultipartFields => "multipart, fields",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Encoding::Json => "application/json",
            Encoding::TextPlain => "text/plain",
            Encoding::FormJson | Encoding::FormFields => "application/x-www-form-urlencoded",
            Encoding::MultipartJson | Encoding::MultipartFields => MULTIPART,
        }
    }

    fn bytes(self, body: &Value) -> Vec<u8> {
        match self {
            Encoding::Json | Encoding::TextPlain | Encoding::FormJson | Encoding::MultipartJson => {
                body.to_string().into_bytes()
            }
            Encoding::FormFields => url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(fields(body))
                .finish()
                .into_bytes(),
            Encoding::MultipartFields => {
                let mut out = String::new();
                for (name, value) in fields(body) {
                    out.push_str(&format!(
                        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                    ));
                }
                out.push_str(&format!("--{BOUNDARY}--\r\n"));
                out.into_bytes()
            }
        }
    }
}

/// The top-level fields of a JSON object, strings as they are and other
/// values as JSON text.
fn fields(body: &Value) -> Vec<(String, String)> {
    body.as_object()
        .map(|object| {
            object
                .iter()
                .map(|(name, value)| {
                    let value = match value {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (name.clone(), value)
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn public_run(route: Public, encoding: Encoding) -> Line {
    let prepared = route.prepare().await;
    let mut request = request(Method::POST, route.path(), LAN, None, None);
    *request.body_mut() = Body::from(encoding.bytes(&prepared.body));
    let headers = request.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        encoding.content_type().parse().unwrap(),
    );
    if let Some(cookies) = &prepared.cookies {
        headers.insert(header::COOKIE, cookies.parse().unwrap());
    }
    let way = if encoding == Encoding::Json {
        Way::Control
    } else {
        Way::CrossSite
    };
    send_as(way, &mut request);
    let counted = admitted(&prepared.h).await;
    let before = Snapshot::of_state(&prepared.h.state).await;
    let reply = prepared.h.send(request).await;
    let diff = before.diff(&Snapshot::of_state(&prepared.h.state).await);
    let changes: Vec<&str> = diff
        .lines()
        .filter(|line| !line.starts_with(QUOTA_SPENT))
        .collect();
    let created = admitted(&prepared.h).await != counted || reply.session_cookie.is_some();
    if let Some(provider) = prepared.provider {
        provider.abort();
    }
    let verdict = public_verdict(route, encoding, reply.status, created, !changes.is_empty());
    let effect = format!("created: {created}, changed: {diff}");
    line(route.path(), encoding.name(), verdict, &reply, &effect)
}

/// The control run must answer 2xx and create a session exactly when the
/// route signs in. A cross-site run is `WORKED` when it creates an account,
/// session or token, changes anything, or answers 2xx on a route that reads
/// its body; `REFUSED` when the JSON extractor rejects the body with 415;
/// anything else is `OTHER`.
fn public_verdict(
    route: Public,
    encoding: Encoding,
    status: StatusCode,
    created: bool,
    changed: bool,
) -> &'static str {
    if encoding == Encoding::Json {
        return if status.is_success() && created == route.creates_session() {
            "OK"
        } else {
            "BROKEN"
        };
    }
    if created || changed {
        "WORKED"
    } else if status.is_success() {
        if route == Public::PasskeyStart {
            "ANSWERED, CHANGED NOTHING"
        } else {
            "WORKED"
        }
    } else if status == StatusCode::UNSUPPORTED_MEDIA_TYPE {
        "REFUSED"
    } else {
        "OTHER"
    }
}

async fn check_public(route: Public) {
    let mut lines = vec![public_run(route, Encoding::Json).await];
    for encoding in Encoding::CROSS_SITE {
        lines.push(public_run(route, encoding).await);
    }
    assert_lines(&lines);
}

#[tokio::test]
async fn login_from_another_site_creates_no_session() {
    check_public(Public::Login).await;
}

#[tokio::test]
async fn registration_from_another_site_creates_no_account() {
    check_public(Public::Register).await;
}

#[tokio::test]
async fn totp_verification_from_another_site_creates_no_session() {
    check_public(Public::TotpVerify).await;
}

#[tokio::test]
async fn passkey_sign_in_start_from_another_site_creates_nothing() {
    check_public(Public::PasskeyStart).await;
}

#[tokio::test]
async fn passkey_sign_in_from_another_site_creates_no_session() {
    check_public(Public::PasskeyFinish).await;
}

#[tokio::test]
async fn oidc_exchange_from_another_site_creates_no_session() {
    check_public(Public::OidcExchange).await;
}

/// The Public routes this file attacks are every Public route a browser
/// form or `fetch` can change state through; a new one fails here until it
/// is attacked too.
#[test]
fn every_public_route_that_takes_a_write_is_attacked() {
    let public: BTreeSet<String> = ROUTE_POLICIES
        .iter()
        .filter(|policy| policy.auth == AuthLevel::Public)
        .filter(|policy| {
            !matches!(
                policy.method,
                Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
            )
        })
        .map(|policy| format!("{} {}", policy.method, policy.path))
        .collect();
    let attacked: BTreeSet<String> = Public::ALL
        .iter()
        .map(|route| format!("POST {}", route.path()))
        .collect();
    assert_eq!(public, attacked);
}

#[test]
fn form_fields_flatten_nested_values_to_json_text() {
    let body = json!({"code": "abc", "credential": {"id": "x"}, "n": 3});
    assert_eq!(
        fields(&body),
        [
            ("code".to_owned(), "abc".to_owned()),
            ("credential".to_owned(), "{\"id\":\"x\"}".to_owned()),
            ("n".to_owned(), "3".to_owned()),
        ]
    );
    assert_eq!(
        String::from_utf8(Encoding::MultipartFields.bytes(&json!({"a": "b"}))).unwrap(),
        "--origin-check-boundary\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nb\r\n--origin-check-boundary--\r\n"
    );
}

#[test]
fn a_cross_site_public_run_passes_only_on_415_with_nothing_changed() {
    let form = Encoding::TextPlain;
    let cases = [
        (
            Public::Login,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            false,
            false,
            "REFUSED",
        ),
        (
            Public::Login,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            false,
            true,
            "WORKED",
        ),
        (
            Public::Login,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            true,
            false,
            "WORKED",
        ),
        (Public::Login, StatusCode::OK, false, false, "WORKED"),
        (
            Public::Login,
            StatusCode::BAD_REQUEST,
            false,
            false,
            "OTHER",
        ),
        (
            Public::Login,
            StatusCode::INTERNAL_SERVER_ERROR,
            false,
            false,
            "OTHER",
        ),
        (
            Public::PasskeyStart,
            StatusCode::OK,
            false,
            false,
            "ANSWERED, CHANGED NOTHING",
        ),
        (Public::PasskeyStart, StatusCode::OK, false, true, "WORKED"),
    ];
    for (route, status, created, changed, expected) in cases {
        assert_eq!(
            public_verdict(route, form, status, created, changed),
            expected,
            "{route:?} {status} created: {created} changed: {changed}"
        );
    }
    assert_eq!(
        public_verdict(Public::Login, Encoding::Json, StatusCode::OK, true, true),
        "OK"
    );
    assert_eq!(
        public_verdict(
            Public::PasskeyStart,
            Encoding::Json,
            StatusCode::OK,
            true,
            false
        ),
        "BROKEN"
    );
}
