//! Held Portal saves must recheck the presenting credential at persistence.

use super::*;
use axum::body::Bytes;
use axum::http::header;

pub(super) struct ObservedBody {
    pub(super) rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    pub(super) started: Arc<tokio::sync::Notify>,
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

pub(super) async fn fixture() -> (tempfile::TempDir, Arc<crate::serve::AppState>, String) {
    let (tmp, state, _) = app().await;
    let (id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "portal-space-admin",
        sakka_db::users::Role::User,
    )
    .await;
    sakka_db::permissions::set(&state.pool, id, "news", "space-admin")
        .await
        .unwrap();
    (tmp, state, session)
}

fn marker_draft() -> serde_json::Value {
    let mut value = draft();
    value["document"]["sections"][0]["body"] = json!("CTF{portal_saved_after_password_revocation}");
    value
}

#[tokio::test]
async fn portal_save_rechecks_revoked_session() {
    let (_tmp, state, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let payload = json!({"draft":marker_draft(),"expected_revision":0}).to_string();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload.as_bytes()[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("PUT")
        .uri("/spaces/news/portal/editor")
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
        .expect("Portal save reached body extraction");
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Portal-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/spaces/news/portal/editor")
                    .header(header::COOKIE, format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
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
    assert!(
        sakka_db::space_portals::get(&state.pool, "news")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn portal_save_rechecks_current_space_admin_and_revision() {
    let (_tmp, state, session) = fixture().await;
    let body = json!({"draft":marker_draft(),"expected_revision":0});
    let (saved, response) = call(
        state.clone(),
        &session,
        "PUT",
        "/spaces/news/portal/editor",
        body.clone(),
    )
    .await;
    assert_eq!(saved, StatusCode::OK, "{response}");
    assert_eq!(response["revision"], 1);
    let stored = sakka_db::space_portals::get(&state.pool, "news")
        .await
        .unwrap()
        .unwrap();
    assert!(
        serde_json::to_string(&stored.draft)
            .unwrap()
            .contains("CTF{portal_saved_after_password_revocation}")
    );
    let (stale, _) = call(state, &session, "PUT", "/spaces/news/portal/editor", body).await;
    assert_eq!(stale, StatusCode::CONFLICT);
}
