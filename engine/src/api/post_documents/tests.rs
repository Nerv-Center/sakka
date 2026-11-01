//! Real router checks for private saves, CAS and route-bound space authority.
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, post_request, seed_space,
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tempfile::TempDir;
use tower::ServiceExt;
const RAW: &str =
    "---\r\ntitle = \"Private\" # keep\r\ndate = \"2026-10-27\"\r\ncustom = 17\n---\r\nHello\r\n";
#[tokio::test]
async fn post_document_http_private_create_save_and_conflict() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "document-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let body = serde_json::json!({"requestId":uuid::Uuid::new_v4().to_string(),"draftSessionId":uuid::Uuid::new_v4().to_string(),"category":"general","slug":"private","document":document});
    let unauth = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents",
            None,
            body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    let created = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents",
            Some(&token),
            body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let first: serde_json::Value = serde_json::from_slice(
        &to_bytes(created.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(first["draftRevision"], "1");
    assert_eq!(first["document"]["body"], "Hello\r\n");
    assert!(!tmp.path().join("content/news/general/private.typ").exists());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let id = first["postId"].as_str().unwrap();
    let uri = format!("/post-documents/{id}");
    let mut draft = first["document"].clone();
    draft["body"] = "Edited\n".into();
    let payload = serde_json::json!({"expectedRevision":"1","requestId":uuid::Uuid::new_v4().to_string(),"document":draft});
    let put = |value: &serde_json::Value| {
        Request::builder()
            .method("PUT")
            .uri(&uri)
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::from(value.to_string()))
            .unwrap()
    };
    let saved = router.clone().oneshot(put(&payload)).await.unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let repeated = router.clone().oneshot(put(&payload)).await.unwrap();
    assert_eq!(repeated.status(), StatusCode::OK);
    let mut stale = payload.clone();
    stale["requestId"] = uuid::Uuid::new_v4().to_string().into();
    let conflict = router.clone().oneshot(put(&stale)).await.unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let error: serde_json::Value =
        serde_json::from_slice(&to_bytes(conflict.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(error["code"], "conflict");
    let (_, other) = create_test_user(
        &state.pool,
        "document-outsider",
        sakka_db::users::Role::User,
    )
    .await;
    let denied = router
        .clone()
        .oneshot(get_request(&uri, Some(&other)))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let mut forged = body;
    forged["space"] = "other".into();
    let rejected = router
        .oneshot(post_request(
            "/spaces/news/post-documents",
            Some(&token),
            forged,
        ))
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn post_document_http_transient_preview_is_scoped_and_creates_no_article() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "preview-document-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let mut document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    document.body = "*Hello*".into();
    let body = serde_json::json!({"draftSessionId":uuid::Uuid::new_v4().to_string(),"document":document,"localRevision":7,"dependencyKey":"helpers-A"});
    let result = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents/preview",
            Some(&token),
            body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(result.status(), StatusCode::OK);
    assert_eq!(result.headers().get("cache-control").unwrap(), "no-store");
    let json: serde_json::Value = serde_json::from_slice(
        &to_bytes(result.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["localRevision"], 7);
    assert_eq!(json["dependencyKey"], "helpers-A");
    assert!(json["html"].as_str().unwrap().contains("Hello"));
    assert_eq!(json["diagnostics"], serde_json::json!([]));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert!(!tmp.path().join("content/news/general/private.typ").exists());
    let mut missing = body.clone();
    missing["document"]["body"] =
        "#csv(\"/sakka-data/00000000-0000-0000-0000-000000000001.csv\")".into();
    let failed = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents/preview",
            Some(&token),
            missing,
        ))
        .await
        .unwrap();
    assert_eq!(failed.status(), StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(
        &to_bytes(failed.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(json["html"].is_null());
    assert!(!json["diagnostics"].as_array().unwrap().is_empty());
    grant_space_role(&state.pool, uid, "news", "reader").await;
    let denied = router
        .oneshot(post_request(
            "/spaces/news/post-documents/preview",
            Some(&token),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
}

mod identity;

mod retained;

mod public_output;
