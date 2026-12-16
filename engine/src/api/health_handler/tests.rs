use super::health;
use axum::{
    body::to_bytes,
    extract::State,
    http::{Request, StatusCode},
};
use tower::ServiceExt;

#[tokio::test]
async fn health_answers_503_when_the_database_is_unreachable() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    state.pool.close().await;
    assert_eq!(
        health(State(state)).await,
        (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    );
}

#[tokio::test]
async fn health_route_answers_ok_with_a_working_database() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/health")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), 4096).await.unwrap().as_ref(),
        b"ok"
    );
}
