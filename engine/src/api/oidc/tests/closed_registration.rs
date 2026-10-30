//! Real callback checks for OIDC admission under the registration policy.

use super::*;

pub(super) async fn provider_app(
    username: &str,
    subject: &str,
) -> (
    tempfile::TempDir,
    ApiState,
    Router,
    tokio::task::JoinHandle<()>,
) {
    let (tmp, state, _) = oidc_app().await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    state.oidc_providers[0].token_url = format!("{provider_url}/token");
    state.oidc_providers[0].userinfo_url = format!("{provider_url}/userinfo");
    let username = username.to_owned();
    let subject = subject.to_owned();
    let provider = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/token",
                    post(|| async { Json(serde_json::json!({"access_token": "synthetic"})) }),
                )
                .route(
                    "/userinfo",
                    get(move || {
                        let username = username.clone();
                        let subject = subject.clone();
                        async move {
                            Json(serde_json::json!({
                                "sub": subject,
                                "preferred_username": username
                            }))
                        }
                    }),
                ),
        )
        .await
        .unwrap();
    });
    let state = Arc::new(state);
    let router = oidc_router(state.clone());
    (tmp, state, router, provider)
}

pub(super) async fn callback_location(router: &Router) -> String {
    let mut cookies = BrowserCookies::default();
    let start = start_request(router, &cookies, 0).await;
    let key = authorization_state(&start);
    cookies.receive(&start, 0);
    let callback = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/auth/oidc/callback?code=synthetic&state={key}"
                ))
                .header(header::COOKIE, cookies.header(1, "/api/auth/oidc/callback"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(callback.status(), StatusCode::SEE_OTHER);
    callback.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn closed_registration_rejects_first_oidc_identity_without_artifacts() {
    let (_tmp, state, router, provider) =
        provider_app("ctf-oidc-closed-registration", "closed-registration-sub").await;
    sakka_db::users::create(
        &state.pool,
        "existing-admin",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();
    let location = callback_location(&router).await;
    assert_eq!(location, "/_kanri/login?oidc_error=registration_closed");
    assert!(
        sakka_db::users::find_by_username(&state.pool, "ctf-oidc-closed-registration")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sakka_db::oidc::find_by_subject(&state.pool, "test", "closed-registration-sub")
            .await
            .unwrap(),
        None
    );
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    assert!(state.oidc_exchange_codes.lock().await.is_empty());
    provider.abort();
}

#[tokio::test]
async fn open_registration_creates_a_linked_oidc_account() {
    let (_tmp, state, router, provider) = provider_app("open-oidc", "open-sub").await;
    sakka_db::users::create(
        &state.pool,
        "existing-admin",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();
    let location = callback_location(&router).await;
    assert!(
        location.starts_with("/_kanri/login?oidc_code="),
        "{location}"
    );
    let user = sakka_db::users::find_by_username(&state.pool, "open-oidc")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        sakka_db::oidc::find_by_subject(&state.pool, "test", "open-sub")
            .await
            .unwrap(),
        Some(user.id)
    );
    provider.abort();
}

#[tokio::test]
async fn closed_registration_preserves_linked_oidc_sign_in() {
    let (_tmp, state, router, provider) = provider_app("linked-oidc", "linked-sub").await;
    let user_id =
        sakka_db::users::create(&state.pool, "linked-oidc", "*", sakka_db::users::Role::User)
            .await
            .unwrap();
    sakka_db::oidc::link(&state.pool, user_id, "test", "linked-sub")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();
    let location = callback_location(&router).await;
    assert!(
        location.starts_with("/_kanri/login?oidc_code="),
        "{location}"
    );
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 1);
    provider.abort();
}
