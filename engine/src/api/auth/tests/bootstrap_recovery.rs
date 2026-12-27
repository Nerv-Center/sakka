//! Bootstrap cleanup is best-effort, but its source writes follow SQL outcomes.
use super::*;

#[tokio::test]
async fn failed_setup_token_cleanup_commit_restores_configuration() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    write_test_config(tmp.path(), false, Some("retained-bootstrap-token"));
    let before = SiteConfig::load(tmp.path()).unwrap().setup_token_hash;
    crate::mutation_store::test_support::fail_file_commits(&state.pool).await;
    let request = |name: &str| {
        register(
            State(state.clone()),
            crate::api::origin_from("127.0.0.1"),
            axum::http::HeaderMap::new(),
            Json(RegisterRequest {
                username: name.into(),
                password: "password12345".into(),
                invitation_token: None,
                setup_token: Some("retained-bootstrap-token".into()),
                email: None,
            }),
        )
    };
    let response = request("bootstrap-cleanup-owner").await.unwrap();
    assert!(response.status().is_success());
    assert_eq!(sakka_db::users::count(&state.pool).await.unwrap(), 1);
    assert_eq!(
        SiteConfig::load(tmp.path()).unwrap().setup_token_hash,
        before,
        "a failed cleanup commit must retain the previous configuration"
    );
    assert_eq!(
        request("bootstrap-cleanup-replay")
            .await
            .unwrap_err()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(sakka_db::users::count(&state.pool).await.unwrap(), 1);
}
