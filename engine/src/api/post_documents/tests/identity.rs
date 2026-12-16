//! Exercise first save, legacy live edits and record identity through the authenticated router.
use super::*;
#[tokio::test]
async fn document_identity_http_resolve_first_save_move_tombstone_and_legacy_live_edit() {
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
    let resolved = json_body(r).await;
    assert_eq!(resolved["kind"], "file");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let r = router
        .clone()
        .oneshot(post_request(
            uri,
            Some(&token),
            first_save_request(std::str::from_utf8(&original).unwrap()),
        ))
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
            serde_json::json!({"title":"Legacy edit"}),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let edited = std::fs::read(&source).unwrap();
    assert_eq!(
        sakka_content::content::source_envelope::SourceEnvelope::parse(
            String::from_utf8(edited.clone()).unwrap()
        )
        .unwrap()
        .metadata()
        .title,
        "Legacy edit"
    );
    let current = sakka_db::post_documents::get_document(
        &state.pool,
        &sakka_db::post_documents::DocumentReader::new(uid),
        id,
    )
    .await
    .unwrap();
    let r = router
        .clone()
        .oneshot(req(
            "PUT",
            &format!("/post-documents/{id}/location"),
            serde_json::json!({"expectedRevision":current.draft_revision,"category":"general","slug":"renamed"}),
        ))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let moved: serde_json::Value =
        serde_json::from_slice(&to_bytes(r.into_body(), 16 * 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(moved["postId"], id);
    assert_eq!(moved["draftRevision"], current.draft_revision);
    let moved_source = tmp.path().join("content/news/general/renamed.typ");
    assert!(!source.exists());
    assert_eq!(std::fs::read(&moved_source).unwrap(), edited);
    let removal_request = serde_json::json!({"expectedRevision":moved["draftRevision"],"requestId":uuid::Uuid::new_v4().to_string()});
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
    assert_eq!(std::fs::read(&moved_source).unwrap(), edited);
}

#[tokio::test]
async fn managed_first_save_checks_owner_before_inspecting_private_source_limits() {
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
            first_save_request(RAW),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// First save reads the legacy source without holding the runtime thread.
#[tokio::test]
async fn first_save_reads_the_legacy_source_off_the_runtime_thread() {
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
        first_save_request(std::str::from_utf8(&original).unwrap()),
    ));
    let (started, resume) =
        crate::api::post_documents::legacy_download::hold_source_read(tmp.path());
    let runtime_thread = std::thread::current().id();
    let response = tokio::spawn(request);
    let read_thread = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(
        read_thread, runtime_thread,
        "the source read held the runtime thread"
    );
    resume.send(()).unwrap();
    let response = response.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

pub(super) fn first_save_request(raw: &str) -> serde_json::Value {
    serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "draftSessionId": uuid::Uuid::new_v4().to_string(), "expectedSourceHash": sakka_db::post_documents::source_hash(raw),
        "document": sakka_content::content::source_envelope::SourceEnvelope::parse(raw.into()).unwrap().draft(),
    })
}
