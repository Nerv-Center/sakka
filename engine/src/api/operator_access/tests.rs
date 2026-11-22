use crate::api::{auth, router};
use crate::serve::AppState;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

async fn fixture() -> (TempDir, Arc<AppState>) {
    let project = TempDir::new().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = \"Operator tests\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let directory = project.path().join("themes/operator-demo/static");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("fixture.js"), "/* harmless theme fixture */").unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(AppState {
        api_token_hash: Some(auth::hash_password("operator-test-global-token").unwrap()),
        ..crate::serve::test_app_state(project.path(), pool).await
    });
    (project, state)
}

async fn session(state: &AppState, name: &str, role: sakka_db::users::Role) -> (i64, String) {
    let id = sakka_db::users::create(&state.pool, name, "test-hash", role)
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, id, 3600)
        .await
        .unwrap();
    (id, token)
}

fn request(method: Method, path: &str, token: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn ordinary_admin_cannot_read_or_write_executable_theme_files() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let app = router(state);
    for method in [Method::GET, Method::PUT] {
        let response = app
            .clone()
            .oneshot(request(
                method,
                "/themes/operator-demo/files/static/fixture.js",
                &token,
                r#"{"content":"/* changed fixture */"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn ordinary_admin_cannot_use_code_or_configuration_import_routes() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let app = router(state);
    for path in ["/themes/import", "/admin/settings/import"] {
        let response = app
            .clone()
            .oneshot(request(Method::POST, path, &token, "{}"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn every_operator_route_rejects_an_ordinary_admin_before_entering_the_handler() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let app = router(state);
    for policy in crate::api::policy::ROUTE_POLICIES
        .iter()
        .filter(|policy| policy.auth == crate::api::policy::AuthLevel::Operator)
    {
        let response = app
            .clone()
            .oneshot(crate::api::auth_enforcement::build_request(
                &policy.method,
                policy.path,
                Some(&token),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "{} {}",
            policy.method,
            policy.path
        );
    }
}

#[tokio::test]
async fn operator_check_uses_current_assignment_for_the_same_session() {
    let (_project, state) = fixture().await;
    let (id, token) = session(&state, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(&state.pool, id).await.unwrap();
    let app = router(state.clone());
    let response = app
        .clone()
        .oneshot(request(
            Method::GET,
            "/themes/operator-demo/files/static/fixture.js",
            &token,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    sakka_db::operators::revoke(&state.pool, id).await.unwrap();
    let response = app
        .oneshot(request(
            Method::GET,
            "/themes/operator-demo/files/static/fixture.js",
            &token,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn capabilities_report_only_the_authenticated_accounts_operator_permission() {
    let (_project, state) = fixture().await;
    let (operator, operator_token) = session(&state, "owner", sakka_db::users::Role::Admin).await;
    let (_, admin_token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let (_, user_token) = session(&state, "member", sakka_db::users::Role::User).await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    let app = router(state);
    for (token, expected) in [
        (operator_token, true),
        (admin_token, false),
        (user_token, false),
    ] {
        let response = app
            .clone()
            .oneshot(request(Method::GET, "/auth/capabilities", &token, ""))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 65536)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["operator"], expected);
    }
}

#[tokio::test]
async fn ordinary_admin_cannot_delete_an_operator_account() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let (operator, _) = session(&state, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    let response = router(state.clone())
        .oneshot(request(
            Method::DELETE,
            &format!("/admin/users/{operator}"),
            &token,
            "{}",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(
        sakka_db::operators::has(&state.pool, operator)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn ordinary_admin_cannot_demote_an_operator_account() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let (operator, _) = session(&state, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    let response = router(state.clone())
        .oneshot(request(
            Method::PATCH,
            &format!("/admin/users/{operator}/role"),
            &token,
            r#"{"role":"user"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(
        sakka_db::operators::has(&state.pool, operator)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn ordinary_admin_cannot_reactivate_an_inactive_operator_assignment() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let (operator, _) = session(&state, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    sakka_db::users::update_role(&state.pool, operator, sakka_db::users::Role::User)
        .await
        .unwrap();
    let response = router(state.clone())
        .oneshot(request(
            Method::PATCH,
            &format!("/admin/users/{operator}/role"),
            &token,
            r#"{"role":"admin"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(
        !sakka_db::operators::has(&state.pool, operator)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn ordinary_admin_cannot_reset_an_operator_password() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let (operator, _) = session(&state, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::operators::grant(&state.pool, operator)
        .await
        .unwrap();
    let response = router(state.clone())
        .oneshot(request(
            Method::PUT,
            &format!("/admin/users/{operator}/reset_password"),
            &token,
            r#"{"new":"Fixture-password-12345"}"#,
        ))
        .await
        .unwrap();
    assert!(response.status().is_client_error());
    assert_eq!(
        sakka_db::users::find_by_id(&state.pool, operator)
            .await
            .unwrap()
            .unwrap()
            .password_hash,
        "test-hash"
    );
}

#[tokio::test]
async fn web_password_reset_is_unavailable_even_to_operators() {
    let (_project, state) = fixture().await;
    let (admin, token) = session(&state, "reset-admin", sakka_db::users::Role::Admin).await;
    let (target, _) = session(&state, "reset-target", sakka_db::users::Role::User).await;
    for operator in [false, true] {
        if operator {
            sakka_db::operators::grant(&state.pool, admin)
                .await
                .unwrap();
        }
        let response = router(state.clone())
            .oneshot(request(
                Method::PUT,
                &format!("/admin/users/{target}/reset_password"),
                &token,
                r#"{"new":"Fixture-password-12345"}"#,
            ))
            .await
            .unwrap();
        assert!(
            response.status().is_client_error(),
            "retired password reset returned {}",
            response.status()
        );
        assert_eq!(
            sakka_db::users::find_by_id(&state.pool, target)
                .await
                .unwrap()
                .unwrap()
                .password_hash,
            "test-hash"
        );
    }
}

#[tokio::test]
async fn global_api_token_is_not_an_operator_account() {
    let (_project, state) = fixture().await;
    let response = router(state)
        .oneshot(
            Request::builder()
                .uri("/themes/operator-demo/files/static/fixture.js")
                .header("authorization", "Bearer operator-test-global-token")
                .extension(crate::api::local_peer())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn ordinary_admin_cannot_change_login_policy_through_scoped_settings() {
    let (_project, state) = fixture().await;
    let (_, token) = session(&state, "admin", sakka_db::users::Role::Admin).await;
    let policy = serde_json::to_string(&sakka_auth::mac::MacConfig::default()).unwrap();
    let body = serde_json::json!({"security.mac_config": policy}).to_string();
    let response = router(state.clone())
        .oneshot(request(Method::PATCH, "/settings/instance", &token, &body))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(
        sakka_db::settings::get(&state.pool, "security.mac_config")
            .await
            .unwrap()
            .is_none()
    );
}
