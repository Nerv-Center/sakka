//! Reject UserInfo values for a different ID-token subject before account lookup.

use super::*;

#[tokio::test]
async fn mismatched_userinfo_subject_cannot_sign_in_as_linked_administrator() {
    let (_tmp, state, _) = oidc_app().await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    state.oidc_providers[0].issuer = Some("https://provider.test".into());
    state.oidc_providers[0].token_url = format!("{provider_url}/token");
    state.oidc_providers[0].userinfo_url = format!("{provider_url}/userinfo");
    let provider = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/token",
                    post(|body: axum::body::Bytes| async move {
                        let fields: HashMap<String, String> =
                            url::form_urlencoded::parse(&body).into_owned().collect();
                        let (subject, nonce) = fields["code"].split_once('|').unwrap();
                        let claims = serde_json::json!({
                            "iss": "https://provider.test",
                            "sub": subject,
                            "aud": "client",
                            "nonce": nonce,
                            "exp": sakka_content::dates::now_seconds() + 3600,
                        });
                        let id_token = format!(
                            "e30.{}.signature",
                            super::super::base64url_encode(claims.to_string().as_bytes())
                        );
                        Json(serde_json::json!({
                            "access_token": subject,
                            "id_token": id_token,
                        }))
                    }),
                )
                .route(
                    "/userinfo",
                    get(|| async {
                        Json(serde_json::json!({
                            "sub": "victim-admin-sub",
                            "preferred_username": "victim-admin",
                        }))
                    }),
                ),
        )
        .await
        .unwrap();
    });
    let state = Arc::new(state);
    let victim_id = sakka_db::users::create(
        &state.pool,
        "victim-admin",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::oidc::link(&state.pool, victim_id, "test", "victim-admin-sub")
        .await
        .unwrap();
    let router = oidc_router(state.clone());

    async fn callback_for(router: &Router, subject: &str) -> String {
        let mut cookies = BrowserCookies::default();
        let start = start_request(router, &cookies, 0).await;
        let location =
            url::Url::parse(start.headers()[header::LOCATION].to_str().unwrap()).unwrap();
        let nonce = location
            .query_pairs()
            .find(|(key, _)| key == "nonce")
            .unwrap()
            .1
            .into_owned();
        let state_key = authorization_state(&start);
        cookies.receive(&start, 0);
        let code = url::form_urlencoded::byte_serialize(format!("{subject}|{nonce}").as_bytes())
            .collect::<String>();
        let callback = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/auth/oidc/callback?code={code}&state={state_key}"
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

    let mismatch = callback_for(&router, "attacker-sub").await;
    assert_eq!(
        mismatch, "/_kanri/login?oidc_error=subject_mismatch",
        "mismatched ID token authenticated the linked victim: {mismatch}"
    );
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = $1")
        .bind(victim_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    assert!(state.oidc_exchange_codes.lock().await.is_empty());

    let match_location = callback_for(&router, "victim-admin-sub").await;
    assert!(
        match_location.starts_with("/_kanri/login?oidc_code="),
        "matching subject lost sign-in: {match_location}"
    );
    provider.abort();
}
