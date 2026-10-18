//! Worker and user token scope enforcement through the router.

use super::*;

/// A `baitai`-scoped API token must be refused (401) on ordinary user
/// routes even when the token is valid and the owning user exists.
///
/// This exercises the real `auth_middleware` on an `AppState` with
/// `api_token_hash = Some(...)` so the dev-mode `__dev__` fallback is
/// skipped.  The positive control confirms that a `user`-scoped token
/// created the same way DOES authenticate the same route (not 401).
#[tokio::test]
async fn baitai_scoped_token_is_rejected_on_user_routes() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Create a user to own both tokens.
    let password_hash = auth::hash_password("test-password-12345").expect("hash");
    let uid = sakka_db::users::create(
        &state.pool,
        "baitai-test-user",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .expect("create user");

    // Mint a baitai-scoped token.
    let raw_baitai = "baitai-rejection-test-token";
    let hash_baitai = auth::sha256_hex(raw_baitai);
    sakka_db::api_tokens::create(&state.pool, uid, "encoder", &hash_baitai, "baitai", None)
        .await
        .expect("create baitai token");

    let app = router(state.clone());

    // The baitai token must be rejected on /auth/me.
    let req = Request::builder()
        .method(Method::GET)
        .uri("/auth/me")
        .header("authorization", format!("Bearer {raw_baitai}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "baitai-scoped token must not authenticate /auth/me"
    );

    // Positive control: a user-scoped token for the same user must pass auth.
    let raw_user = "user-scoped-acceptance-token";
    let hash_user = auth::sha256_hex(raw_user);
    sakka_db::api_tokens::create(&state.pool, uid, "personal", &hash_user, "user", None)
        .await
        .expect("create user token");

    let req = Request::builder()
        .method(Method::GET)
        .uri("/auth/me")
        .header("authorization", format!("Bearer {raw_user}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "user-scoped token must authenticate /auth/me (got {})",
        resp.status()
    );
    assert_ne!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "user-scoped token must not be forbidden on /auth/me (got {})",
        resp.status()
    );
}
