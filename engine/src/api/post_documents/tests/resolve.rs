//! File resolution and first save through the authenticated router.
//! Opening preserves the file and creates no database document.
use super::*;

async fn fixture(role: &str) -> (TempDir, std::sync::Arc<crate::serve::AppState>, String) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "file-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", role).await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "file",
        uid,
        false,
        "public",
    )
    .await;
    std::fs::write(tmp.path().join("content/news/general/file.typ"), RAW).unwrap();
    (tmp, state, token)
}

fn body() -> serde_json::Value {
    serde_json::json!({"requestId": uuid::Uuid::new_v4().to_string(), "draftSessionId": uuid::Uuid::new_v4().to_string(), "expectedSourceHash": "captured", "document": sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into()).unwrap().draft()})
}
const URI: &str = "/spaces/news/post-documents/resolve/general/file";

#[tokio::test]
async fn resolve_returns_the_file_for_a_post_without_a_record() {
    let (_tmp, state, token) = fixture("author").await;
    let response = crate::api::router(state.clone())
        .oneshot(get_request(URI, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value = json_body(response).await;
    assert_eq!(value["kind"], "file");
    assert!(
        value["sourceHash"]
            .as_str()
            .is_some_and(|hash| !hash.is_empty())
    );
    assert_eq!(value["status"]["state"], "published");
    assert_eq!(value["document"]["body"], "Hello\r\n");
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(heads, 0);
}

#[tokio::test]
async fn resolve_returns_the_record_once_saved() {
    let (_tmp, state, token) = fixture("author").await;
    let router = crate::api::router(state);
    let opened = json_body(
        router
            .clone()
            .oneshot(get_request(URI, Some(&token)))
            .await
            .unwrap(),
    )
    .await;
    let mut request = body();
    request["expectedSourceHash"] = opened["sourceHash"].clone();
    let saved = router
        .clone()
        .oneshot(post_request(URI, Some(&token), request))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = json_body(saved).await;
    let response = router
        .oneshot(get_request(URI, Some(&token)))
        .await
        .unwrap();
    assert_eq!(
        json_body(response).await,
        serde_json::json!({"kind":"record", "document": saved})
    );
}

#[tokio::test]
async fn resolve_reports_an_unsupported_source_with_the_reason() {
    let (tmp, state, token) = fixture("author").await;
    std::fs::write(
        tmp.path().join("content/news/general/file.typ"),
        "---\ntitle = \"Broken\"\n----\nBody",
    )
    .unwrap();
    let response = crate::api::router(state)
        .oneshot(get_request(URI, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error = json_body(response).await;
    assert_eq!(error["code"], "unsupported_source");
    assert_eq!(
        error["error"],
        "This post's settings block does not end with a line of exactly ---"
    );
}

#[tokio::test]
async fn resolve_of_a_missing_post_is_not_found() {
    let (tmp, state, token) = fixture("author").await;
    std::fs::remove_file(tmp.path().join("content/news/general/file.typ")).unwrap();
    let response = crate::api::router(state)
        .oneshot(get_request(URI, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(json_body(response).await["code"], "missing");
}

#[tokio::test]
async fn first_save_needs_write_access_to_the_space() {
    let (_tmp, state, token) = fixture("reader").await;
    let response = crate::api::router(state)
        .oneshot(post_request(URI, Some(&token), body()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn first_save_of_a_private_post_keeps_it_readable_to_its_readers() {
    let (tmp, state, token) = fixture("author").await;
    let raw = RAW.replace("custom = 17", "visibility = \"private\"\ncustom = 17");
    std::fs::write(tmp.path().join("content/news/general/file.typ"), &raw).unwrap();
    sqlx::query("UPDATE posts SET visibility='private' WHERE space='news' AND category='general' AND slug='file'").execute(&state.pool).await.unwrap();
    let (reader, reader_token) =
        create_test_user(&state.pool, "file-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader, "news", "reader").await;
    let bit = sakka_db::post_access::ensure_bit_index(&state.pool, "news", "general", "file")
        .await
        .unwrap();
    sakka_db::post_access::grant(&state.pool, reader, bit)
        .await
        .unwrap();
    let router = crate::api::router(state);
    let public_uri = "/spaces/news/general/posts/file";
    let before = router
        .clone()
        .oneshot(get_request(public_uri, Some(&reader_token)))
        .await
        .unwrap();
    assert_eq!(before.status(), StatusCode::OK);
    let before = json_body(before).await;
    let mut document = sakka_content::content::source_envelope::SourceEnvelope::parse(raw.clone())
        .unwrap()
        .draft();
    document.body = "Unsaved-to-site edit".into();
    let saved = router.clone().oneshot(post_request(URI, Some(&token), serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(), "draftSessionId": uuid::Uuid::new_v4().to_string(), "expectedSourceHash": sakka_db::post_documents::source_hash(&raw), "document": document,
    }))).await.unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let after = router
        .oneshot(get_request(public_uri, Some(&reader_token)))
        .await
        .unwrap();
    assert_eq!(after.status(), StatusCode::OK);
    let after = json_body(after).await;
    assert!(before["body"].as_str().unwrap().contains("Hello"));
    assert_eq!(after["body"], before["body"]);
    assert_eq!(after["info"]["title"], before["info"]["title"]);
}
