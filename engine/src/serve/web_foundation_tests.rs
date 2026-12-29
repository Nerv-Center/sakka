//! Characterize reusable HTTP boundaries through the existing Sakka consumer.

use std::sync::Arc;

use axum::{
    body::Body,
    http::{HeaderName, HeaderValue, Method, Request, StatusCode, header},
    response::Response,
};
use tower::ServiceExt;

use crate::api::{auth, client_ip::TrustedProxies};
use crate::serve::{AppState, SessionCache, test_app_state};

async fn fixture() -> (Arc<AppState>, String, i64, tempfile::TempDir) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let hash = auth::hash_password("boundary-test-password").unwrap();
    let user_id =
        sakka_db::users::create(&pool, "boundary-user", &hash, sakka_db::users::Role::User)
            .await
            .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, user_id, 604800)
        .await
        .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("boundary-global-token").unwrap()),
        dev_mode: false,
        public_base_url: "https://site.example".into(),
        ..test_app_state(tmp.path(), pool).await
    });
    (state, token, user_id, tmp)
}

fn cookie_request(method: Method, path: &str, token: &str, origin: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", format!("sakka_session={token}"))
        .header("origin", origin)
        .body(Body::empty())
        .unwrap()
}

#[test]
fn direct_proxy_header_does_not_change_identity() {
    let proxies = TrustedProxies::from_strings(&["10.0.0.0/8".into()]);
    let direct = "192.0.2.7".parse().unwrap();
    assert_eq!(proxies.real_client_ip(direct, Some("127.0.0.1")), direct);
    assert_eq!(
        proxies.real_client_ip("10.0.0.1".parse().unwrap(), Some("127.0.0.1, 192.0.2.7")),
        direct,
    );
}

#[tokio::test]
async fn same_origin_cookie_write_is_allowed() {
    let (state, token, _, _tmp) = fixture().await;
    let app = crate::api::router(state);
    let response = app
        .clone()
        .oneshot(cookie_request(
            Method::POST,
            "/auth/logout",
            &token,
            "https://site.example",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = app
        .oneshot(cookie_request(
            Method::GET,
            "/auth/me",
            &token,
            "https://site.example",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn cross_origin_cookie_write_is_denied() {
    let (state, token, _, _tmp) = fixture().await;
    let app = crate::api::router(state);
    let response = app
        .clone()
        .oneshot(cookie_request(
            Method::POST,
            "/auth/logout",
            &token,
            "https://foreign.example",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = app
        .oneshot(cookie_request(
            Method::GET,
            "/auth/me",
            &token,
            "https://site.example",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn machine_token_cannot_enter_user_routes() {
    let (state, _, user_id, _tmp) = fixture().await;
    for (raw, scope) in [("boundary-worker", "baitai"), ("boundary-user", "user")] {
        sakka_db::api_tokens::create(
            &state.pool,
            user_id,
            scope,
            &auth::sha256_hex(raw),
            scope,
            None,
        )
        .await
        .unwrap();
    }
    let app = crate::api::router(state);
    for (raw, expected) in [
        ("boundary-worker", StatusCode::UNAUTHORIZED),
        ("boundary-user", StatusCode::OK),
    ] {
        let request = Request::builder()
            .uri("/auth/me")
            .header("authorization", format!("Bearer {raw}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            expected
        );
    }
}

#[tokio::test]
async fn revoked_session_cannot_reenter_cache() {
    let cache = SessionCache::new();
    let (_, generation) = cache.get_with_generation("token-hash").await;
    cache.invalidate("token-hash").await;
    let user = sakka_auth::AuthUser {
        id: 7,
        username: "test".into(),
        role: "user".into(),
    };
    assert!(
        !cache
            .insert_if_current("token-hash".into(), user, generation)
            .await
    );
    assert!(cache.get("token-hash").await.is_none());
}

#[test]
fn handler_csp_is_preserved_on_outer_response() {
    let mut response = Response::new(Body::empty());
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'"),
    );
    response
        .headers_mut()
        .insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    super::policy::apply_security_headers(
        &mut response,
        &[
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'self'"),
            ),
            (
                HeaderName::from_static("referrer-policy"),
                HeaderValue::from_static("same-origin"),
            ),
            (
                HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            ),
        ]
        .into_iter()
        .collect(),
    );
    assert_eq!(
        response.headers()[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'"
    );
    assert_eq!(response.headers()["referrer-policy"], "no-referrer");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
}

#[test]
fn browser_session_cookie_keeps_host_isolation_and_flags() {
    let secure = auth::session_cookie_text("test-token", true);
    assert!(secure.starts_with("__Host-sakka_session="));
    for attribute in [
        "HttpOnly",
        "SameSite=Strict",
        "Path=/",
        "Secure",
        "Max-Age=604800",
    ] {
        assert!(
            secure.split("; ").any(|value| value == attribute),
            "{secure}"
        );
    }
    assert!(!secure.contains("Domain="));
    let local = auth::session_cookie_text("test-token", false);
    assert!(local.starts_with("sakka_session="));
    assert!(!local.contains("Secure"));
}

#[tokio::test]
async fn cookie_identity_takes_precedence_over_bearer_identity() {
    let (state, token, _, _tmp) = fixture().await;
    let mut request = cookie_request(Method::GET, "/auth/me", &token, "https://site.example");
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer boundary-global-token"),
    );
    request.extensions_mut().insert(crate::api::local_peer());
    let response = crate::api::router(state).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 65536)
        .await
        .unwrap();
    let user: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(user["username"], "boundary-user");
}

#[tokio::test]
async fn two_server_instances_keep_their_proxy_identity_separate() {
    use axum::{Extension, Router, extract::ConnectInfo, routing::get};
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    for (rows, expected) in [
        (vec!["10.0.0.0/8".into()], "192.0.2.7"),
        (vec![], "10.0.0.1"),
    ] {
        let state = Arc::new(AppState {
            trusted_proxies: Arc::new(TrustedProxies::from_strings(&rows)),
            ..test_app_state(tmp.path(), pool.clone()).await
        });
        let app = crate::api::apply_global_limits(
            Router::new().route(
                "/ip",
                get(|Extension(ip): Extension<crate::api::ClientIp>| async move { ip.0.unwrap() }),
            ),
            state,
        );
        let mut request = Request::builder()
            .uri("/ip")
            .header("x-forwarded-for", "192.0.2.7")
            .body(Body::empty())
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(
            "10.0.0.1:8123".parse::<std::net::SocketAddr>().unwrap(),
        ));
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 256)
            .await
            .unwrap();
        assert_eq!(std::str::from_utf8(&bytes).unwrap(), expected);
    }
}

#[tokio::test]
async fn originless_cookie_script_does_not_require_a_configured_browser_origin() {
    let (mut state, token, _, _tmp) = fixture().await;
    Arc::get_mut(&mut state).unwrap().public_base_url.clear();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/auth/logout")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::empty())
        .unwrap();
    let response = crate::api::router(state).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn shared_outer_runtime_headers_cover_a_sakka_firewall_rejection() {
    use axum::{
        Router,
        extract::ConnectInfo,
        http::{HeaderMap, HeaderValue},
        routing::get,
    };
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(test_app_state(tmp.path(), pool).await);
    *state.firewall_cache.write().await =
        sakka_db::firewall::FirewallSnapshot::from_lists(&[], &["192.0.2.9".into()]);
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    let app = crate::serve::web_config::outer(
        Router::new().route("/reader", get(|| async { "reader" })),
        state,
        headers,
        Vec::new(),
        &Default::default(),
    )
    .into_router();
    let request = Request::builder()
        .uri("/reader")
        .extension(ConnectInfo(
            "192.0.2.9:4311".parse::<std::net::SocketAddr>().unwrap(),
        ))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
}

#[tokio::test]
async fn a_request_that_is_no_upload_still_ends_after_30_seconds() {
    let (state, _, _, _tmp) = fixture().await;
    let app = crate::api::apply_global_limits(
        axum::Router::new().fallback(|| async { std::future::pending::<StatusCode>().await }),
        state,
    );
    tokio::time::pause();
    for (method, path) in [
        (Method::GET, "/reader"),
        (Method::GET, "/api/media"),
        (Method::HEAD, "/api/media"),
        (Method::PUT, "/api/media"),
        (Method::POST, "/media"),
        (Method::POST, "/api/media/"),
        (Method::POST, "/api/media/x"),
        (Method::POST, "/api//media"),
        (Method::POST, "/api/medi%61"),
        (Method::POST, "/api/Media"),
        (Method::POST, "/api/api/media"),
    ] {
        let request = Request::builder()
            .method(method.clone())
            .uri(path)
            .extension(crate::api::local_peer())
            .body(Body::empty())
            .unwrap();
        let started = tokio::time::Instant::now();
        let response = crate::hang_guard::ending(app.clone().oneshot(request))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::GATEWAY_TIMEOUT,
            "{method} {path}"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(31),
            "{method} {path}"
        );
    }
}

#[tokio::test]
async fn work_on_stored_files_is_answered_late_except_during_a_shutdown() {
    use sakka_db::test_support::HANG_LIMIT;
    use std::time::Duration;
    let (state, _, _, _tmp) = fixture().await;
    let reached = Arc::new(tokio::sync::Semaphore::new(0));
    let handler = {
        let reached = reached.clone();
        move || {
            let reached = reached.clone();
            async move {
                reached.add_permits(1);
                std::future::pending::<StatusCode>().await
            }
        }
    };
    let app = crate::api::apply_global_limits(axum::Router::new().fallback(handler), state.clone());
    let mut requests = Vec::new();
    for (method, path) in [
        (Method::DELETE, "/api/media/news/clip.mov"),
        (Method::POST, "/api/admin/media/bulk-delete"),
        (Method::POST, "/api/admin/media/bulk-move"),
        (Method::POST, "/api/admin/media/move"),
        (Method::POST, "/api/admin/media/migrate"),
        (Method::POST, "/api/admin/media/download-zip"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .extension(crate::api::local_peer())
            .body(Body::empty())
            .unwrap();
        requests.push((path, tokio::spawn(app.clone().oneshot(request))));
    }
    let all = reached.acquire_many(requests.len() as u32);
    drop(
        tokio::time::timeout(HANG_LIMIT, all)
            .await
            .unwrap()
            .unwrap(),
    );
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    for (path, request) in &requests {
        assert!(!request.is_finished(), "{path}");
    }

    let stopping = tokio::time::Instant::now();
    state.upload_stop.send_replace(true);
    for (path, request) in requests {
        let response = crate::hang_guard::ending(request).await.unwrap().unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
    }
    let waited = stopping.elapsed();
    assert!(waited >= Duration::from_secs(30), "{waited:?}");
    assert!(waited < Duration::from_secs(31), "{waited:?}");
}

#[tokio::test]
async fn shared_route_manifest_preserves_sakkas_head_and_unknown_method_boundary() {
    let (state, token, _, _tmp) = fixture().await;
    let app = crate::api::router(state);
    for (method, path, expected) in [
        (Method::HEAD, "/health", StatusCode::OK),
        (Method::HEAD, "/auth/me", StatusCode::FORBIDDEN),
        (Method::POST, "/health", StatusCode::UNAUTHORIZED),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            expected
        );
    }
}

mod build_lock;
mod connections;
mod native;
