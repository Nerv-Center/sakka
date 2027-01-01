//! Real callback checks for OIDC admission under the registration policy.

use super::*;

/// Answers every token request with `access_token`, once the whole form is
/// read. A connection that closes with unread data can lose the answer, most
/// often on Windows.
pub(super) fn token_endpoint(access_token: &'static str) -> axum::routing::MethodRouter {
    post(move |_form: axum::body::Bytes| async move {
        Json(serde_json::json!({ "access_token": access_token }))
    })
}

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
                .route("/token", token_endpoint("synthetic"))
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
    finish_callback(router, &cookies, &key).await
}

async fn finish_callback(router: &Router, cookies: &BrowserCookies, key: &str) -> String {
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
async fn account_access_oidc_requires_fresh_authorization_and_exchange_after_enable() {
    use sakka_db::{
        grant_authority::GrantActor,
        users::{AccessUpdate, set_disabled_authorized},
    };

    let (_tmp, state, router, provider) = provider_app("access-oidc", "access-sub").await;
    let id = sakka_db::users::create(&state.pool, "access-oidc", "*", sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::oidc::link(&state.pool, id, "test", "access-sub")
        .await
        .unwrap();

    let begin = async || {
        let mut cookies = BrowserCookies::default();
        let start = start_request(&router, &cookies, 0).await;
        let key = authorization_state(&start);
        cookies.receive(&start, 0);
        (cookies, key)
    };
    let exchange = async |cookies: &BrowserCookies, code: &str| {
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/oidc/exchange")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookies.header(2, "/api/auth/oidc/exchange"))
                    .body(Body::from(serde_json::json!({ "code": code }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
    };

    let (exchange_cookies, exchange_key) = begin().await;
    let pending_exchange = finish_callback(&router, &exchange_cookies, &exchange_key).await;
    let pending_code = pending_exchange
        .strip_prefix("/_kanri/login?oidc_code=")
        .unwrap();
    let (old_cookies, old_key) = begin().await;
    assert_eq!(
        set_disabled_authorized(&state.pool, id, true, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    let (disabled_cookies, disabled_key) = begin().await;
    assert_eq!(
        set_disabled_authorized(&state.pool, id, false, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    assert_eq!(
        finish_callback(&router, &old_cookies, &old_key).await,
        "/_kanri/login?oidc_error=user_error"
    );
    assert_eq!(
        finish_callback(&router, &disabled_cookies, &disabled_key).await,
        "/_kanri/login?oidc_error=user_error"
    );
    assert_eq!(
        exchange(&exchange_cookies, pending_code).await,
        StatusCode::UNAUTHORIZED
    );
    let (fresh_cookies, fresh_key) = begin().await;
    let fresh_exchange = finish_callback(&router, &fresh_cookies, &fresh_key).await;
    let fresh_code = fresh_exchange
        .strip_prefix("/_kanri/login?oidc_code=")
        .unwrap();
    assert_eq!(exchange(&fresh_cookies, fresh_code).await, StatusCode::OK);
    provider.abort();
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
    // The callback hands out an exchange code; the exchange admits the
    // session, so none exists until the browser redeems the code.
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    provider.abort();
}

#[tokio::test]
async fn linked_oidc_sign_in_leaves_the_browser_a_working_session_cookie() {
    let (_tmp, state, router, provider) = provider_app("cookie-oidc", "cookie-sub").await;
    drop(router);
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    // With a global token configured, a request without a valid credential
    // is refused instead of falling back to the local development account.
    state.api_token_hash = Some(crate::api::auth::hash_password("synthetic-global").unwrap());
    let state = Arc::new(state);
    let router = oidc_router(state.clone());
    let user_id =
        sakka_db::users::create(&state.pool, "cookie-oidc", "*", sakka_db::users::Role::User)
            .await
            .unwrap();
    sakka_db::oidc::link(&state.pool, user_id, "test", "cookie-sub")
        .await
        .unwrap();

    let mut cookies = BrowserCookies::default();
    let start = start_request(&router, &cookies, 0).await;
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
    let location = callback.headers()[header::LOCATION].to_str().unwrap();
    let code = location
        .strip_prefix("/_kanri/login?oidc_code=")
        .unwrap_or_else(|| panic!("no exchange code: {location}"))
        .to_owned();

    let exchanged = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/oidc/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, cookies.header(2, "/api/auth/oidc/exchange"))
                .body(Body::from(serde_json::json!({ "code": code }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exchanged.status(), StatusCode::OK);
    let set_cookies: Vec<&str> = exchanged
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap())
        .collect();
    assert_eq!(set_cookies.len(), 2, "{set_cookies:?}");
    assert!(
        set_cookies
            .iter()
            .any(|cookie| cookie.starts_with("__Host-sakka_session=")),
        "{set_cookies:?}"
    );
    cookies.receive(&exchanged, 2);

    // The browser's next request carries only its cookies, as the login
    // page's user lookup does.
    let app = crate::api::router(state.clone());
    let me = |cookie: String| {
        let mut request = Request::builder()
            .uri("/auth/me")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        let ip = std::net::IpAddr::from([127, 0, 0, 1]);
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(std::net::SocketAddr::new(
                ip, 40000,
            )));
        request
            .extensions_mut()
            .insert(ClientIp(Some(ip.to_string())));
        app.clone().oneshot(request)
    };
    let signed_in = me(cookies.header(3, "/api/auth/me")).await.unwrap();
    assert_eq!(signed_in.status(), StatusCode::OK);
    let without_cookies = me(String::new()).await.unwrap();
    assert_eq!(without_cookies.status(), StatusCode::UNAUTHORIZED);
    provider.abort();
}
