//! Held remix writes must retain administrator authority through persistence.

use super::*;
use axum::{
    body::{Body, Bytes},
    http::{Request, header},
};
use serde_json::{Value, json};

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

async fn fixture() -> (tempfile::TempDir, Arc<AppState>, String) {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let session = admin_session(&state.pool).await;
    (tmp, state, session)
}

async fn hold_write(
    app: axum::Router,
    session: &str,
    method: &str,
    path: &str,
    payload: Value,
) -> (
    tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    tokio::task::JoinHandle<axum::response::Response>,
    Vec<u8>,
) {
    let payload = payload.to_string().into_bytes();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("remix write reached body extraction");
    (tx, held, payload[1..].to_vec())
}

async fn revoke(app: axum::Router, session: &str) {
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(session),
            json!({
                "current":"password123",
                "new":"Synthetic-New-Remix-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.oneshot(crate::api::rbac_http_test::get_request(
            "/admin/remixes/by-file/synthetic.jpg",
            Some(session),
        ))
        .await
        .unwrap()
        .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn remix_create_rechecks_revoked_admin_session() {
    let (_tmp, state, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let (tx, held, remaining) = hold_write(
        app.clone(),
        &session,
        "POST",
        "/admin/remixes",
        json!({
            "filename":"synthetic.jpg",
            "label":"CTF{remix_create_after_password_revocation}",
            "transforms":{}
        }),
    )
    .await;
    revoke(app, &session).await;
    tx.send(Ok(Bytes::from(remaining))).await.unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::media_remixes::list_for_file(&state.pool, "synthetic.jpg")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn remix_update_rechecks_revoked_admin_session() {
    let (_tmp, state, session) = fixture().await;
    let id =
        sakka_db::media_remixes::create(&state.pool, "synthetic.jpg", "Before revocation", "{}")
            .await
            .unwrap();
    let app = crate::api::router(state.clone());
    let (tx, held, remaining) = hold_write(
        app.clone(),
        &session,
        "PUT",
        &format!("/admin/remixes/{id}"),
        json!({
            "label":"CTF{remix_update_after_password_revocation}",
            "transforms":{}
        }),
    )
    .await;
    revoke(app, &session).await;
    tx.send(Ok(Bytes::from(remaining))).await.unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::media_remixes::get(&state.pool, id)
            .await
            .unwrap()
            .unwrap()
            .label,
        "Before revocation"
    );
}

#[tokio::test]
async fn remix_writes_keep_global_token_admin_policy() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let app = crate::api::router(state.clone());
    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/admin/remixes")
                .header(header::AUTHORIZATION, "Bearer rbac-test-token")
                .extension(crate::api::local_peer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"filename":"synthetic.jpg","label":"First","transforms":{}}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::OK);
    let value = response_json(create).await;
    let id = value["id"].as_i64().unwrap();
    let update = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/admin/remixes/{id}"))
                .header(header::AUTHORIZATION, "Bearer rbac-test-token")
                .extension(crate::api::local_peer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"label":"Second","transforms":{}}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(update.status(), StatusCode::OK);
    assert_eq!(response_json(update).await["label"], "Second");
}

#[tokio::test]
async fn held_remix_delete_cannot_finish_after_password_revocation() {
    let (_tmp, state, session) = fixture().await;
    let id = sakka_db::media_remixes::create(&state.pool, "synthetic.jpg", "Keep", "{}")
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("remix-delete", "admin1");
    let request = Request::builder()
        .method("DELETE")
        .uri(format!("/admin/remixes/{id}"))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held request must reach remix delete")
        .unwrap();
    revoke(app, &session).await;
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::media_remixes::get(&state.pool, id)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn current_admin_can_delete_remix() {
    let (_tmp, state, session) = fixture().await;
    let id = sakka_db::media_remixes::create(&state.pool, "synthetic.jpg", "Remove", "{}")
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/admin/remixes/{id}"))
                .header(header::COOKIE, format!("sakka_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        sakka_db::media_remixes::get(&state.pool, id)
            .await
            .unwrap()
            .is_none()
    );
}
