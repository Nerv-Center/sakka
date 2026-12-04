//! Router fixtures for space invitations.
use super::*;

// ── Tests: space-scoped invitation routes ─────────────────────────────────────
//
// These tests confirm the three new routes are reachable (not 404) and that
// the auth layer behaves correctly: unauthenticated → 401, wrong role → 403,
// space-admin → the handler runs (200 / 204). They are router-level tests
// (real axum::Router + oneshot), not handler-direct calls, so they prove both
// route registration AND the auth middleware path.

/// GET /spaces/{space}/invitations without a session → 401, not 404.
/// Proves the route is registered on the protected sub-router.
#[tokio::test]
async fn space_invitations_list_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/tech/invitations", None))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "GET /spaces/{{space}}/invitations must 401, not 404, for unauthenticated callers"
    );
}

/// POST /spaces/{space}/invitations without a session → 401, not 404.
#[tokio::test]
async fn space_invitations_create_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(post_request(
            "/spaces/tech/invitations",
            None,
            serde_json::json!({ "role": "author" }),
        ))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "POST /spaces/{{space}}/invitations must 401, not 404, for unauthenticated callers"
    );
}

/// DELETE /spaces/{space}/invitations/{token_hash} without a session → 401, not 404.
#[tokio::test]
async fn space_invitations_revoke_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/spaces/tech/invitations/somehash")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "DELETE /spaces/{{space}}/invitations/{{token_hash}} must 401, not 404, for unauthenticated callers"
    );
}

/// GET /spaces/{space}/invitations by a user with no space-admin role → 403.
/// The route reaches the handler (not a 404 miss), and require_space_admin
/// rejects the caller.
#[tokio::test]
async fn space_invitations_list_non_space_admin_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "myspace", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "editor-inv", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "myspace", "editor").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/myspace/invitations", Some(&token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "editor (not space-admin) must get 403 on GET /spaces/{{space}}/invitations"
    );
}

/// POST /spaces/{space}/invitations by a space-admin → handler runs (not 404 / 401).
/// A space-admin creating a valid invite returns 200; this proves route + auth.
#[tokio::test]
async fn space_invitations_create_space_admin_reaches_handler() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "myinvspace", "public").await;

    let (uid, token) = create_test_user(&state.pool, "sa-inv", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "myinvspace", "space-admin").await;

    let resp = router(state)
        .oneshot(post_request(
            "/spaces/myinvspace/invitations",
            Some(&token),
            serde_json::json!({ "role": "author" }),
        ))
        .await
        .unwrap();

    // Must not be 401 (unauthenticated) or 404 (route missing).
    // 200 = handler ran and created the invite successfully.
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "space-admin must not get 401 on space invitation create"
    );
    assert_ne!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "POST /spaces/{{space}}/invitations must be reachable (not 404)"
    );
    assert!(
        resp.status().is_success(),
        "space-admin creating a valid author invite must get 2xx; got {}",
        resp.status()
    );
}
