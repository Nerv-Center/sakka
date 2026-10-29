//! Open registration without an invitation always creates a regular user,
//! whatever the settings table says.

use super::*;

#[tokio::test]
async fn registration_closed_during_password_hash_cannot_create_an_account() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::users::create(&pool, "owner", "unused", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);
    let username = "ctf-registration-after-close";
    let (started, resume) = credential_race_tests::install("register-open-check", username);
    let registering = tokio::spawn({
        let state = state.clone();
        async move {
            register(
                State(state),
                Extension(ClientIp(Some("203.0.113.91".into()))),
                Json(RegisterRequest {
                    username: username.into(),
                    password: "Synthetic-Password-8317!".into(),
                    invitation_token: None,
                    setup_token: None,
                    email: None,
                }),
            )
            .await
        }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();
    resume.send(()).unwrap();
    let result = registering.await.unwrap();
    assert!(
        matches!(result, Err(ApiError(StatusCode::FORBIDDEN, _))),
        "an in-flight signup must reject after registration closes"
    );
    assert!(
        sakka_db::users::find_by_username(&pool, username)
            .await
            .unwrap()
            .is_none(),
        "the closed policy must prevent the user insert"
    );
}

#[tokio::test]
async fn wan_registration_denied_during_password_hash_cannot_create_an_account() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::users::create(&pool, "owner", "unused", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);
    let username = "ctf-registration-after-mac-deny";
    let (started, resume) = credential_race_tests::install("register-open-check", username);
    let registering = tokio::spawn({
        let state = state.clone();
        async move {
            register(
                State(state),
                Extension(ClientIp(Some("203.0.113.91".into()))),
                Json(RegisterRequest {
                    username: username.into(),
                    password: "Synthetic-Password-8317!".into(),
                    invitation_token: None,
                    setup_token: None,
                    email: None,
                }),
            )
            .await
        }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    let result = registering.await.unwrap();
    assert!(
        matches!(result, Err(ApiError(StatusCode::FORBIDDEN, _))),
        "an in-flight WAN signup must reject after the MAC deny commits"
    );
    assert!(
        sakka_db::users::find_by_username(&pool, username)
            .await
            .unwrap()
            .is_none(),
        "the denied zone must prevent the user insert"
    );
}

#[tokio::test]
async fn routed_wan_signup_rechecks_mac_policy_before_insert() {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use tower::ServiceExt;

    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::users::create(&pool, "owner", "unused", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);
    let app = crate::api::apply_global_limits(crate::api::router(state.clone()), state);
    let username = "ctf-routed-registration-mac-race";
    let (started, resume) = credential_race_tests::install("register-open-check", username);
    let request = Request::builder()
        .method("POST")
        .uri("/auth/register")
        .header("content-type", "application/json")
        .extension(ConnectInfo(
            "203.0.113.91:41000"
                .parse::<std::net::SocketAddr>()
                .unwrap(),
        ))
        .body(Body::from(
            serde_json::json!({
                "username": username,
                "password": "Synthetic-Password-8317!"
            })
            .to_string(),
        ))
        .unwrap();
    let registering = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::timeout(std::time::Duration::from_secs(5), started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    assert_eq!(registering.await.unwrap().status(), StatusCode::FORBIDDEN);
    assert!(
        sakka_db::users::find_by_username(&pool, username)
            .await
            .unwrap()
            .is_none()
    );
}

/// The `default_role` setting is gone, but an older database or an imported
/// backup can still hold a `default_role = admin` row. Such a row must not
/// make a self-registered account an admin. The sign-up comes from the local
/// zone (loopback), the one zone where the admin MFA floor does not refuse
/// an admin sign-up, so the stored row alone used to decide the role there.
#[tokio::test]
async fn stored_default_role_admin_does_not_make_a_self_registered_account_admin() {
    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sakka_db::users::create(&pool, "owner", "unused", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    sakka_db::settings::set(&pool, "default_role", "admin")
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool.clone()).await);

    let response = register(
        State(state),
        Extension(ClientIp(Some("127.0.0.1".to_string()))),
        Json(RegisterRequest {
            username: "newcomer".to_string(),
            password: "password12345".to_string(),
            invitation_token: None,
            setup_token: None,
            email: None,
        }),
    )
    .await
    .expect("open registration from the local zone succeeds");

    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let auth: AuthResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        auth.user.role, "user",
        "the response must report the role the account was stored with"
    );
    let stored = sakka_db::users::find_by_username(&pool, "newcomer")
        .await
        .unwrap()
        .expect("the account was created");
    assert_eq!(
        stored.role, "user",
        "a self-registered account must never be stored as an admin"
    );
}
