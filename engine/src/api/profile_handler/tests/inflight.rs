//! A profile write must recheck the presenting credential at persistence.

use super::*;
use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
};
use serde_json::json;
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

async fn fixture() -> (TempDir, Arc<AppState>, i64, String) {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "profile-writer",
        sakka_db::users::Role::User,
    )
    .await;
    (tmp, state, id, session)
}

#[tokio::test]
async fn profile_update_rechecks_revoked_session() {
    let (_tmp, state, id, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let payload = json!({
        "display_name":"CTF{profile_changed_after_password_revocation}",
        "public_contributions":true
    })
    .to_string();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("PATCH")
        .uri("/profile")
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
        .expect("profile PATCH reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Profile-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(crate::api::rbac_http_test::patch_request(
                "/profile",
                Some(&session),
                json!({"display_name":"fresh"})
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
    let stored = sakka_db::users::find_by_id(&state.pool, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.display_name, None);
    assert!(!stored.public_contributions);
}

#[tokio::test]
async fn profile_update_rechecks_current_user_and_partial_fields() {
    let (_tmp, state, id, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let first = app
        .clone()
        .oneshot(crate::api::rbac_http_test::patch_request(
            "/profile",
            Some(&session),
            json!({"display_name":"Synthetic Profile"}),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let second = app
        .oneshot(crate::api::rbac_http_test::patch_request(
            "/profile",
            Some(&session),
            json!({"public_contributions":true}),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let stored = sakka_db::users::find_by_id(&state.pool, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.display_name.as_deref(), Some("Synthetic Profile"));
    assert!(stored.public_contributions);
}
