//! Observation mode must remain read-only with respect to visitor access.
use super::*;
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use tower::ServiceExt;

async fn state(tmp: &std::path::Path) -> Arc<AppState> {
    let state = rbac_http_test::make_state(tmp).await;
    rbac_http_test::seed_space(&state.pool, tmp, "example", "public").await;
    std::fs::write(
        tmp.join("content/example/general/hello.typ"),
        "---\ntitle = \"Hello\"\ndate = \"2026-09-20\"\ndraft = false\n---\nPublic source body",
    )
    .unwrap();
    state
}
fn request(
    method: &str,
    path: &str,
    token: Option<&str>,
    body: serde_json::Value,
) -> Request<Body> {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("user-agent", "Mozilla/5.0")
        .header("content-type", "application/json");
    if let Some(token) = token {
        req = req.header("cookie", format!("sakka_session={token}"));
    }
    let mut req = req
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(serde_json::to_vec(&body).unwrap())
        })
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(
        "203.0.113.20:1234".parse::<std::net::SocketAddr>().unwrap(),
    ));
    req
}
async fn json(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 100_000)
            .await
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn crawler_observation_status_is_admin_only_and_reports_observe_by_default() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    let (_, admin) =
        rbac_http_test::create_test_user(&state.pool, "admin", sakka_db::users::Role::Admin).await;
    let (_, reader) =
        rbac_http_test::create_test_user(&state.pool, "reader", sakka_db::users::Role::User).await;
    let app = router(state);
    let path = "/admin/crawlers/observation";
    let response = app
        .clone()
        .oneshot(request("GET", path, Some(&admin), serde_json::Value::Null))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["observation"]["config"]["mode"], "observe");
    assert_eq!(body["providers"].as_array().unwrap().len(), 4);
    assert_eq!(
        app.clone()
            .oneshot(request("GET", path, None, serde_json::Value::Null))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.oneshot(request("GET", path, Some(&reader), serde_json::Value::Null))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn crawler_observation_thresholds_save_under_standard_and_never_deny_content() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state(tmp.path()).await;
    let (_, admin) =
        rbac_http_test::create_test_user(&state.pool, "admin", sakka_db::users::Role::Admin).await;
    let app = router(state);
    let settings = app.clone().oneshot(request("PATCH", "/settings/instance", Some(&admin), serde_json::json!({"crawler.observation_mode":"observe", "crawler.observation_requests":1}))).await.unwrap();
    assert_eq!(settings.status(), StatusCode::OK);
    for _ in 0..3 {
        let response = app
            .clone()
            .oneshot(request(
                "GET",
                "/spaces/example/general/posts/hello?ignored=secret",
                None,
                serde_json::Value::Null,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json(response).await["body"], "Public source body");
    }
    let status = json(
        app.clone()
            .oneshot(request(
                "GET",
                "/admin/crawlers/observation",
                Some(&admin),
                serde_json::Value::Null,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status["observation"]["config"]["limits"]["requests"], 1);
    assert_eq!(status["observation"]["observed_responses"], 3);
    assert!(status["observation"]["queued_events"].as_u64().unwrap() > 0);
    let response = app
        .clone()
        .oneshot(request("GET", "/health", None, serde_json::Value::Null))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let missing = app
        .clone()
        .oneshot(request(
            "GET",
            "/spaces/example/general/posts/absent",
            None,
            serde_json::Value::Null,
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let status = json(
        app.clone()
            .oneshot(request(
                "GET",
                "/admin/crawlers/observation",
                Some(&admin),
                serde_json::Value::Null,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        status["observation"]["observed_responses"], 3,
        "control and failed content reads must not consume budgets"
    );
    let off = app
        .clone()
        .oneshot(request(
            "PATCH",
            "/settings/instance",
            Some(&admin),
            serde_json::json!({"crawler.observation_mode":"off"}),
        ))
        .await
        .unwrap();
    assert_eq!(off.status(), StatusCode::OK);
    let content = app
        .clone()
        .oneshot(request(
            "GET",
            "/spaces/example/general/posts/hello",
            None,
            serde_json::Value::Null,
        ))
        .await
        .unwrap();
    assert_eq!(content.status(), StatusCode::OK);
    assert_eq!(json(content).await["body"], "Public source body");
    let status = json(
        app.clone()
            .oneshot(request(
                "GET",
                "/admin/crawlers/observation",
                Some(&admin),
                serde_json::Value::Null,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status["observation"]["observed_responses"], 3);
    assert_eq!(status["observation"]["tracked_buckets"], 0);
    for bad in [
        serde_json::json!({"crawler.observation_documents":0}),
        serde_json::json!({"crawler.observation_mode":"enforce"}),
    ] {
        assert_eq!(
            app.clone()
                .oneshot(request("PATCH", "/settings/instance", Some(&admin), bad))
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
}
