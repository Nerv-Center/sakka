//! Page writes must keep their writer's credential current through persistence.

use super::*;
use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, std::task::Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

async fn base_fixture() -> (tempfile::TempDir, Arc<AppState>, String) {
    let tmp = tempfile::tempdir().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "page-writer",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, id, "news", "space-admin").await;
    (tmp, state, session)
}

async fn fixture() -> (tempfile::TempDir, Arc<AppState>, String, String, Value) {
    let (tmp, state, session) = base_fixture().await;
    let app = crate::api::router(state.clone());
    let created = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/spaces/news/pages",
            Some(&session),
            json!({"title":"Synthetic Page","slug":"synthetic-page"}),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(created.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let page: Value = serde_json::from_slice(&bytes).unwrap();
    (
        tmp,
        state,
        session,
        page["key"].as_str().unwrap().to_owned(),
        page,
    )
}

fn marker_draft(page: &Value) -> Value {
    let mut draft = page["draft"].clone();
    draft["document"]["sections"] = json!([{
        "id":"copy", "name":"Marker", "type":"text",
        "body":"CTF{space_page_saved_after_password_revocation}"
    }]);
    draft
}

#[tokio::test]
async fn space_page_save_rechecks_revoked_session() {
    let (_tmp, state, session, key, page) = fixture().await;
    let app = crate::api::router(state.clone());
    let payload = json!({"draft":marker_draft(&page),"expected_revision":1}).to_string();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let path = format!("/spaces/news/pages/{key}/editor");
    let held = tokio::spawn({
        let app = app.clone();
        let request = Request::builder()
            .method("PUT")
            .uri(&path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, format!("sakka_session={session}"))
            .body(Body::from_stream(ObservedBody {
                rx,
                started: started.clone(),
            }))
            .unwrap();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("Page save reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Page-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                &path,
                Some(&session)
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let stored = sakka_db::space_pages::get(&state.pool, "news", &key)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.revision, 1);
    assert!(
        !serde_json::to_string(&stored.draft)
            .unwrap()
            .contains("CTF{space_page_saved_after_password_revocation}")
    );
}

#[tokio::test]
async fn space_page_save_rechecks_current_writer_and_revision() {
    let (_tmp, state, session, key, page) = fixture().await;
    let app = crate::api::router(state.clone());
    let path = format!("/spaces/news/pages/{key}/editor");
    let body = json!({"draft":marker_draft(&page),"expected_revision":1});
    let saved = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &path,
            Some(&session),
            body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let stored = sakka_db::space_pages::get(&state.pool, "news", &key)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.revision, 2);
    assert!(
        serde_json::to_string(&stored.draft)
            .unwrap()
            .contains("CTF{space_page_saved_after_password_revocation}")
    );
    let stale = app
        .oneshot(crate::api::rbac_http_test::put_request(
            &path,
            Some(&session),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn space_page_create_rechecks_revoked_session() {
    let (_tmp, state, session) = base_fixture().await;
    let app = crate::api::router(state.clone());
    let marker = "CTF{space_page_created_after_password_revocation}";
    let payload = json!({"title":marker,"slug":"synthetic-page"}).to_string();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("POST")
        .uri("/spaces/news/pages")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("Page create reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Page-Create-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                "/spaces/news/pages",
                Some(&session)
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM space_pages WHERE space_slug='news' AND draft_title=$1",
    ))
    .bind(marker)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn space_page_create_rechecks_current_writer_and_slug_conflict() {
    let (_tmp, state, session) = base_fixture().await;
    let app = crate::api::router(state.clone());
    let body = json!({
        "title":"CTF{space_page_created_after_password_revocation}",
        "slug":"synthetic-page"
    });
    let created = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            "/spaces/news/pages",
            Some(&session),
            body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM space_pages WHERE space_slug='news' AND draft_title=$1",
    ))
    .bind("CTF{space_page_created_after_password_revocation}")
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    let duplicate = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/spaces/news/pages",
            Some(&session),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn space_page_publish_rechecks_revoked_session() {
    let (_tmp, state, session, key, page) = fixture().await;
    let app = crate::api::router(state.clone());
    let marker = "CTF{space_page_published_after_password_revocation}";
    let mut draft = page["draft"].clone();
    draft["document"]["sections"] = json!([{
        "id":"copy", "name":"Marker", "type":"text", "body":marker
    }]);
    let saved = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &format!("/spaces/news/pages/{key}/editor"),
            Some(&session),
            json!({"draft":draft,"expected_revision":1}),
        ))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);

    let payload =
        json!({"expected_revision":2,"request_id":"ctf-page-publish-after-revocation"}).to_string();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("POST")
        .uri(format!("/spaces/news/pages/{key}/publish"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("Page publication reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Page-Publish-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                &format!("/spaces/news/pages/{key}/editor"),
                Some(&session)
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM publication_operations WHERE resource_kind='space_page'",
    ))
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    let stored = sakka_db::space_pages::get(&state.pool, "news", &key)
        .await
        .unwrap()
        .unwrap();
    assert!(stored.published_revision.is_none());
}

#[tokio::test]
async fn space_page_publish_rechecks_current_writer_and_idempotency() {
    let (_tmp, state, session, key, _) = fixture().await;
    let app = crate::api::router(state.clone());
    let path = format!("/spaces/news/pages/{key}/publish");
    let body = json!({"expected_revision":1,"request_id":"page-publish-current-writer"});
    let first = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            &path,
            Some(&session),
            body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::ACCEPTED);
    let first_bytes = axum::body::to_bytes(first.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let first: Value = serde_json::from_slice(&first_bytes).unwrap();
    let retry = app
        .oneshot(crate::api::rbac_http_test::post_request(
            &path,
            Some(&session),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(retry.status(), StatusCode::ACCEPTED);
    let retry_bytes = axum::body::to_bytes(retry.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let retry: Value = serde_json::from_slice(&retry_bytes).unwrap();
    assert_eq!(retry["id"], first["id"]);
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM publication_operations WHERE resource_kind='space_page'",
    ))
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn held_delete_cannot_remove_space_page_after_password_revocation() {
    let (_tmp, state, session, key, _) = fixture().await;
    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("space-page-delete", "page-writer");
    let request = Request::builder()
        .method("DELETE")
        .uri(format!("/spaces/news/pages/{key}"))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held space Page delete must pass route admission")
        .unwrap();
    let user = sakka_db::users::find_by_username(&state.pool, "page-writer")
        .await
        .unwrap()
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, user.id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::space_pages::get(&state.pool, "news", &key)
            .await
            .unwrap()
            .is_some()
    );
    let reference_state: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT state FROM content_references WHERE key=$1",
    ))
    .bind(&key)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(reference_state, 0);
}

#[tokio::test]
async fn current_space_writer_can_delete_supporting_page() {
    let (_tmp, state, session, key, _) = fixture().await;
    let app = crate::api::router(state.clone());
    let request = Request::builder()
        .method("DELETE")
        .uri(format!("/spaces/news/pages/{key}"))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(request).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert!(
        sakka_db::space_pages::get(&state.pool, "news", &key)
            .await
            .unwrap()
            .is_none()
    );
    let reference_state: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT state FROM content_references WHERE key=$1",
    ))
    .bind(&key)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(reference_state, 2);
}
