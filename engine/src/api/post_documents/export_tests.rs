//! Protected downloads expose exact retained bytes only to the current author.
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, seed_space,
};
use axum::{body::to_bytes, http::StatusCode};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_documents::{self as store, CreateDocumentRequest};
use tempfile::TempDir;
use tower::ServiceExt;
#[tokio::test]
async fn export_tests_private_source_is_exact_protected_and_never_written_to_content() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "export-owner", sakka_db::users::Role::User).await;
    let (other, other_token) =
        create_test_user(&state.pool, "export-other", sakka_db::users::Role::User).await;
    for id in [uid, other] {
        grant_space_role(&state.pool, id, "news", "author").await;
    }
    let raw="---\r\ntitle = \"Private\" # retained\r\ndate = \"2026-10-27\"\r\ncustom = 17\n---\r\nSecret 😀\r\n".to_string();
    let doc = SourceEnvelope::parse(raw.clone()).unwrap().draft();
    let created = store::create_document(
        &state.pool,
        sakka_db::test_support::writer(&state.pool, uid)
            .await
            .grant(),
        CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            category: "articles".into(),
            slug: Some("private".into()),
            title_slug: None,
            document: doc,
        },
    )
    .await
    .unwrap();
    let router = crate::api::router(state);
    let path = format!(
        "/post-documents/{}/export?revision=1&format=source",
        created.post_id
    );
    let response = router
        .clone()
        .oneshot(get_request(&path, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert!(
        response.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    assert_eq!(
        to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap()
            .as_ref(),
        raw.as_bytes()
    );
    assert_eq!(
        router
            .clone()
            .oneshot(get_request(&path, Some(&other_token)))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        router
            .oneshot(get_request(&path, None))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert!(
        !tmp.path()
            .join("content/news/articles/private.typ")
            .exists()
    );
}

#[tokio::test]
async fn export_tests_bundle_restores_chosen_history_as_new_private_identity() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    for space in ["news", "copy"] {
        seed_space(&state.pool, tmp.path(), space, "public").await;
    }
    let (uid, token) =
        create_test_user(&state.pool, "bundle-owner", sakka_db::users::Role::User).await;
    for space in ["news", "copy"] {
        grant_space_role(&state.pool, uid, space, "author").await;
    }
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let raw = r#"---
title = "A" # keep
date = "2026-10-27"
unknown = 17
---
Historical A
"#
    .replace('\n', "\r\n");
    let first = store::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            category: "articles".into(),
            slug: Some("original".into()),
            title_slug: None,
            document: SourceEnvelope::parse(raw).unwrap().draft(),
        },
    )
    .await
    .unwrap();
    let mut newer = first.document.clone();
    newer.body = "Private B\n".into();
    store::save_document(&state.pool, actor.grant(), &first.post_id, "1", newer, None)
        .await
        .unwrap();
    let router = crate::api::router(state.clone());
    let path = format!(
        "/post-documents/{}/export?revision=1&format=bundle",
        first.post_id
    );
    let response = router
        .clone()
        .oneshot(get_request(&path, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let bundle: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(bundle["revisions"].as_array().unwrap().len(), 2);
    let uri = format!(
        "/spaces/copy/post-documents/import?category=articles&slug=copy&requestId={}&draftSessionId={}",
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4()
    );
    let post = |bytes: Vec<u8>| {
        axum::http::Request::builder()
            .method("POST")
            .uri(&uri)
            .header("content-type", "application/vnd.sakka.post-bundle+json")
            .header("cookie", format!("sakka_session={token}"))
            .body(axum::body::Body::from(bytes))
            .unwrap()
    };
    let response = router.clone().oneshot(post(bytes.to_vec())).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let restored: serde_json::Value = serde_json::from_slice(
        &to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_ne!(restored["postId"], first.post_id);
    assert_eq!(restored["document"]["body"], "Historical A\r\n");
    assert_eq!(restored["document"]["metadata"]["draft"], true);
    assert!(
        restored["document"]["frontmatter"]["raw"]
            .as_str()
            .unwrap()
            .contains("unknown = 17")
    );
    assert!(restored["publishedRevision"].is_null());
    assert!(restored["schedule"].is_null());
    let retried = router.clone().oneshot(post(bytes.to_vec())).await.unwrap();
    assert_eq!(retried.status(), StatusCode::OK);
    let retried: serde_json::Value = serde_json::from_slice(
        &to_bytes(retried.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(restored, retried);
    let mut corrupt = bundle;
    corrupt["revisions"][0]["rawPost"] = "Changed without matching hash".into();
    assert_eq!(
        router
            .oneshot(post(serde_json::to_vec(&corrupt).unwrap()))
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        store::get_document(&state.pool, &actor.reader(), &first.post_id)
            .await
            .unwrap()
            .document
            .body,
        "Private B\n"
    );
    assert!(!tmp.path().join("content/copy/articles/copy.typ").exists());
}
