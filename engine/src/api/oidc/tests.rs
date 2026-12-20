//! OIDC handler and browser-binding regressions.

use super::*;

#[test]
fn test_sanitise_username_basic() {
    assert_eq!(sanitise_username("alice"), "alice");
    assert_eq!(sanitise_username("alice.bob"), "alice_bob");
    assert_eq!(sanitise_username("alice bob"), "alice_bob");
}

#[test]
fn test_sanitise_username_short() {
    // Very short results get padded
    let result = sanitise_username("al");
    assert!(
        result.len() >= 3,
        "result '{result}' must be at least 3 chars"
    );
}

#[test]
fn test_sanitise_username_truncate() {
    let long = "a".repeat(50);
    let result = sanitise_username(&long);
    assert!(result.len() <= 32, "result must not exceed 32 chars");
}

#[test]
fn test_derive_username_preferred() {
    let ui = serde_json::json!({ "preferred_username": "jdoe" });
    assert_eq!(derive_username(&ui), "jdoe");
}

#[test]
fn test_derive_username_login_fallback() {
    let ui = serde_json::json!({ "login": "ghuser" });
    assert_eq!(derive_username(&ui), "ghuser");
}

#[test]
fn test_derive_username_email_fallback() {
    let ui = serde_json::json!({ "email": "foo@example.com" });
    assert_eq!(derive_username(&ui), "foo");
}

#[test]
fn test_base64url_known_vectors() {
    // PKCE spec test vectors
    // sha256("abc") = ba7816bf8f01cfea414140de5dae2ec73b00361bbef0469e369bdf6c22547d
    let input = b"abc";
    let sha = Sha256::digest(input);
    let enc = base64url_encode(&sha);
    // Must only contain base64url chars (no +, /, =)
    assert!(!enc.contains('+'), "must not contain +");
    assert!(!enc.contains('/'), "must not contain /");
    assert!(!enc.contains('='), "must not contain =");
    assert_eq!(enc.len(), 43, "sha256 in base64url must be 43 chars");
}

#[test]
fn test_base64url_roundtrip_length() {
    let mut bytes = [0u8; 32];
    bytes[0] = 0xFF;
    bytes[1] = 0x00;
    bytes[2] = 0xAB;
    let enc = base64url_encode(&bytes);
    // 32 bytes → ceil(32/3)*4 - padding = 43 chars
    assert_eq!(enc.len(), 43);
}

// -----------------------------------------------------------------------
// OIDC login-CSRF / session swap
// Regression: the exchange code must be redeemable ONLY by the browser
// that started the flow (holds the matching `sakka_oidc_bind` cookie).
// POST /api/auth/oidc/exchange
// from a browser that did NOT call /api/auth/oidc/start must be refused,
// and the code must survive so the bound browser can still redeem it.
// -----------------------------------------------------------------------

#[test]
fn exchange_binding_rejects_a_browser_without_the_cookie() {
    // (a) no Cookie header at all -> refused
    assert!(!exchange_binding_ok("BBBB", None, false));
    // (b) wrong browser's binding -> refused
    assert!(!exchange_binding_ok(
        "BBBB",
        Some(
            "sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=AAAA"
        ),
        false
    ));
    // (c) matching binding -> accepted
    assert!(exchange_binding_ok(
        "BBBB",
        Some(
            "sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=BBBB"
        ),
        false
    ));
}

#[test]
fn exchange_binding_parses_the_cookie_among_others() {
    // (d) correct pair among unrelated cookies -> accepted
    assert!(exchange_binding_ok(
        "BBBB",
        Some(
            "session=zzz; sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=BBBB; theme=dark"
        ),
        false
    ));
    // and a same-named cookie later in the jar that does NOT match -> refused
    assert!(!exchange_binding_ok(
        "BBBB",
        Some(
            "sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=AAAA; session=zzz"
        ),
        false
    ));
    // empty cookie header -> refused
    assert!(!exchange_binding_ok("BBBB", Some(""), false));
}

#[test]
fn exchange_binding_compares_in_constant_time_and_exact_length() {
    // prefix/suffix tricks must not pass
    assert!(!exchange_binding_ok(
        "BBBB",
        Some(
            "sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=BBB"
        ),
        false
    ));
    assert!(!exchange_binding_ok(
        "BBBB",
        Some(
            "sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=BBBBB"
        ),
        false
    ));
    // equal-length but different value -> refused
    assert!(!exchange_binding_ok(
        "BBBB",
        Some(
            "sakka_oidc_bind_4a8d8134f29b0b7b60c126f5532bc9f5d9bb73037373cf6fb872d81f1dcefdfd=BBBC"
        ),
        false
    ));
}

#[tokio::test]
async fn exchange_rejects_a_code_redeemed_from_a_different_browser() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut app = crate::serve::test_app_state(tmp.path(), pool).await;
    app.dev_mode = true;
    let state = Arc::new(app);

    let uid = sakka_db::users::create(
        &state.pool,
        "fb-bind-victim",
        "$2b$12$abcdefghijklmnopqrstuv",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::oidc::link(&state.pool, uid, "test", "fb-bind-subject")
        .await
        .unwrap();

    // A completion code minted for a browser holding bind value "BIND".
    let code = "E".repeat(64);
    state.oidc_exchange_codes.lock().await.insert(
        code.clone(),
        OidcExchange {
            user_id: uid,
            access_revision: 0,
            provider: "test".into(),
            subject: "fb-bind-subject".into(),
            created_at: Instant::now(),
            browser_bind: "BIND".to_string(),
        },
    );

    // Attacker browser: no bind cookie (or a forged one) -> refused.
    let err = exchange(
        axum::extract::State(state.clone()),
        crate::api::origin_from("127.0.0.1"),
        axum::http::HeaderMap::new(),
        Json(ExchangeRequest { code: code.clone() }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);

    let mut forged = axum::http::HeaderMap::new();
    forged.insert(
        axum::http::header::COOKIE,
        axum::http::HeaderValue::from_static("sakka_oidc_bind_bd3a70968a4ae32d8366359b0920a80e149733e2452ead7f9b91021ea3366fd7=FORGED"),
    );
    let err = exchange(
        axum::extract::State(state.clone()),
        crate::api::origin_from("127.0.0.1"),
        forged,
        Json(ExchangeRequest { code: code.clone() }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);

    // The code must NOT be consumed by a failed swap attempt.
    assert!(
        state.oidc_exchange_codes.lock().await.contains_key(&code),
        "a hostile redemption must not burn the bound browser's code"
    );

    // The bound browser (correct cookie) redeems successfully.
    let mut bound = axum::http::HeaderMap::new();
    bound.insert(
        axum::http::header::COOKIE,
        axum::http::HeaderValue::from_static(
            "sakka_oidc_bind_bd3a70968a4ae32d8366359b0920a80e149733e2452ead7f9b91021ea3366fd7=BIND",
        ),
    );
    let resp = exchange(
        axum::extract::State(state.clone()),
        crate::api::origin_from("127.0.0.1"),
        bound,
        Json(ExchangeRequest { code: code.clone() }),
    )
    .await
    .unwrap();
    assert_eq!(resp.status(), axum::http::StatusCode::OK);

    // Single-use: the code is gone after a successful redemption.
    assert!(!state.oidc_exchange_codes.lock().await.contains_key(&code));
}

// These requests use the real handlers and a browser-style cookie jar: setting
// the same cookie name replaces the old value, and Max-Age removes old cookies.
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
};
use std::collections::HashMap;
use tower::ServiceExt;

mod closed_registration;
mod discovery;
mod id_token_expiry;
mod mac_race;
mod session_mac_race;
mod subject_match;

#[derive(Default)]
struct BrowserCookies(HashMap<String, (String, u64, String)>);

impl BrowserCookies {
    fn receive(&mut self, response: &axum::response::Response, now: u64) {
        for value in response.headers().get_all(header::SET_COOKIE) {
            let raw = value.to_str().unwrap();
            let (name, value) = raw.split(';').next().unwrap().split_once('=').unwrap();
            let max_age: u64 = raw
                .split(';')
                .find_map(|part| part.trim().strip_prefix("Max-Age="))
                .unwrap()
                .parse()
                .unwrap();
            let path = raw
                .split(';')
                .find_map(|part| part.trim().strip_prefix("Path="))
                .unwrap_or("/");
            self.0
                .insert(name.into(), (value.into(), now + max_age, path.into()));
        }
    }

    fn header(&self, now: u64, request_path: &str) -> String {
        self.0
            .iter()
            .filter(|(_, (_, expires, path))| {
                *expires > now
                    && (request_path == path
                        || request_path.starts_with(&format!("{}/", path.trim_end_matches('/'))))
            })
            .map(|(name, (value, _, _))| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

async fn oidc_app() -> (tempfile::TempDir, ApiState, Router) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='OIDC Test'\nbase_url='https://sakka.test'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut app = crate::serve::test_app_state(tmp.path(), pool).await;
    app.is_https = true;
    app.oidc_providers = vec![crate::serve::OidcProviderMeta {
        name: "test".into(),
        display_name: "Test".into(),
        client_id: "client".into(),
        client_secret: Zeroizing::new("secret".into()),
        auth_url: "https://provider.test/authorize".into(),
        token_url: "http://127.0.0.1:1/token".into(),
        userinfo_url: "http://127.0.0.1:1/userinfo".into(),
        scopes: vec!["openid".into()],
        issuer: None,
    }];
    let state = Arc::new(app);
    let router = oidc_router(state.clone());
    (tmp, state, router)
}

fn oidc_router(state: ApiState) -> Router {
    oidc_router_for_ip(state, "127.0.0.1")
}

fn oidc_router_for_ip(state: ApiState, ip: &str) -> Router {
    Router::new()
        .route("/api/auth/oidc/start/{name}", get(start))
        .route("/api/auth/oidc/callback", get(callback))
        .route("/api/auth/oidc/exchange", post(exchange))
        .layer(Extension(ClientIp(Some(ip.into()))))
        .layer(crate::api::origin_from(ip))
        .with_state(state)
}

#[tokio::test]
async fn saturated_oidc_store_admits_a_fresh_source() {
    let (_tmp, state, _) = oidc_app().await;
    let victim = oidc_router_for_ip(state.clone(), "198.51.100.9");
    let mut admitted = 0;
    let mut denied = 0;
    for source in 1..=25 {
        let attacker = oidc_router_for_ip(state.clone(), &format!("203.0.113.{source}"));
        for _ in 0..10 {
            let response = start_request(&attacker, &BrowserCookies::default(), 0).await;
            let location = response.headers()[header::LOCATION].to_str().unwrap();
            if location.starts_with("https://provider.test/") {
                admitted += 1;
            } else if location == "/_kanri/login?oidc_error=too_many_requests" {
                denied += 1;
            } else {
                panic!("unexpected OIDC redirect: {location}");
            }
        }
    }
    let response = start_request(&victim, &BrowserCookies::default(), 0).await;
    let location = response.headers()[header::LOCATION].to_str().unwrap();
    println!(
        "attacker OIDC flows accepted: {admitted}; denied: {denied}; victim redirect: {location}"
    );
    assert_eq!((admitted, denied), (200, 50));
    assert!(location.starts_with("https://provider.test/"));
    assert_eq!(state.oidc_states.lock().await.len(), 200);
}

#[tokio::test]
async fn one_oidc_account_cannot_exhaust_exchange_codes_for_another() {
    let (_tmp, state, _) = oidc_app().await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    state.oidc_providers[0].token_url = format!("{provider_url}/token");
    state.oidc_providers[0].userinfo_url = format!("{provider_url}/userinfo");
    let provider = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/token",
                    post(|body: axum::body::Bytes| async move {
                        let fields: HashMap<String, String> =
                            url::form_urlencoded::parse(&body).into_owned().collect();
                        Json(serde_json::json!({"access_token": fields["code"]}))
                    }),
                )
                .route(
                    "/userinfo",
                    get(|headers: axum::http::HeaderMap| async move {
                        let token = headers[header::AUTHORIZATION]
                            .to_str()
                            .unwrap()
                            .strip_prefix("Bearer ")
                            .unwrap()
                            .to_string();
                        Json(serde_json::json!({
                            "sub": token,
                            "preferred_username": format!("oidc-{token}")
                        }))
                    }),
                ),
        )
        .await
        .unwrap();
    });
    let state = Arc::new(state);
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let router = oidc_router(state.clone());

    async fn complete_flow(router: &Router, code: &str) -> String {
        let mut cookies = BrowserCookies::default();
        let start = start_request(router, &cookies, 0).await;
        let key = authorization_state(&start);
        cookies.receive(&start, 0);
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/auth/oidc/callback?code={code}&state={key}"))
                    .header(header::COOKIE, cookies.header(1, "/api/auth/oidc/callback"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .to_string()
    }

    for index in 0..200 {
        let location = complete_flow(&router, "attacker").await;
        assert!(
            location.starts_with("/_kanri/login?oidc_code="),
            "attacker callback {index}: {location}"
        );
    }
    let victim = complete_flow(&router, "victim").await;
    println!("victim OIDC callback after 200 attacker exchange codes: {victim}");
    assert!(
        victim.starts_with("/_kanri/login?oidc_code="),
        "one account exhausted the shared OIDC exchange-code store"
    );
    let victim_id = sakka_db::users::find_by_username(&state.pool, "oidc-victim")
        .await
        .unwrap()
        .unwrap()
        .id;
    let pending = state.oidc_exchange_codes.lock().await;
    assert!(
        pending
            .values()
            .filter(|pending| pending.user_id != victim_id)
            .count()
            <= 8
    );
    assert_eq!(
        pending
            .values()
            .filter(|pending| pending.user_id == victim_id)
            .count(),
        1
    );
    provider.abort();
}

#[tokio::test]
async fn denied_oidc_login_does_not_create_a_local_account() {
    let (_tmp, state, _) = oidc_app().await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    state.oidc_providers[0].token_url = format!("{provider_url}/token");
    state.oidc_providers[0].userinfo_url = format!("{provider_url}/userinfo");
    let provider = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/token",
                    post(|| async { Json(serde_json::json!({"access_token": "attacker"})) }),
                )
                .route(
                    "/userinfo",
                    get(|| async {
                        Json(serde_json::json!({
                            "sub": "attacker",
                            "preferred_username": "oidc-attacker"
                        }))
                    }),
                ),
        )
        .await
        .unwrap();
    });
    let state = Arc::new(state);
    let mac = serde_json::from_value(serde_json::json!({
        "roles": {"user": {"wan": {"allowed": false}}}
    }))
    .unwrap();
    sakka_db::mac::save_config(&state.pool, &mac).await.unwrap();

    let router = oidc_router_for_ip(state.clone(), "203.0.113.5");
    let mut cookies = BrowserCookies::default();
    let start = start_request(&router, &cookies, 0).await;
    let key = authorization_state(&start);
    cookies.receive(&start, 0);
    let callback = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/auth/oidc/callback?code=attacker&state={key}"))
                .header(header::COOKIE, cookies.header(1, "/api/auth/oidc/callback"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let location = callback.headers()[header::LOCATION].to_str().unwrap();
    assert_eq!(location, "/_kanri/login?oidc_error=zone_denied");
    let account = sakka_db::users::find_by_username(&state.pool, "oidc-attacker")
        .await
        .unwrap();
    println!("MAC-denied OIDC account exists: {}", account.is_some());
    assert!(account.is_none(), "a denied login planted a local account");

    let required = serde_json::from_value(serde_json::json!({
        "roles": {"user": {"wan": {"mfa": "required"}}}
    }))
    .unwrap();
    sakka_db::mac::save_config(&state.pool, &required)
        .await
        .unwrap();
    let start = start_request(&router, &BrowserCookies::default(), 0).await;
    let key = authorization_state(&start);
    let mut cookies = BrowserCookies::default();
    cookies.receive(&start, 0);
    let callback = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/auth/oidc/callback?code=attacker&state={key}"))
                .header(header::COOKIE, cookies.header(1, "/api/auth/oidc/callback"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        callback.headers()[header::LOCATION].to_str().unwrap(),
        "/_kanri/login?oidc_error=mfa_required"
    );
    assert!(
        sakka_db::users::find_by_username(&state.pool, "oidc-attacker")
            .await
            .unwrap()
            .is_none(),
        "an MFA-blocked login planted a local account"
    );
    sakka_db::settings::set(&state.pool, sakka_db::settings::MAC_CONFIG, "{")
        .await
        .unwrap();
    let mut cookies = BrowserCookies::default();
    let start = start_request(&router, &cookies, 0).await;
    let key = authorization_state(&start);
    cookies.receive(&start, 0);
    let callback = router
        .oneshot(
            Request::builder()
                .uri(format!("/api/auth/oidc/callback?code=attacker&state={key}"))
                .header(header::COOKIE, cookies.header(1, "/api/auth/oidc/callback"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        callback.headers()[header::LOCATION],
        "/_kanri/login?oidc_error=server_error"
    );
    assert!(
        sakka_db::users::find_by_username(&state.pool, "oidc-attacker")
            .await
            .unwrap()
            .is_none(),
        "an unreadable MAC policy must not create an OIDC account"
    );
    provider.abort();
}

#[tokio::test]
async fn stalled_oidc_token_endpoint_cannot_hold_a_callback_indefinitely() {
    let (_tmp, state, _) = oidc_app().await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    state.oidc_providers[0].token_url = format!("{provider_url}/token");
    let received = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_request = received.clone();
    let provider = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/token",
                post(move || {
                    let saw_request = saw_request.clone();
                    async move {
                        saw_request.store(true, std::sync::atomic::Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_secs(20)).await;
                        Json(serde_json::json!({"access_token": "attacker"}))
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let router = oidc_router(Arc::new(state));
    let mut cookies = BrowserCookies::default();
    let started = start_request(&router, &cookies, 0).await;
    let key = authorization_state(&started);
    cookies.receive(&started, 0);
    let response = tokio::time::timeout(
        Duration::from_secs(7),
        router.clone().oneshot(
            Request::builder()
                .uri(format!("/api/auth/oidc/callback?code=attacker&state={key}"))
                .header(header::COOKIE, cookies.header(1, "/api/auth/oidc/callback"))
                .body(Body::empty())
                .unwrap(),
        ),
    )
    .await
    .expect("an unresponsive provider held the unauthenticated callback past 7 seconds")
    .unwrap();
    println!(
        "stalled provider callback redirect: {}",
        response.headers()[header::LOCATION].to_str().unwrap()
    );
    assert!(received.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(
        response.headers()[header::LOCATION].to_str().unwrap(),
        "/_kanri/login?oidc_error=token_exchange_failed"
    );
    provider.abort();
}

async fn start_request(
    router: &Router,
    cookies: &BrowserCookies,
    now: u64,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/oidc/start/test")
                .header(
                    header::COOKIE,
                    cookies.header(now, "/api/auth/oidc/start/test"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

fn authorization_state(response: &axum::response::Response) -> String {
    let url = url::Url::parse(response.headers()[header::LOCATION].to_str().unwrap()).unwrap();
    url.query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned()
}

async fn exchange_request(router: &Router, code: &str, cookie: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/oidc/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, cookie)
                .body(Body::from(serde_json::json!({"code": code}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn parallel_starts_preserve_each_flows_exchange_binding() {
    let (_tmp, state, router) = oidc_app().await;
    let uid = sakka_db::users::create(
        &state.pool,
        "parallel-user",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::oidc::link(&state.pool, uid, "test", "parallel-subject")
        .await
        .unwrap();
    let mut cookies = BrowserCookies::default();
    let first = start_request(&router, &cookies, 0).await;
    let first_state = authorization_state(&first);
    cookies.receive(&first, 0);
    let second = start_request(&router, &cookies, 1).await;
    let second_state = authorization_state(&second);
    cookies.receive(&second, 1);
    for (code, key) in [
        ("first-exchange", first_state),
        ("second-exchange", second_state),
    ] {
        let binding = state
            .oidc_states
            .lock()
            .await
            .get(&key)
            .unwrap()
            .0
            .browser_bind
            .clone();
        state.oidc_exchange_codes.lock().await.insert(
            code.into(),
            OidcExchange {
                user_id: uid,
                access_revision: 0,
                provider: "test".into(),
                subject: "parallel-subject".into(),
                created_at: Instant::now(),
                browser_bind: binding,
            },
        );
        let response =
            exchange_request(&router, code, &cookies.header(2, "/api/auth/oidc/exchange")).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "later starts must not invalidate earlier flows"
        );
        cookies.receive(&response, 2);
    }
}

#[tokio::test]
async fn callback_without_binding_does_not_consume_flow() {
    let (_tmp, state, router) = oidc_app().await;
    let response = start_request(&router, &BrowserCookies::default(), 0).await;
    let key = authorization_state(&response);
    let mut other_browser = BrowserCookies::default();
    let other_start = start_request(&router, &other_browser, 0).await;
    other_browser.receive(&other_start, 0);
    for cookie in [
        String::new(),
        other_browser.header(1, "/api/auth/oidc/callback"),
    ] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/auth/oidc/callback?code=provider-code&state={key}"
                    ))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            state.oidc_states.lock().await.contains_key(&key),
            "unbound callbacks must not consume valid state"
        );
        assert_eq!(
            response.headers()[header::LOCATION],
            "/_kanri/login?oidc_error=browser_binding"
        );
    }
}

#[tokio::test]
async fn late_callback_keeps_binding_for_the_whole_exchange_window() {
    let (tmp, state, _) = oidc_app().await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    state.oidc_providers[0].token_url = format!("{provider_url}/token");
    state.oidc_providers[0].userinfo_url = format!("{provider_url}/userinfo");
    let provider = tokio::spawn(async move {
        axum::serve(listener, Router::new()
            .route("/token", post(|| async { Json(serde_json::json!({"access_token":"local-provider-token"})) }))
            .route("/userinfo", get(|| async { Json(serde_json::json!({"sub":"late-callback", "preferred_username":"late-user"})) })))
            .await.unwrap();
    });
    let state = Arc::new(state);
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let router = oidc_router(state.clone());
    let mut cookies = BrowserCookies::default();
    let started = start_request(&router, &cookies, 0).await;
    let key = authorization_state(&started);
    cookies.receive(&started, 0);
    state.oidc_states.lock().await.get_mut(&key).unwrap().1 =
        Instant::now() - Duration::from_secs(299);
    let completed = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/auth/oidc/callback?code=provider-code&state={key}"
                ))
                .header(
                    header::COOKIE,
                    cookies.header(299, "/api/auth/oidc/callback"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let destination = completed.headers()[header::LOCATION].to_str().unwrap();
    let code = destination
        .strip_prefix("/_kanri/login?oidc_code=")
        .expect(destination)
        .to_owned();
    // A callback beginning at 299s may finish later while provider I/O runs.
    // Applying its response at 330s must grant the complete 60s exchange window.
    cookies.receive(&completed, 330);
    state
        .oidc_exchange_codes
        .lock()
        .await
        .get_mut(&code)
        .unwrap()
        .created_at = Instant::now() - Duration::from_secs(59);
    let exchanged = exchange_request(
        &router,
        &code,
        &cookies.header(389, "/api/auth/oidc/exchange"),
    )
    .await;
    assert_eq!(
        exchanged.status(),
        StatusCode::OK,
        "valid late callbacks must remain redeemable for 60 seconds"
    );
    provider.abort();
    drop(tmp);
}

#[tokio::test]
async fn abandoned_browser_flows_have_a_bounded_cookie_count() {
    let (_tmp, state, router) = oidc_app().await;
    let mut cookies = BrowserCookies::default();
    for now in 0..8 {
        let response = start_request(&router, &cookies, now).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        cookies.receive(&response, now);
    }
    let limited = start_request(&router, &cookies, 8).await;
    assert_eq!(
        limited.headers()[header::LOCATION],
        "/_kanri/login?oidc_error=too_many_requests"
    );
    assert!(limited.headers().get(header::SET_COOKIE).is_none());
    // The cookie jar's simulated clock and the server's Instant are separate.
    // Age the pending flows too before testing natural expiry.
    for (_, created_at) in state.oidc_states.lock().await.values_mut() {
        *created_at = Instant::now() - OIDC_FLOW_TTL - Duration::from_secs(1);
    }
    let retry = start_request(&router, &cookies, 361).await;
    assert!(
        retry.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .starts_with("https://provider.test/authorize?")
    );
}

#[tokio::test]
async fn provider_cancellation_clears_only_its_own_binding() {
    let (_tmp, state, router) = oidc_app().await;
    let mut cookies = BrowserCookies::default();
    let first = start_request(&router, &cookies, 0).await;
    let first_state = authorization_state(&first);
    cookies.receive(&first, 0);
    let second = start_request(&router, &cookies, 1).await;
    let second_state = authorization_state(&second);
    cookies.receive(&second, 1);
    let cancelled = router
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/auth/oidc/callback?error=access_denied&state={first_state}"
                ))
                .header(header::COOKIE, cookies.header(2, "/api/auth/oidc/exchange"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        cancelled.headers()[header::LOCATION],
        "/_kanri/login?oidc_error=access_denied"
    );
    cookies.receive(&cancelled, 2);
    assert_eq!(
        cookies.header(2, "/api/auth/oidc/exchange"),
        second.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
    );
    let flows = state.oidc_states.lock().await;
    assert!(!flows.contains_key(&first_state));
    assert!(flows.contains_key(&second_state));
}

#[tokio::test]
async fn expired_callback_cannot_create_an_exchange_code() {
    let (_tmp, state, router) = oidc_app().await;
    let mut cookies = BrowserCookies::default();
    let started = start_request(&router, &cookies, 0).await;
    let key = authorization_state(&started);
    cookies.receive(&started, 0);
    state.oidc_states.lock().await.get_mut(&key).unwrap().1 =
        Instant::now() - Duration::from_secs(301);
    let response = router
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/auth/oidc/callback?code=provider-code&state={key}"
                ))
                .header(
                    header::COOKIE,
                    cookies.header(301, "/api/auth/oidc/callback"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.headers()[header::LOCATION],
        "/_kanri/login?oidc_error=state_expired"
    );
    assert!(state.oidc_exchange_codes.lock().await.is_empty());
}

#[test]
fn flow_cookies_keep_browser_security_attributes() {
    let https = oidc_bind_cookie("BIND", true, OIDC_FLOW_TTL + OIDC_EXCHANGE_TTL);
    assert!(https.starts_with("__Host-sakka_oidc_bind_"));
    for attribute in ["HttpOnly", "SameSite=Lax", "Path=/", "Secure"] {
        assert!(
            https.split(';').any(|part| part.trim() == attribute),
            "missing {attribute}"
        );
    }
    assert!(!https.contains("Domain="));
    let (secure_pair, _) = https.split_once(';').unwrap();
    assert!(exchange_binding_ok("BIND", Some(secure_pair), true));
    let legacy_pair = secure_pair.strip_prefix("__Host-").unwrap();
    assert!(!exchange_binding_ok("BIND", Some(legacy_pair), true));
    let http = oidc_bind_cookie("BIND", false, OIDC_FLOW_TTL + OIDC_EXCHANGE_TTL);
    assert!(!http.split(';').any(|part| part.trim() == "Secure"));
}
