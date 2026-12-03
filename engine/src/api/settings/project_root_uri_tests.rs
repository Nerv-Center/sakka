use super::*;
use axum::http::HeaderMap;

#[tokio::test]
async fn get_settings_omits_project_root_uri_for_anon_caller() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    // Need a sakka.toml so SiteConfig::load succeeds.
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();

    let resp = get_settings(
        axum::extract::State(state),
        HeaderMap::new(), // no auth
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    assert!(
        resp.0.project_root_uri.is_none(),
        "anonymous callers must not receive project_root_uri: got {:?}",
        resp.0.project_root_uri,
    );
}

#[tokio::test]
async fn get_settings_includes_project_root_uri_for_admin_caller() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    std::fs::write(
        state.project_dir.join("sakka.toml"),
        br#"
title = "Test"
base_url = "http://localhost"
"#,
    )
    .unwrap();

    // Create a session so try_extract_auth resolves to a user.
    let user_id = sakka_db::users::create(
        &state.pool,
        "settings-admin",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let token = "test-session-token-for-settings-test";
    sakka_db::sessions::create(&state.pool, token, user_id, 3600)
        .await
        .unwrap();

    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );

    let resp = get_settings(
        axum::extract::State(state),
        headers,
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
    )
    .await
    .unwrap();

    assert!(
        resp.0.project_root_uri.is_some(),
        "authenticated callers must receive project_root_uri",
    );
    assert!(
        resp.0
            .project_root_uri
            .as_deref()
            .unwrap()
            .starts_with("file://"),
        "URI must be a file:// URL: got {:?}",
        resp.0.project_root_uri,
    );
}
