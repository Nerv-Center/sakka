//! Exercise adoption and legacy mutation rejection through the authenticated router.
use super::*;
#[tokio::test]
async fn document_identity_http_resolve_adopt_move_tombstone_and_legacy_conflict() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "identity-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "original",
        uid,
        false,
        "public",
    )
    .await;
    let source = tmp.path().join("content/news/general/original.typ");
    let original = std::fs::read(&source).unwrap();
    let router = crate::api::router(state.clone());
    let uri = "/spaces/news/post-documents/resolve/general/original";
    let r = router
        .clone()
        .oneshot(get_request(uri, Some(&token)))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(&to_bytes(r.into_body(), 4096).await.unwrap()[..], b"null");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let r = router
        .clone()
        .oneshot(post_request(uri, Some(&token), serde_json::json!({})))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers().get("cache-control").unwrap(), "no-store");
    let adopted: serde_json::Value =
        serde_json::from_slice(&to_bytes(r.into_body(), 16 * 1024 * 1024).await.unwrap()).unwrap();
    let id = adopted["postId"].as_str().unwrap();
    let req = |method: &str, uri: &str, body: serde_json::Value| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let r = router
        .clone()
        .oneshot(req(
            "PUT",
            "/spaces/news/general/posts/original",
            serde_json::json!({"title":"Legacy bypass"}),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let r = router
        .clone()
        .oneshot(req(
            "DELETE",
            "/spaces/news/general/posts/original",
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let r = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/general/posts/original/move",
            Some(&token),
            serde_json::json!({"target_space":"news","target_category":"other"}),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert_eq!(std::fs::read(&source).unwrap(), original);
    let r = router
        .clone()
        .oneshot(req(
            "PUT",
            &format!("/post-documents/{id}/location"),
            serde_json::json!({"expectedRevision":"1","category":"general","slug":"renamed"}),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let moved: serde_json::Value =
        serde_json::from_slice(&to_bytes(r.into_body(), 16 * 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(moved["postId"], id);
    assert_eq!(moved["draftRevision"], "2");
    let removal_request =
        serde_json::json!({"expectedRevision":"2","requestId":uuid::Uuid::new_v4().to_string()});
    let r = router
        .clone()
        .oneshot(req(
            "DELETE",
            &format!("/post-documents/{id}"),
            removal_request.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::ACCEPTED);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let removal: serde_json::Value =
        serde_json::from_slice(&to_bytes(r.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(removal["status"], "queued");
    let retry = router
        .clone()
        .oneshot(req(
            "DELETE",
            &format!("/post-documents/{id}"),
            removal_request,
        ))
        .await
        .unwrap();
    assert_eq!(retry.status(), StatusCode::ACCEPTED);
    let retried: serde_json::Value =
        serde_json::from_slice(&to_bytes(retry.into_body(), 4096).await.unwrap()).unwrap();
    // The first response started the build worker, so the status may have moved on.
    assert_eq!(removal["id"], retried["id"]);
    assert_eq!(removal["revision"], retried["revision"]);
    let status = router
        .clone()
        .oneshot(get_request(
            &format!(
                "/post-documents/{id}/publications/{}",
                removal["id"].as_str().unwrap()
            ),
            Some(&token),
        ))
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    assert_eq!(status.headers()["cache-control"], "no-store");
    let r = router
        .clone()
        .oneshot(get_request(&format!("/post-documents/{id}"), Some(&token)))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    assert_eq!(std::fs::read(&source).unwrap(), original);
}

#[tokio::test]
async fn managed_adoption_checks_owner_before_inspecting_private_source_limits() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, _) = create_test_user(
        &state.pool,
        "legacy-private-owner",
        sakka_db::users::Role::User,
    )
    .await;
    let (other, token) = create_test_user(
        &state.pool,
        "legacy-private-other",
        sakka_db::users::Role::User,
    )
    .await;
    for uid in [owner, other] {
        grant_space_role(&state.pool, uid, "news", "author").await;
    }
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "private",
        owner,
        true,
        "private",
    )
    .await;
    let path = tmp.path().join("content/news/general/private.typ");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    let router = crate::api::router(state);
    let response = router
        .oneshot(post_request(
            "/spaces/news/post-documents/resolve/general/private",
            Some(&token),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// Adoption reads the legacy source without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn adoption_reads_the_legacy_source_off_the_runtime_thread() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, token) = create_test_user(
        &state.pool,
        "legacy-held-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "held",
        owner,
        false,
        "public",
    )
    .await;
    let source = tmp.path().join("content/news/general/held.typ");
    let original = std::fs::read(&source).unwrap();
    let request = crate::api::router(state).oneshot(post_request(
        "/spaces/news/post-documents/resolve/general/held",
        Some(&token),
        serde_json::json!({}),
    ));
    let response = crate::test_fifo::assert_reads_off_runtime(&source, &original, request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}
