//! A single move refuses a destination name without an allowed media
//! extension, the rule uploads follow. A root file named like a fixed
//! `/media/...` route, such as `config`, could otherwise be created, and
//! `DELETE /media/{*filename}` would never reach it.

use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::post_request;
use axum::http::StatusCode;
use tower::ServiceExt;

#[tokio::test]
async fn a_move_refuses_a_destination_without_an_allowed_extension() {
    let (_tmp, state, _owner, session) = operator().await;
    let backend = state.backend("local").unwrap();
    backend
        .upload("a.png", b"media bytes", "image/png")
        .await
        .unwrap();

    for destination in ["config", "backends", "upload-usage", "a", "a.exe"] {
        let response = crate::api::router(state.clone())
            .oneshot(post_request(
                "/admin/media/move",
                Some(&session),
                serde_json::json!({"from":"a.png","to":destination}),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "move to {destination}"
        );
        assert!(
            backend.get(destination).await.is_err(),
            "{destination} was created"
        );
    }
    assert_eq!(backend.get("a.png").await.unwrap(), b"media bytes");
}
