//! Context fingerprints and historical drafts stay behind authoring authorization.
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, seed_space,
};
use axum::{body::to_bytes, http::StatusCode};
use tempfile::TempDir;
use tower::ServiceExt;

#[tokio::test]
async fn first_save_captures_only_recovered_legacy_source() {
    use crate::api::rbac_http_test::post_request;
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "first-save-reader",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "entry",
        uid,
        false,
        "public",
    )
    .await;
    std::fs::create_dir_all(tmp.path().join("content/news/general")).unwrap();
    std::fs::write(
        tmp.path().join("content/news/general/entry.typ"),
        "---\ntitle = 'Recovered'\ndate = '2026-11-11'\n---\nRecovered body",
    )
    .unwrap();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &state.pool)
        .await
        .unwrap();
    let (mut captured, resume) = crate::api::auth::credential_race_tests::install(
        "legacy-adoption-capture",
        &state.project_dir.to_string_lossy(),
    );
    let raw = "---\ntitle = 'Recovered'\ndate = '2026-11-11'\n---\nRecovered body";
    let payload = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "draftSessionId": uuid::Uuid::new_v4().to_string(), "expectedSourceHash": sakka_db::post_documents::source_hash(raw),
        "document": sakka_content::content::source_envelope::SourceEnvelope::parse(raw.into()).unwrap().draft(),
    });
    let reading = tokio::spawn(crate::api::router(state).oneshot(post_request(
        "/spaces/news/post-documents/resolve/general/entry",
        Some(&token),
        payload,
    )));
    let premature = tokio::time::timeout(std::time::Duration::from_millis(150), &mut captured)
        .await
        .is_ok();
    drop(gate);
    if !premature {
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, &mut captured)
            .await
            .unwrap()
            .unwrap();
    }
    resume.send(()).unwrap();
    let response = reading.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!premature, "first save froze an unresolved source");
}

#[tokio::test]
async fn draft_preview_waits_for_source_recovery_before_capture() {
    use crate::api::rbac_http_test::post_request;
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "preview-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(
        "---\ntitle = \"Preview\"\ndate = \"2026-11-11\"\n---\nHello".into(),
    )
    .unwrap()
    .draft();
    let gate = crate::mutation_store::recovery::acquire(tmp.path(), &state.pool)
        .await
        .unwrap();
    let (mut captured, resume) = crate::api::auth::credential_race_tests::install(
        "document-source-capture",
        &state.project_dir.to_string_lossy(),
    );
    let request = post_request(
        "/spaces/news/post-documents/preview",
        Some(&token),
        serde_json::json!({
            "draftSessionId": uuid::Uuid::new_v4().to_string(), "document": document,
            "localRevision": 1, "dependencyKey": "test"
        }),
    );
    let reading = tokio::spawn(crate::api::router(state).oneshot(request));
    let premature = tokio::time::timeout(std::time::Duration::from_millis(200), &mut captured)
        .await
        .is_ok();
    drop(gate);
    if !premature {
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, &mut captured)
            .await
            .unwrap()
            .unwrap();
    }
    reading.abort();
    let _ = reading.await;
    drop(resume);
    assert!(
        !premature,
        "preview captured sources while recovery owned the project"
    );
}
#[tokio::test]
async fn preview_context_follows_actual_helpers_without_exposing_source() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "context-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state);
    let path = "/spaces/news/post-documents/preview-context";
    let response = router
        .clone()
        .oneshot(get_request(path, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let first: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(first["dependencyFingerprint"].as_str().unwrap().len(), 64);
    std::fs::create_dir(tmp.path().join("lib")).unwrap();
    std::fs::write(tmp.path().join("lib/custom.typ"), "#let secret_helper = 17").unwrap();
    let response = router
        .clone()
        .oneshot(get_request(path, Some(&token)))
        .await
        .unwrap();
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    let second: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_ne!(first, second);
    assert!(
        !String::from_utf8(bytes.to_vec())
            .unwrap()
            .contains("secret_helper")
    );
    assert_eq!(
        router
            .oneshot(get_request(path, None))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}
