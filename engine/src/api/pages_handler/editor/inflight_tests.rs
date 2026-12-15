//! Held editor requests must recheck operator authority at their final write.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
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

async fn fixture() -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "editor-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    sakka_db::page_drafts::create(
        &state.pool,
        "game",
        &super::initial_draft("Game", "blank-sections"),
        "blank-sections",
    )
    .await
    .unwrap();
    (tmp, state, user_id, session)
}

struct HeldRequest {
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    request: tokio::task::JoinHandle<axum::response::Response>,
    remaining: Bytes,
}

async fn hold_editor(app: Router, session: &str, publish: bool) -> HeldRequest {
    let payload = if publish {
        serde_json::json!({
            "expected_revision": 0,
            "request_id": "ctf-page-publish-after-revocation"
        })
    } else {
        let mut draft =
            serde_json::to_value(super::initial_draft("Game", "blank-sections")).unwrap();
        draft["title"] = "CTF{page_draft_saved_after_password_revocation}".into();
        serde_json::json!({"draft": draft, "expected_revision": 0})
    };
    let body = serde_json::to_vec(&payload).unwrap();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(if publish { "POST" } else { "PUT" })
        .uri(if publish {
            "/admin/pages/game/publish"
        } else {
            "/admin/pages/game/editor"
        })
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let request = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("operator request reached JSON body extraction");
    HeldRequest {
        tx,
        request,
        remaining: Bytes::copy_from_slice(&body[1..]),
    }
}

async fn finish(held: HeldRequest) -> StatusCode {
    held.tx.send(Ok(held.remaining)).await.unwrap();
    drop(held.tx);
    held.request.await.unwrap().status()
}

async fn queue_count(state: &crate::serve::AppState) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM publication_operations WHERE request_id='ctf-page-publish-after-revocation'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

async fn assert_held_denied(publish: bool, password: bool) {
    let (_tmp, state, user_id, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let held = hold_editor(app.clone(), &session, publish).await;
    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current": "test-password-xyz",
                    "new": "Synthetic-New-Editor-Password-2814!"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(changed.status(), StatusCode::OK);
    } else {
        assert!(
            sakka_db::operators::revoke(&state.pool, user_id)
                .await
                .unwrap()
        );
    }
    let expected = if password {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::FORBIDDEN
    };
    let fresh = app
        .oneshot(crate::api::rbac_http_test::get_request(
            "/admin/pages/game/editor",
            Some(&session),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), expected);
    assert_eq!(finish(held).await, expected);
    let draft = sakka_db::page_drafts::get(&state.pool, "game")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(draft.revision, 0);
    assert_eq!(draft.draft.title, "Game");
    assert_eq!(queue_count(&state).await, 0);
}

#[tokio::test]
async fn held_draft_save_cannot_finish_after_password_change() {
    assert_held_denied(false, true).await;
}

#[tokio::test]
async fn held_draft_save_cannot_finish_after_operator_removal() {
    assert_held_denied(false, false).await;
}

#[tokio::test]
async fn held_publish_cannot_enqueue_after_password_change() {
    assert_held_denied(true, true).await;
}

#[tokio::test]
async fn held_publish_cannot_enqueue_after_operator_removal() {
    assert_held_denied(true, false).await;
}

#[tokio::test]
async fn current_operator_can_save_and_publish() {
    let (_tmp, state, _, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let save = crate::api::rbac_http_test::put_request(
        "/admin/pages/game/editor",
        Some(&session),
        serde_json::json!({
            "draft": super::initial_draft("Updated", "blank-sections"),
            "expected_revision": 0
        }),
    );
    assert_eq!(
        app.clone().oneshot(save).await.unwrap().status(),
        StatusCode::OK
    );
    let publish = crate::api::rbac_http_test::post_request(
        "/admin/pages/game/publish",
        Some(&session),
        serde_json::json!({
            "expected_revision": 1,
            "request_id": "ctf-page-publish-after-revocation"
        }),
    );
    assert_eq!(
        app.oneshot(publish).await.unwrap().status(),
        StatusCode::ACCEPTED
    );
    assert_eq!(queue_count(&state).await, 1);
}
