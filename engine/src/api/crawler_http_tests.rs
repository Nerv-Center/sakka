//! Regression coverage for crawler enforcement on public content APIs.
use super::*;
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use sakka_security::crawlers::{CrawlerFlags, CrawlerPolicy};
use tower::ServiceExt;

async fn state(tmp: &std::path::Path) -> Arc<AppState> {
    let state = rbac_http_test::make_state(tmp).await;
    rbac_http_test::seed_space(&state.pool, tmp, "example", "public").await;
    std::fs::write(
        tmp.join("content/example/general/hello.typ"),
        "---\ntitle = \"Hello\"\ndate = \"2026-09-19\"\ndraft = false\n---\nPublic source body",
    )
    .unwrap();
    state.crawler_cache.write().await.flags = CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
    state
}

fn request(path: &str, agent: &str, cookie: Option<&str>) -> Request<Body> {
    let mut req = Request::builder().uri(path).header("user-agent", agent);
    if let Some(cookie) = cookie {
        req = req.header("cookie", cookie);
    }
    let mut req = req.body(Body::empty()).unwrap();
    req.extensions_mut().insert(ConnectInfo(
        "203.0.113.20:1234".parse::<std::net::SocketAddr>().unwrap(),
    ));
    req
}

#[tokio::test]
async fn known_crawler_cannot_read_public_post_source_or_lists() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    let app = router(state);
    for path in [
        "/posts",
        "/spaces",
        "/spaces/example",
        "/spaces/example/categories",
        "/spaces/example/general/posts",
        "/spaces/example/general/posts/hello",
        "/tags",
    ] {
        let response = app
            .clone()
            .oneshot(request(path, "GPTBot/1.4", None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn trapped_ip_cannot_read_public_content_with_a_browser_user_agent() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    state
        .crawler_cache
        .write()
        .await
        .honeypot_ips
        .insert("203.0.113.20".into());
    let app = router(state);
    for path in ["/posts", "/spaces/example/general/posts/hello"] {
        let response = app
            .clone()
            .oneshot(request(path, "Mozilla/5.0", None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn verified_session_preserves_editor_reads_but_fake_cookie_does_not() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    let (_, token) =
        rbac_http_test::create_test_user(&state.pool, "editor", sakka_db::users::Role::Admin).await;
    state
        .crawler_cache
        .write()
        .await
        .honeypot_ips
        .insert("203.0.113.20".into());
    let app = router(state);
    let path = "/spaces/example/general/posts/hello";
    let response = app
        .clone()
        .oneshot(request(
            path,
            "GPTBot/1.4",
            Some(&format!("sakka_session={token}")),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|h| h.to_str().ok()),
        Some("private, no-store")
    );
    let body = axum::body::to_bytes(response.into_body(), 100_000)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&body).contains("Public source body"));
    let fake = app
        .oneshot(request(path, "GPTBot/1.4", Some("sakka_session=forged")))
        .await
        .unwrap();
    assert_eq!(fake.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn open_policy_and_control_endpoints_remain_accessible() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    let app = router(state.clone());
    assert_eq!(
        app.clone()
            .oneshot(request("/health", "GPTBot/1.4", None))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    state.crawler_cache.write().await.flags = CrawlerFlags::from_policy(CrawlerPolicy::Open);
    assert_eq!(
        app.oneshot(request(
            "/spaces/example/general/posts/hello",
            "GPTBot/1.4",
            None
        ))
        .await
        .unwrap()
        .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn crawler_unblock_removes_cached_ban_immediately() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    let (_, token) =
        rbac_http_test::create_test_user(&state.pool, "admin", sakka_db::users::Role::Admin).await;
    let ip = "203.0.113.20";
    sakka_db::honeypot::record_hit(&state.pool, ip, "bot")
        .await
        .unwrap();
    state
        .crawler_cache
        .write()
        .await
        .honeypot_ips
        .insert(ip.into());
    let app = router(state.clone());
    let mut req = request(
        &format!("/admin/honeypot/{ip}"),
        "Mozilla/5.0",
        Some(&format!("sakka_session={token}")),
    );
    *req.method_mut() = axum::http::Method::DELETE;
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(!state.crawler_cache.read().await.honeypot_ips.contains(ip));
    assert_eq!(
        app.oneshot(request(
            "/spaces/example/general/posts/hello",
            "Mozilla/5.0",
            None
        ))
        .await
        .unwrap()
        .status(),
        StatusCode::OK
    );
}
