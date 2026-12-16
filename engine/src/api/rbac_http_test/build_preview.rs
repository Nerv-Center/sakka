//! Authorization and admission tests for build and article preview routes.
use super::*;

// ── Tests: POST /build and POST /preview (admin-only) ─────────────────────────
//
// A build recompiles the whole site (project-wide authority). Preview runs a
// sandboxed Typst compile but carries a 30s CPU budget that bypasses the
// `/auth/*` rate limits, so it is gated as a DoS throttle. Both are admin-only;
// these tests lock that contract on two endpoints that were previously
// untested.

/// Anonymous caller → 401 on build (protected sub-router; middleware gates).
#[tokio::test]
async fn build_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(post_request("/build", None, serde_json::json!({})))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Authenticated non-admin user → 403 on build.
#[tokio::test]
async fn build_non_admin_user_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "build-user1", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(post_request("/build", Some(&token), serde_json::json!({})))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// Anonymous caller → 401 on preview.
#[tokio::test]
async fn preview_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let resp = app
        .oneshot(post_request(
            "/preview",
            None,
            serde_json::json!({ "body": "x" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// A signed-in user with NO write role in any space → 403. Preview is an
/// authoring tool; a pure reader (or a user invited to nothing) cannot compile.
/// (Body is valid so the Json extractor passes and the request reaches the gate.)
#[tokio::test]
async fn preview_no_write_role_gets_403() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, token) =
        create_test_user(&state.pool, "preview-norole", sakka_db::users::Role::User).await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&token),
            serde_json::json!({ "body": "x" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

/// A non-admin user who holds a write role in *some* space → 200. The gate is
/// "author anywhere", not admin-only.
#[tokio::test]
async fn preview_author_anywhere_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uid, token) =
        create_test_user(&state.pool, "preview-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "anyspace", "author").await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&token),
            serde_json::json!({ "body": "= Hello\n\nWorld" }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("preview returns JSON");
    assert!(
        v["html"].as_str().is_some(),
        "author preview must return html; got: {v}"
    );
}

/// Per-user rate limit: once an author's token bucket is drained, further
/// previews are rejected with 429 (the gate passed — this is the budget, not
/// authz). The test fixture's bucket never refills, so draining is decisive.
#[tokio::test]
async fn preview_rate_limited_gets_429() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uid, token) =
        create_test_user(&state.pool, "preview-rl", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "anyspace", "author").await;

    // Drain this user's bucket (no refill in tests → it stays empty).
    while state.preview_rate_limiter.check(uid) {}

    let app = router(state.clone());
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&token),
            serde_json::json!({ "body": "x" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
}

/// Concurrency cap: when every preview permit is held, a new preview sheds load
/// with 503 rather than queueing another 30s compile.
#[tokio::test]
async fn preview_saturated_gets_503() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) =
        create_test_user(&state.pool, "preview-sat", sakka_db::users::Role::Admin).await;

    // The state's compiler pool is its own, so no other test holds or frees
    // a permit while this one runs.
    let _p1 = state.compiler.try_reserve().unwrap();
    let _p2 = state.compiler.try_reserve().unwrap();
    assert!(matches!(
        state.compiler.try_reserve(),
        Err(crate::compiler_process::CompileError::Busy)
    ));

    let app = router(state.clone());
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&admin_token),
            serde_json::json!({ "body": "= x" }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

/// Admin → 200 with compiled HTML returned.
#[tokio::test]
async fn preview_admin_compiles_ok() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin_token) =
        create_test_user(&state.pool, "preview-admin1", sakka_db::users::Role::Admin).await;

    let app = router(state);
    let resp = app
        .oneshot(post_request(
            "/preview",
            Some(&admin_token),
            serde_json::json!({ "body": "= Hello\n\nWorld" }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_bytes(resp).await;
    let v: serde_json::Value = serde_json::from_slice(&body).expect("preview returns JSON");
    assert!(
        v["html"].as_str().is_some(),
        "preview response must carry an 'html' field; got: {v}"
    );
}

/// Article previews apply library metadata before returning compiled HTML.
#[tokio::test]
async fn article_preview_applies_library_alt() {
    use sakka_db::media::MediaRow;
    use sakka_db::media::metadata::{MetadataPatch, apply_in};

    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (user_id, token) = create_test_user(
        &state.pool,
        "preview-media-alt",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::media::upsert(
        &state.pool,
        &MediaRow {
            filename: "a.png".into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: "article-preview-a".into(),
            uploaded_at: 1,
            uploaded_by: Some(user_id),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    apply_in(
        &mut tx,
        "a.png",
        &MetadataPatch {
            alt_text: Some(Some("A library cat".into())),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let app = router(state);
    let response = app
        .oneshot(post_request(
            "/preview",
            Some(&token),
            serde_json::json!({
                "body": "#import \"sakka.typ\": media\n#media(\"a.png\")"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_bytes(response).await;
    let value: serde_json::Value = serde_json::from_slice(&body).expect("preview returns JSON");
    let html = value["html"].as_str().expect("preview html");
    assert!(html.contains(r#"alt="A library cat""#), "{html}");
    assert!(
        !html.contains(sakka_content::render::library_media::LIBRARY_ALT),
        "{html}"
    );
    assert!(!html.contains("&#xE000;library-alt&#xE000;"), "{html}");
}
