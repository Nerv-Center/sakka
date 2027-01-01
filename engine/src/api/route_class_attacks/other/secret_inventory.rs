//! Every route an anonymous client can reach, read from the route policy
//! table, and whether a request there makes the server verify a secret:
//! a password, a TOTP code, a passkey assertion, an OIDC callback or
//! exchange code, the instance API token, or the first-admin setup token.
//!
//! Asserts two things. Every route the table marks public or handler-gated,
//! and every route with its own credential, is listed here, so a new route
//! fails until someone decides which kind it is. And for every listed
//! secret check, wrong attempts from one address spend the budget shared by
//! all server processes: after the budget is spent on one server, the next
//! attempt on a second server over the same database answers 429.

use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};

use super::quota_pair::{ATTEMPT_BUDGET, QuotaPair, answer, lsp_handshake, serve};
use crate::api::admission_attacks::{LOCAL, PASSWORD, WAN, bearer_request, request};
use crate::api::policy::{AuthLevel, OTHER_AUTHED_ROUTES, ROUTE_POLICIES};

/// The secret a wrong attempt makes the server verify.
#[derive(Debug, Clone, Copy)]
enum Attempt {
    /// A password for an unknown account, which the server verifies
    /// against a stand-in hash. Each attempt names another account, so the
    /// per-account sign-in delay never applies.
    Password,
    /// A wrong setup token in a first-admin registration.
    SetupTokenRegistration,
    /// A wrong setup token in the setup status check.
    SetupTokenStatus,
    /// A wrong second-factor token and code.
    TotpCode,
    /// An assertion for an unknown passkey ceremony.
    PasskeyAssertion,
    /// A callback with an unknown authorization state.
    OidcCallback,
    /// An unknown exchange code.
    OidcExchange,
    /// A wrong instance token on the LSP WebSocket.
    LspToken,
    /// A wrong instance token in an `Authorization: Bearer` header.
    BearerToken,
}

enum Check {
    Secret(Attempt),
    /// No secret is verified. The text says what the route checks instead.
    NoSecret(&'static str),
}

const READER: &str = "reader content: a session or token is looked up by its SHA-256 hash";
const SESSION_ROUTE: &str = "protected router: an anonymous request stops at the session check, \
     where only the bearer header check applies";
const THEME: &str = "theme of the sign-in and invitation cards";

/// Every anonymous route, by method and path as the policy table writes them.
const INVENTORY: &[(Method, &str, Check)] = &[
    (
        Method::POST,
        "/auth/login",
        Check::Secret(Attempt::Password),
    ),
    (
        Method::POST,
        "/auth/register",
        Check::Secret(Attempt::SetupTokenRegistration),
    ),
    (
        Method::POST,
        "/auth/totp/verify",
        Check::Secret(Attempt::TotpCode),
    ),
    (
        Method::POST,
        "/auth/passkey/authenticate/start",
        Check::NoSecret("starts a passkey ceremony"),
    ),
    (
        Method::POST,
        "/auth/passkey/authenticate/finish",
        Check::Secret(Attempt::PasskeyAssertion),
    ),
    (
        Method::GET,
        "/auth/oidc/start/{name}",
        Check::NoSecret("starts a sign-in flow with a provider"),
    ),
    (
        Method::GET,
        "/auth/oidc/callback",
        Check::Secret(Attempt::OidcCallback),
    ),
    (
        Method::POST,
        "/auth/oidc/exchange",
        Check::Secret(Attempt::OidcExchange),
    ),
    (
        Method::GET,
        "/auth/oidc/providers",
        Check::NoSecret("lists the configured providers"),
    ),
    (
        Method::GET,
        "/auth/bootstrap",
        Check::Secret(Attempt::SetupTokenStatus),
    ),
    (Method::GET, "/auth/login-theme", Check::NoSecret(THEME)),
    (Method::GET, "/auth/invite-theme", Check::NoSecret(THEME)),
    (Method::GET, "/health", Check::NoSecret("server status")),
    (
        Method::GET,
        "/invite/{token}",
        Check::NoSecret("SHA-256 lookup of a random invitation token"),
    ),
    (
        Method::GET,
        "/preview/html/{token}",
        Check::NoSecret("SHA-256 lookup of a random preview token held in memory"),
    ),
    (
        Method::GET,
        "/preview/assets/{token}/{theme}/{*path}",
        Check::NoSecret("SHA-256 lookup of a random preview token held in memory"),
    ),
    (Method::GET, "/posts", Check::NoSecret(READER)),
    (Method::GET, "/spaces", Check::NoSecret(READER)),
    (
        Method::GET,
        "/spaces/section-types",
        Check::NoSecret(READER),
    ),
    (Method::GET, "/spaces/{space}", Check::NoSecret(READER)),
    (
        Method::GET,
        "/spaces/{space}/categories",
        Check::NoSecret(READER),
    ),
    (
        Method::GET,
        "/spaces/{space}/{category}/posts",
        Check::NoSecret(READER),
    ),
    (
        Method::GET,
        "/spaces/{space}/{category}/posts/{slug}",
        Check::NoSecret("reader content; a share link is an HMAC-signed token"),
    ),
    (
        Method::GET,
        "/spaces/{space}/{category}/posts/{slug}/contributors",
        Check::NoSecret("reader content; a share link is an HMAC-signed token"),
    ),
    (Method::GET, "/users/{identity}", Check::NoSecret(READER)),
    (Method::GET, "/tags", Check::NoSecret(READER)),
    (Method::GET, "/settings", Check::NoSecret(READER)),
    (Method::GET, "/theme-tokens.css", Check::NoSecret(READER)),
    (Method::GET, "/addons.css", Check::NoSecret(READER)),
    (Method::GET, "/components", Check::NoSecret(READER)),
    (Method::GET, "/lsp", Check::Secret(Attempt::LspToken)),
    // Handler-gated routes, all on the protected router.
    (
        Method::GET,
        "/spaces/{space}/permissions/me",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/spaces/{space}/members",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::POST,
        "/spaces/{space}/{category}/posts",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::PUT,
        "/spaces/{space}/{category}/posts/{slug}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::DELETE,
        "/spaces/{space}/{category}/posts/{slug}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::POST,
        "/spaces/{space}/{category}/posts/{slug}/move",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/spaces/{space}/{category}/posts/{slug}/shares",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::POST,
        "/spaces/{space}/{category}/posts/{slug}/shares",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::DELETE,
        "/spaces/{space}/{category}/posts/{slug}/shares/{username}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (Method::GET, "/media", Check::NoSecret(SESSION_ROUTE)),
    (Method::POST, "/media", Check::NoSecret(SESSION_ROUTE)),
    (
        Method::GET,
        "/media/upload-usage",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::DELETE,
        "/media/{*filename}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::PUT,
        "/media-visibility/{*path}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/media-metadata/{*path}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::PUT,
        "/media-metadata/{*path}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/media-tags/{*path}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::PUT,
        "/media-tags/{*path}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::POST,
        "/media-tag-options",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (Method::GET, "/git/status", Check::NoSecret(SESSION_ROUTE)),
    (
        Method::GET,
        "/git/history/{space}/{category}/{slug}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/git/version/{commit_id}/{space}/{category}/{slug}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/git/diff/{commit_id}/{space}/{category}/{slug}",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (Method::POST, "/git/restore", Check::NoSecret(SESSION_ROUTE)),
    (Method::POST, "/preview", Check::NoSecret(SESSION_ROUTE)),
    (
        Method::POST,
        "/auth/lsp-ticket",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::POST,
        "/preview/html",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/posts/readable",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (
        Method::GET,
        "/posts/readable/count",
        Check::NoSecret(SESSION_ROUTE),
    ),
    (Method::GET, "/lib", Check::NoSecret(SESSION_ROUTE)),
    // Routes with their own credential.
    (
        Method::GET,
        "/v1/baitai/jobs/next",
        Check::NoSecret("SHA-256 lookup of a random worker key"),
    ),
    (
        Method::GET,
        "/v1/baitai/jobs/{id}/source",
        Check::NoSecret("SHA-256 lookup of a random worker key"),
    ),
    (
        Method::PUT,
        "/v1/baitai/jobs/{id}/variant/{format}",
        Check::NoSecret("SHA-256 lookup of a random worker key"),
    ),
    (
        Method::POST,
        "/v1/baitai/jobs/{id}/progress",
        Check::NoSecret("SHA-256 lookup of a random worker key"),
    ),
    (
        Method::POST,
        "/v1/baitai/jobs/{id}/complete",
        Check::NoSecret("SHA-256 lookup of a random worker key"),
    ),
    (
        Method::POST,
        "/v1/baitai/jobs/{id}/fail",
        Check::NoSecret("SHA-256 lookup of a random worker key"),
    ),
    (
        Method::POST,
        "/v1/baitai/submit",
        Check::NoSecret("SHA-256 lookup of a random submit key"),
    ),
    (
        Method::GET,
        "/v1/baitai/status/{id}",
        Check::NoSecret("SHA-256 lookup of a random submit key"),
    ),
    (
        Method::GET,
        "/media-cap/{cap}",
        Check::NoSecret("HMAC-signed capability bound to a live job claim"),
    ),
    (
        Method::PUT,
        "/media-cap/{cap}",
        Check::NoSecret("HMAC-signed capability bound to a live job claim"),
    ),
];

/// Secret checks that are not tied to one route: the instance token in a
/// bearer header is checked on every protected route.
const HEADER_CHECKS: &[(Method, &str, Attempt)] =
    &[(Method::GET, "/auth/capabilities", Attempt::BearerToken)];

fn key(method: &Method, path: &str) -> String {
    format!("{method} {path}")
}

#[test]
fn every_anonymous_route_is_classified() {
    let anonymous: BTreeSet<String> = ROUTE_POLICIES
        .iter()
        .filter(|route| matches!(route.auth, AuthLevel::Public | AuthLevel::HandlerGated(_)))
        .map(|route| key(&route.method, route.path))
        .chain(
            OTHER_AUTHED_ROUTES
                .iter()
                .map(|route| key(&route.method, route.path)),
        )
        .collect();
    let listed: BTreeSet<String> = INVENTORY
        .iter()
        .map(|(method, path, _)| key(method, path))
        .collect();
    let unlisted: Vec<&String> = anonymous.difference(&listed).collect();
    let stale: Vec<&String> = listed.difference(&anonymous).collect();
    assert!(
        unlisted.is_empty() && stale.is_empty(),
        "anonymous routes missing from the inventory: {unlisted:?}; \
         inventory rows the route table no longer has: {stale:?}"
    );
    for (method, path, check) in INVENTORY {
        if let Check::NoSecret(reason) = check {
            assert!(!reason.trim().is_empty(), "{method} {path} has no reason");
        }
    }
    let bearer_route = HEADER_CHECKS[0].1;
    assert!(
        ROUTE_POLICIES
            .iter()
            .any(|route| route.path == bearer_route && route.auth == AuthLevel::Auth),
        "{bearer_route} is no longer a signed-in route"
    );
}

/// Two servers ready for `attempt`. A setup token is checked only while no
/// account exists, so those attempts get a configured setup token and no
/// accounts; every other attempt gets one account, so the server is past
/// first-admin setup.
async fn setup_pair(attempt: Attempt) -> QuotaPair {
    if let Attempt::SetupTokenRegistration | Attempt::SetupTokenStatus = attempt {
        let hash = crate::api::auth::hash_password("synthetic-setup-token").unwrap();
        return QuotaPair::new(&format!("setup_token_hash = \"{hash}\"\n")).await;
    }
    let pair = QuotaPair::new("").await;
    pair.user("inventory-user", sakka_db::users::Role::User)
        .await;
    pair
}

/// Whether an attempt before the budget is spent answered as a wrong
/// attempt should. The setup status check answers 200 to a wrong token.
fn refused_as_wrong(attempt: Attempt, status: StatusCode) -> bool {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return false;
    }
    matches!(attempt, Attempt::SetupTokenStatus) || !status.is_success()
}

/// One wrong attempt through `app`, from `ip`.
async fn wrong_attempt(app: &Router, attempt: Attempt, n: u32, ip: &str) -> StatusCode {
    answer(app, wrong_request(attempt, n, ip)).await.0
}

fn wrong_request(attempt: Attempt, n: u32, ip: &str) -> Request<Body> {
    let wrong = format!("wrong-{n}");
    match attempt {
        Attempt::Password => request(
            Method::POST,
            "/auth/login",
            ip,
            None,
            Some(serde_json::json!({"username": format!("unknown-{n}"), "password": wrong})),
        ),
        Attempt::SetupTokenRegistration => request(
            Method::POST,
            "/auth/register",
            ip,
            None,
            Some(serde_json::json!({
                "username": format!("first-admin-{n}"),
                "password": PASSWORD,
                "setup_token": wrong,
            })),
        ),
        Attempt::SetupTokenStatus => request(
            Method::GET,
            &format!("/auth/bootstrap?setup_token={wrong}"),
            ip,
            None,
            None,
        ),
        Attempt::TotpCode => request(
            Method::POST,
            "/auth/totp/verify",
            ip,
            None,
            Some(serde_json::json!({"mfa_token": wrong, "code": "000000"})),
        ),
        Attempt::PasskeyAssertion => request(
            Method::POST,
            "/auth/passkey/authenticate/finish",
            ip,
            None,
            Some(serde_json::json!({
                "state_id": wrong,
                "credential": {
                    "id": "AAAA",
                    "rawId": "AAAA",
                    "type": "public-key",
                    "extensions": {},
                    "response": {
                        "authenticatorData": "AAAA",
                        "clientDataJSON": "AAAA",
                        "signature": "AAAA",
                        "userHandle": "AAAA",
                    },
                },
            })),
        ),
        Attempt::OidcCallback => request(
            Method::GET,
            &format!("/auth/oidc/callback?code=code-{n}&state={wrong}"),
            ip,
            None,
            None,
        ),
        Attempt::OidcExchange => request(
            Method::POST,
            "/auth/oidc/exchange",
            ip,
            None,
            Some(serde_json::json!({"code": wrong})),
        ),
        Attempt::BearerToken => {
            let mut request = bearer_request(Method::GET, "/auth/capabilities", ip, &wrong);
            request
                .headers_mut()
                .insert(header::USER_AGENT, "sakka-cli/1.0".parse().unwrap());
            request
        }
        Attempt::LspToken => unreachable!("the LSP WebSocket needs a real connection"),
    }
}

/// Spend the budget on the first server, then try once on the second.
/// Returns why the attempt was not refused, or `None` when it was.
async fn second_server_refuses(attempt: Attempt) -> Option<String> {
    let pair = setup_pair(attempt).await;
    let mut early = Vec::new();
    let last = if let Attempt::LspToken = attempt {
        let first = serve(pair.first.clone()).await;
        let second = serve(pair.second.clone()).await;
        for n in 0..ATTEMPT_BUDGET {
            early.push(lsp_handshake(&first, &format!("wrong-{n}"), WAN).await);
        }
        lsp_handshake(&second, "wrong-last", WAN).await
    } else {
        for n in 0..ATTEMPT_BUDGET {
            early.push(wrong_attempt(&pair.first, attempt, n, WAN).await);
        }
        wrong_attempt(&pair.second, attempt, ATTEMPT_BUDGET, WAN).await
    };
    if let Some(index) = early
        .iter()
        .position(|status| !refused_as_wrong(attempt, *status))
    {
        return Some(format!(
            "attempt {index} on the first server answered {} before the budget was spent",
            early[index]
        ));
    }
    (last != StatusCode::TOO_MANY_REQUESTS).then(|| {
        format!(
            "after {ATTEMPT_BUDGET} wrong attempts on the first server, the second answered {last}"
        )
    })
}

#[tokio::test]
async fn every_anonymous_secret_check_spends_the_shared_budget() {
    let checks = INVENTORY
        .iter()
        .filter_map(|(method, path, check)| match check {
            Check::Secret(attempt) => Some((key(method, path), *attempt)),
            Check::NoSecret(_) => None,
        })
        .chain(HEADER_CHECKS.iter().map(|(method, path, attempt)| {
            (format!("bearer header on {}", key(method, path)), *attempt)
        }));
    let mut open = Vec::new();
    for (route, attempt) in checks {
        if let Some(reason) = second_server_refuses(attempt).await {
            open.push(format!("{route} ({attempt:?}): {reason}"));
        }
    }
    assert!(
        open.is_empty(),
        "secret checks outside the shared attempt budget:\n  {}",
        open.join("\n  ")
    );
}

/// The sign-in page asks for the setup status each time it loads. Only a
/// request that makes the server verify a setup token may spend an attempt,
/// or loading the page would use up the sign-in attempts of its address.
#[tokio::test]
async fn a_setup_status_without_a_token_check_spends_no_attempt() {
    let open = setup_pair(Attempt::SetupTokenStatus).await;
    for load in 0..=ATTEMPT_BUDGET {
        let page = request(Method::GET, "/auth/bootstrap", WAN, None, None);
        let (status, body) = answer(&open.first, page).await;
        assert_eq!(status, StatusCode::OK, "load {load}: {body}");
    }
    let checked = wrong_attempt(&open.first, Attempt::SetupTokenStatus, 0, WAN).await;
    assert_eq!(
        checked,
        StatusCode::OK,
        "loading the page spent the attempts of its address"
    );

    // With an account the server checks no setup token any more.
    let done = setup_pair(Attempt::SetupTokenStatus).await;
    done.user("first-admin", sakka_db::users::Role::Admin).await;
    for n in 0..=ATTEMPT_BUDGET {
        let status = wrong_attempt(&done.first, Attempt::SetupTokenStatus, n, WAN).await;
        assert_eq!(status, StatusCode::OK, "load {n} after the setup");
    }
    let sign_in = wrong_attempt(&done.first, Attempt::Password, 0, WAN).await;
    assert_eq!(sign_in, StatusCode::UNAUTHORIZED, "sign-in after the setup");
}

/// A proxy that does not say who its clients are leaves every one of them
/// unknown. Their attempts must still spend one budget, whichever route checks
/// the secret.
#[tokio::test]
async fn clients_a_proxy_does_not_name_spend_one_budget_on_every_route() {
    let pair = setup_pair(Attempt::SetupTokenStatus).await;
    let through_proxy = |attempt, n| {
        let mut request = wrong_request(attempt, n, LOCAL);
        request
            .headers_mut()
            .insert("x-forwarded-proto", "https".parse().unwrap());
        request
    };
    for n in 0..ATTEMPT_BUDGET {
        let (status, body) = answer(&pair.first, through_proxy(Attempt::Password, n)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "sign-in {n}: {body}");
    }
    let (status, body) = answer(
        &pair.first,
        through_proxy(Attempt::SetupTokenStatus, ATTEMPT_BUDGET),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the setup status check has attempts of its own: {body}"
    );
}
