//! Context fingerprints and historical drafts stay behind authoring authorization.
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, seed_space,
};
use axum::{body::to_bytes, http::StatusCode};
use tempfile::TempDir;
use tower::ServiceExt;
#[tokio::test]
async fn preview_context_follows_actual_helpers_without_exposing_source() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "context-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state);
    let path = "/spaces/news/post-documents/preview-context";
    let response = router
        .clone()
        .oneshot(get_request(path, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let first: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(first["dependencyFingerprint"].as_str().unwrap().len(), 64);
    std::fs::create_dir(tmp.path().join("lib")).unwrap();
    std::fs::write(tmp.path().join("lib/custom.typ"), "#let secret_helper = 17").unwrap();
    let response = router
        .clone()
        .oneshot(get_request(path, Some(&token)))
        .await
        .unwrap();
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    let second: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_ne!(first, second);
    assert!(
        !String::from_utf8(bytes.to_vec())
            .unwrap()
            .contains("secret_helper")
    );
    assert_eq!(
        router
            .oneshot(get_request(path, None))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}
