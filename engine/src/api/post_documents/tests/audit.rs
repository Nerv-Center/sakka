//! Audit rows the post document routes commit with their changes.
use super::*;
use sakka_db::post_documents::PostDocumentState;
use std::sync::Arc;

async fn author() -> (TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "audit-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    (tmp, state, uid, token)
}

async fn post_rows(
    state: &crate::serve::AppState,
    action: &str,
) -> Vec<(i64, String, Option<String>)> {
    sqlx::query_as(
        "SELECT user_id,resource_id,detail FROM audit_log WHERE resource_type='post' AND action=$1 ORDER BY id",
    )
    .bind(action)
    .fetch_all(&state.pool)
    .await
    .unwrap()
}

async fn send(
    state: &Arc<crate::serve::AppState>,
    token: &str,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={token}"))
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
}

async fn create(
    state: &Arc<crate::serve::AppState>,
    token: &str,
    slug: Option<&str>,
    title: &str,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "draftSessionId": uuid::Uuid::new_v4().to_string(),
        "category": "general",
        "document": draft_titled(title),
    });
    if let Some(slug) = slug {
        body["slug"] = slug.into();
    }
    let (status, body) = send(state, token, "POST", "/spaces/news/post-documents", body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn save(
    state: &Arc<crate::serve::AppState>,
    token: &str,
    document: &serde_json::Value,
    title: &str,
) -> serde_json::Value {
    let body = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "expectedRevision": document["draftRevision"],
        "document": retitled(document, title),
    });
    let uri = format!("/post-documents/{}", document["postId"].as_str().unwrap());
    let (status, body) = send(state, token, "PUT", &uri, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// The draft `document` (a create or save response) holds, with its title
/// set to `title`. A save must send back the stored front matter as it is.
fn retitled(document: &serde_json::Value, title: &str) -> serde_json::Value {
    let mut draft = document["document"].clone();
    draft["metadata"]["title"] = title.into();
    draft
}

#[tokio::test]
async fn explicit_save_writes_post_update_on_the_address_after_the_save() {
    let (_tmp, state, uid, token) = author().await;
    let first = create(&state, &token, None, "First title").await;
    let _second = save(&state, &token, &first, "Second title").await;
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![(uid, "news/general/second-title".into(), None)]
    );
}

#[tokio::test]
async fn automatic_save_writes_no_row() {
    let (_tmp, state, _uid, token) = author().await;
    let first = create(&state, &token, None, "First title").await;
    let body = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "expectedRevision": first["draftRevision"],
        "kind": "automatic",
        "editSession": "audit-session",
        "document": retitled(&first, "Second title"),
    });
    let uri = format!("/post-documents/{}", first["postId"].as_str().unwrap());
    let (status, response) = send(&state, &token, "PUT", &uri, body).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert!(post_rows(&state, "post.update").await.is_empty());
}

#[tokio::test]
async fn replayed_save_writes_one_row() {
    let (_tmp, state, uid, token) = author().await;
    let first = create(&state, &token, Some("audited"), "Audited").await;
    let request_id = uuid::Uuid::new_v4().to_string();
    let body = serde_json::json!({
        "requestId": request_id,
        "expectedRevision": first["draftRevision"],
        "document": retitled(&first, "Audited again"),
    });
    let uri = format!("/post-documents/{}", first["postId"].as_str().unwrap());
    let (first_status, _) = send(&state, &token, "PUT", &uri, body.clone()).await;
    let (second_status, _) = send(&state, &token, "PUT", &uri, body).await;
    assert_eq!(first_status, StatusCode::OK);
    assert_eq!(second_status, StatusCode::OK);
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![(uid, "news/general/audited".into(), None)]
    );
}

#[tokio::test]
async fn publish_writes_post_publish_once() {
    let (_tmp, state, uid, token) = author().await;
    let first = create(&state, &token, Some("audited"), "Audited").await;
    let body = serde_json::json!({
        "expectedRevision": "1",
        "requestId": uuid::Uuid::new_v4().to_string(),
    });
    let uri = format!(
        "/post-documents/{}/publish",
        first["postId"].as_str().unwrap()
    );
    let (first_status, _) = send(&state, &token, "POST", &uri, body.clone()).await;
    let (second_status, _) = send(&state, &token, "POST", &uri, body).await;
    assert_eq!(first_status, StatusCode::ACCEPTED);
    assert_eq!(second_status, StatusCode::ACCEPTED);
    assert_eq!(
        post_rows(&state, "post.publish").await,
        vec![(uid, "news/general/audited".into(), None)]
    );
}

#[tokio::test]
async fn unpublish_writes_post_update_once() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let document: PostDocumentState = serde_json::from_value(created).unwrap();
    super::draft_actions::make_live(&state.pool, uid, &document).await;
    let body = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "expectedLiveVersion": 1,
    });
    let uri = format!("/post-documents/{}/unpublish", document.post_id);
    let (first_status, _) = send(&state, &token, "POST", &uri, body.clone()).await;
    let (second_status, _) = send(&state, &token, "POST", &uri, body).await;
    assert_eq!(first_status, StatusCode::ACCEPTED);
    assert_eq!(second_status, StatusCode::ACCEPTED);
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![(
            uid,
            "news/general/audited".into(),
            Some("Unpublished".into())
        )]
    );
}

#[tokio::test]
async fn create_writes_post_create_once() {
    let (_tmp, state, uid, token) = author().await;
    let body = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "draftSessionId": uuid::Uuid::new_v4().to_string(),
        "category": "general",
        "slug": "audited",
        "document": draft_titled("Audited"),
    });
    let first = send(
        &state,
        &token,
        "POST",
        "/spaces/news/post-documents",
        body.clone(),
    )
    .await;
    let second = send(&state, &token, "POST", "/spaces/news/post-documents", body).await;
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(second.0, StatusCode::OK, "{}", second.1);
    assert_eq!(
        post_rows(&state, "post.create").await,
        vec![(uid, "news/general/audited".into(), None)]
    );
}

#[tokio::test]
async fn bundle_import_writes_post_create() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let post_id = created["postId"].as_str().unwrap();
    let export_uri = format!("/post-documents/{post_id}/export?revision=1&format=bundle");
    let export = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&export_uri)
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(export.status(), StatusCode::OK);
    let bundle = to_bytes(export.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let import_uri = format!(
        "/spaces/news/post-documents/import?category=general&slug=imported&requestId={}&draftSessionId={}",
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    );
    let imported = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&import_uri)
                .header("content-type", "application/json")
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::from(bundle))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(imported.status(), StatusCode::OK);
    let _imported_body: serde_json::Value = serde_json::from_slice(
        &to_bytes(imported.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        post_rows(&state, "post.create").await,
        vec![
            (uid, "news/general/audited".into(), None),
            (
                uid,
                "news/general/imported".into(),
                Some("Imported from a bundle".into())
            ),
        ]
    );
}

#[tokio::test]
async fn first_save_writes_post_update_on_the_file_address() {
    let (tmp, state, uid, token) = author().await;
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
    let path = tmp.path().join("content/news/general/original.typ");
    let raw = std::fs::read_to_string(path).unwrap();
    let (status, body) = send(
        &state,
        &token,
        "POST",
        "/spaces/news/post-documents/resolve/general/original",
        super::identity::first_save_request(&raw),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![(uid, "news/general/original".into(), None)]
    );
}

#[tokio::test]
async fn schedule_and_cancel_write_post_update() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let due =
        sakka_content::dates::utc_seconds_z(sakka_content::dates::now_seconds() + 86_400).unwrap();
    let schedule_body = serde_json::json!({
        "expectedRevision": "1",
        "expectedScheduleVersion": null,
        "dueAt": due,
        "requestId": uuid::Uuid::new_v4().to_string(),
    });
    let post_id = created["postId"].as_str().unwrap();
    let (schedule_status, schedule) = send(
        &state,
        &token,
        "PUT",
        &format!("/post-documents/{post_id}/schedule"),
        schedule_body,
    )
    .await;
    assert_eq!(schedule_status, StatusCode::OK, "{schedule}");
    let (cancel_status, cancelled) = send(
        &state,
        &token,
        "DELETE",
        &format!("/post-documents/{post_id}/schedule"),
        serde_json::json!({"expectedScheduleVersion": schedule["version"]}),
    )
    .await;
    assert_eq!(cancel_status, StatusCode::OK, "{cancelled}");
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![
            (
                uid,
                "news/general/audited".into(),
                Some(format!("Scheduled for {due}"))
            ),
            (
                uid,
                "news/general/audited".into(),
                Some("Schedule cancelled".into())
            ),
        ]
    );
}

#[tokio::test]
async fn restore_writes_post_update_naming_the_source() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let _saved = save(&state, &token, &created, "Audited again").await;
    let (status, body) = send(
        &state,
        &token,
        "POST",
        &format!(
            "/post-documents/{}/restore",
            created["postId"].as_str().unwrap()
        ),
        serde_json::json!({"expectedRevision":"2","revision":"1"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![
            (uid, "news/general/audited".into(), None),
            (
                uid,
                "news/general/audited".into(),
                Some("Restored revision 1".into())
            ),
        ]
    );
}

#[tokio::test]
async fn discard_writes_post_update() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let document: PostDocumentState = serde_json::from_value(created.clone()).unwrap();
    super::draft_actions::make_live(&state.pool, uid, &document).await;
    let _saved = save(&state, &token, &created, "Audited again").await;
    let (status, body) = send(
        &state,
        &token,
        "POST",
        &format!(
            "/post-documents/{}/discard",
            created["postId"].as_str().unwrap()
        ),
        serde_json::json!({"expectedRevision":"2"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![
            (uid, "news/general/audited".into(), None),
            (
                uid,
                "news/general/audited".into(),
                Some("Draft discarded".into())
            ),
        ]
    );
}

#[tokio::test]
async fn move_writes_post_update_on_the_new_address() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let (status, body) = send(
        &state,
        &token,
        "PUT",
        &format!(
            "/post-documents/{}/location",
            created["postId"].as_str().unwrap()
        ),
        serde_json::json!({"expectedRevision":"1","category":"general","slug":"moved"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        post_rows(&state, "post.update").await,
        vec![(
            uid,
            "news/general/moved".into(),
            Some("Moved from news/general/audited".into())
        )]
    );
}

#[tokio::test]
async fn delete_writes_post_delete() {
    let (_tmp, state, uid, token) = author().await;
    let created = create(&state, &token, Some("audited"), "Audited").await;
    let (status, body) = send(
        &state,
        &token,
        "DELETE",
        &format!("/post-documents/{}", created["postId"].as_str().unwrap()),
        serde_json::json!({
            "expectedRevision": "1",
            "requestId": uuid::Uuid::new_v4().to_string(),
        }),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(
        post_rows(&state, "post.delete").await,
        vec![(
            uid,
            "news/general/audited".into(),
            Some("Moved to trash".into())
        )]
    );
}

#[tokio::test]
async fn older_delete_route_on_a_document_writes_post_delete() {
    let (_tmp, state, uid, token) = author().await;
    let _created = create(&state, &token, Some("audited"), "Audited").await;
    let (status, body) = send(
        &state,
        &token,
        "DELETE",
        "/spaces/news/general/posts/audited",
        serde_json::Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        post_rows(&state, "post.delete").await,
        vec![(
            uid,
            "news/general/audited".into(),
            Some("Moved to trash".into())
        )]
    );
}

#[tokio::test]
async fn older_delete_route_on_a_file_post_writes_post_delete() {
    let (tmp, state, uid, token) = author().await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "filed",
        uid,
        false,
        "public",
    )
    .await;
    let (status, body) = send(
        &state,
        &token,
        "DELETE",
        "/spaces/news/general/posts/filed",
        serde_json::Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        tmp.path().join(".trash/news/general/filed.typ").exists(),
        "the file moved to the trash"
    );
    assert_eq!(
        post_rows(&state, "post.delete").await,
        vec![(
            uid,
            "news/general/filed".into(),
            Some("Moved to trash".into())
        )]
    );
}

#[tokio::test]
async fn a_schedule_for_a_passed_time_is_refused_and_writes_nothing() {
    let (_tmp, state, _, token) = author().await;
    let created = create(&state, &token, Some("late"), "Late").await;
    let (status, body) = send(
        &state,
        &token,
        "PUT",
        &format!(
            "/post-documents/{}/schedule",
            created["postId"].as_str().unwrap()
        ),
        serde_json::json!({
            "expectedRevision": "1",
            "expectedScheduleVersion": null,
            "dueAt": "2020-01-01T00:00:00Z",
            "requestId": uuid::Uuid::new_v4().to_string(),
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body,
        serde_json::json!({"code": "invalid", "error": "The publish time has passed."})
    );
    assert_eq!(post_rows(&state, "post.update").await, vec![]);
}
