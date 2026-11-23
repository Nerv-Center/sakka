use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode};
use tower::ServiceExt;

fn request(method: Method, path: &str, ip: IpAddr) -> Request<Body> {
    static NEXT_USERNAME: AtomicUsize = AtomicUsize::new(0);
    let username = format!(
        "unknown-quota-{}",
        NEXT_USERNAME.fetch_add(1, Ordering::Relaxed)
    );
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({"username": username, "password": "wrong"}).to_string(),
        ))
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(ip, 39412)));
    request
        .extensions_mut()
        .insert(crate::api::ClientIp(Some(ip.to_string())));
    request
        .extensions_mut()
        .insert(crate::api::origin_from(&ip.to_string()).0);
    request
}

async fn routers() -> (tempfile::TempDir, sakka_db::Pool, Router, Router) {
    let dir = tempfile::tempdir().unwrap();
    let first = sakka_db::test_support::concurrent_pool(dir.path()).await;
    let second = sakka_db::test_support::reopen(&first, dir.path()).await;
    let state_a = Arc::new(crate::serve::test_app_state(dir.path(), first.clone()).await);
    let state_b = Arc::new(crate::serve::test_app_state(dir.path(), second).await);
    (
        dir,
        first,
        crate::api::routes::router_with_auth_quota_burst(state_a, 10),
        crate::api::routes::router_with_auth_quota_burst(state_b, 10),
    )
}

#[tokio::test]
async fn second_router_cannot_spend_exhausted_password_budget() {
    let (_dir, _pool, first, second) = routers().await;
    let ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 17));
    for _ in 0..10 {
        let response = first
            .clone()
            .oneshot(request(Method::POST, "/auth/login", ip))
            .await
            .unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{}",
            String::from_utf8_lossy(&body)
        );
    }
    let denied = second
        .clone()
        .oneshot(request(Method::POST, "/auth/login", ip))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(denied.headers()["cache-control"], "no-store");
    assert!(denied.headers().contains_key("retry-after"));
    assert!(denied.headers().contains_key("x-ratelimit-after"));
    let other = second
        .oneshot(request(
            Method::POST,
            "/auth/login",
            IpAddr::V4(Ipv4Addr::new(198, 51, 100, 18)),
        ))
        .await
        .unwrap();
    assert_eq!(other.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn every_anonymous_auth_route_group_spends_shared_budget() {
    let (_dir, _pool, first, second) = routers().await;
    let ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 27));
    for _ in 0..10 {
        let response = first
            .clone()
            .oneshot(request(Method::POST, "/auth/login", ip))
            .await
            .unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{}",
            String::from_utf8_lossy(&body)
        );
    }
    for (method, path) in [
        (Method::POST, "/auth/register"),
        (Method::POST, "/auth/totp/verify"),
        (Method::POST, "/auth/passkey/authenticate/start"),
        (Method::POST, "/auth/passkey/authenticate/finish"),
        (Method::GET, "/auth/oidc/start/missing"),
        (Method::GET, "/auth/oidc/callback"),
        (Method::POST, "/auth/oidc/exchange"),
    ] {
        assert_eq!(
            second
                .clone()
                .oneshot(request(method, path, ip))
                .await
                .unwrap()
                .status(),
            StatusCode::TOO_MANY_REQUESTS,
            "{path} missed the shared auth gate"
        );
    }
}

#[tokio::test]
async fn quota_database_error_fails_closed() {
    let (_dir, pool, first, _) = routers().await;
    sqlx::query("DROP TABLE auth_quota")
        .execute(&pool)
        .await
        .unwrap();
    let ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 37));
    let denied = first
        .oneshot(request(Method::POST, "/auth/login", ip))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(denied.headers()["cache-control"], "no-store");
}
