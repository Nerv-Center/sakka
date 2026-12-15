//! Held role changes must retain current administrator authority.

use super::*;
use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
};
use serde_json::json;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = self.rx.poll_recv(cx);
        if matches!(next, Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        next
    }
}

#[tokio::test]
async fn revoked_admin_session_cannot_promote_another_account() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "role-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (target_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "role-target",
        sakka_db::users::Role::User,
    )
    .await;
    let app = crate::api::router(state.clone());
    let path = format!("/admin/users/{target_id}/role");
    let payload = json!({"role":"admin"}).to_string().into_bytes();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let held_request = Request::builder()
        .method("PATCH")
        .uri(&path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("role request reached body extraction");

    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({"current":"test-password-xyz", "new":"Synthetic-New-Role-Password-2814!"}),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(&path)
                .header(header::COOKIE, format!("sakka_session={session}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"role":"admin"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);

    tx.send(Ok(Bytes::copy_from_slice(&payload[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::users::find_by_id(&state.pool, target_id)
            .await
            .unwrap()
            .unwrap()
            .role,
        "user"
    );
}

#[tokio::test]
async fn current_admin_and_global_token_can_still_change_roles() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "role-control-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (target_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "role-control-target",
        sakka_db::users::Role::User,
    )
    .await;
    let app = crate::api::router(state.clone());
    let path = format!("/admin/users/{target_id}/role");
    let personal = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(&path)
                .header(header::COOKIE, format!("sakka_session={session}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"role":"admin"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(personal.status(), StatusCode::OK);
    let global = app
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(&path)
                .header(header::AUTHORIZATION, "Bearer rbac-test-token")
                .extension(crate::api::local_peer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"role":"user"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(global.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::users::find_by_id(&state.pool, target_id)
            .await
            .unwrap()
            .unwrap()
            .role,
        "user"
    );
}
