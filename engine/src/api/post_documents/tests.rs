//! Real router checks for private saves, CAS and route-bound space authority.
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, post_request, seed_space,
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tempfile::TempDir;
mod addresses;
mod awaited_builds;
mod draft_actions;
mod expected_user;
mod known_schedule;
mod proposals_gone;
mod resolve;
mod versions;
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
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE draft=FALSE")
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
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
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
    let status = result.status();
    let headers = result.headers().clone();
    let bytes = to_bytes(result.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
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
mod preview_page;
mod slots;

mod retained;

mod public_output;

mod audit;
mod publication_status;
/// User 0 holds no space grant and owns no post, so its writes find no post, as
/// for any caller who is not the owner. It presents no credential of its own, so
/// that answer is never 401. A post-id route gives the route policy no space to
/// check, so the store answers here.
#[tokio::test]
async fn post_document_http_global_token_write_gets_no_grant_answer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    seed_space(&state.pool, tmp.path(), "hidden", "private").await;
    let (uid, _) = create_test_user(
        &state.pool,
        "global-token-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    grant_space_role(&state.pool, uid, "hidden", "author").await;
    let owner = sakka_db::test_support::writer(&state.pool, uid).await;
    let router = crate::api::router(state.clone());
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    for (space, expected) in [
        ("news", StatusCode::NOT_FOUND),
        ("hidden", StatusCode::NOT_FOUND),
    ] {
        let saved = sakka_db::post_documents::create_document(
            &state.pool,
            owner.grant(),
            sakka_db::post_documents::CreateDocumentRequest {
                mode: sakka_db::post_documents::SaveMode {
                    kind: sakka_db::post_documents::SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space: space.into(),
                category: "articles".into(),
                slug: Some("entry".into()),
                title_slug: None,
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                document: document.clone(),
            },
        )
        .await
        .unwrap();
        let body = serde_json::json!({
            "expectedRevision": saved.draft_revision,
            "requestId": uuid::Uuid::new_v4().to_string(),
        });
        let request = Request::builder()
            .method("POST")
            .uri(format!("/post-documents/{}/publish", saved.post_id))
            .header("content-type", "application/json")
            .header("authorization", "Bearer rbac-test-token")
            .extension(crate::api::local_peer())
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected, "{space}");
    }
}

async fn author_router(name: &str) -> (TempDir, axum::Router, String) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(&state.pool, name, sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    (tmp, crate::api::router(state), token)
}
fn draft_titled(title: &str) -> sakka_content::content::source_envelope::DocumentDraft {
    let raw = format!(
        "---\ntitle = {}\ndate = \"2026-10-27\"\n---\nHello\n",
        toml_string(title)
    );
    sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
        .unwrap()
        .draft()
}
fn toml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap()
}
async fn json_body(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(
        &to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn post_document_http_first_save_at_a_used_address_is_address_in_use() {
    let (_tmp, router, token) = author_router("address-owner").await;
    let create = || {
        post_request(
            "/spaces/news/post-documents",
            Some(&token),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "category": "general",
                "slug": "taken",
                "document": draft_titled("Taken"),
            }),
        )
    };
    let first = router.clone().oneshot(create()).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let second = router.clone().oneshot(create()).await.unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(second).await["code"], "address_in_use");
}

#[tokio::test]
async fn post_document_http_first_save_without_slug_derives_it_from_the_title() {
    let (_tmp, router, token) = author_router("slug-owner").await;
    let create = |title: &str| {
        post_request(
            "/spaces/news/post-documents",
            Some(&token),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "category": "general",
                "document": draft_titled(title),
            }),
        )
    };
    let created = router.clone().oneshot(create("東京の夜市")).await.unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let state = json_body(created).await;
    assert_eq!(slug::slugify("東京の夜市"), "dong-jing-noye-shi");
    assert_eq!(state["location"]["slug"], "dong-jing-noye-shi");
    assert_eq!(state["location"]["category"], "general");
    let punctuation = router.clone().oneshot(create("!!! ???")).await.unwrap();
    assert_eq!(punctuation.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(punctuation).await["error"],
        "This title cannot be used as an address. Enter a slug in Settings."
    );
}
