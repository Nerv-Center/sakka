//! A held operator configuration request must keep current write authority.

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
        "git-config-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    (tmp, state, user_id, session)
}

struct HeldConfig {
    body_tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    request: tokio::task::JoinHandle<axum::response::Response>,
}

async fn hold_config(app: Router, session: &str) -> HeldConfig {
    let (body_tx, rx) = tokio::sync::mpsc::channel(2);
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("PUT")
        .uri("/git/config")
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
    HeldConfig { body_tx, request }
}

async fn finish_config(held: HeldConfig) -> StatusCode {
    held.body_tx
        .send(Ok(Bytes::from_static(
            b"\"username\":\"CTF{git_config_after_password_revocation}\"}",
        )))
        .await
        .unwrap();
    drop(held.body_tx);
    held.request.await.unwrap().status()
}

#[tokio::test]
async fn held_git_config_write_cannot_finish_after_password_change() {
    let (tmp, state, _user_id, session) = fixture().await;
    let app = crate::api::router(state);
    let held = hold_config(app.clone(), &session).await;
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            serde_json::json!({
                "current": "test-password-xyz",
                "new": "Synthetic-New-Git-Password-4529!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .oneshot(crate::api::rbac_http_test::get_request(
            "/git/config",
            Some(&session),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);
    let status = finish_config(held).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        !std::fs::read_to_string(tmp.path().join("sakka.toml"))
            .unwrap()
            .contains("CTF{")
    );
}

#[tokio::test]
async fn held_git_config_write_cannot_finish_after_operator_removal() {
    let (tmp, state, user_id, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let held = hold_config(app.clone(), &session).await;
    assert!(
        sakka_db::operators::revoke(&state.pool, user_id)
            .await
            .unwrap()
    );
    let fresh = app
        .oneshot(crate::api::rbac_http_test::get_request(
            "/git/config",
            Some(&session),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::FORBIDDEN);
    let status = finish_config(held).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        !std::fs::read_to_string(tmp.path().join("sakka.toml"))
            .unwrap()
            .contains("CTF{")
    );
}

#[tokio::test]
async fn current_operator_can_update_git_config_but_global_token_cannot() {
    let (tmp, state, _user_id, session) = fixture().await;
    let app = crate::api::router(state);
    let valid = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/git/config",
            Some(&session),
            serde_json::json!({"username": "current-operator"}),
        ))
        .await
        .unwrap();
    assert_eq!(valid.status(), StatusCode::OK);
    let before = std::fs::read_to_string(tmp.path().join("sakka.toml")).unwrap();
    assert!(before.contains("current-operator"));

    let global = Request::builder()
        .method("PUT")
        .uri("/git/config")
        .header(header::AUTHORIZATION, "Bearer rbac-test-token")
        .extension(crate::api::local_peer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"username":"global-token"}"#))
        .unwrap();
    let denied = app.oneshot(global).await.unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("sakka.toml")).unwrap(),
        before
    );
}

#[tokio::test]
async fn invalid_git_config_fields_do_not_change_config() {
    let (tmp, state, _user_id, session) = fixture().await;
    let app = crate::api::router(state);
    let before = std::fs::read_to_string(tmp.path().join("sakka.toml")).unwrap();
    for payload in [
        serde_json::json!({"remote_url": "file:///tmp/private"}),
        serde_json::json!({"ssh_key_path": "relative/key"}),
    ] {
        let response = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/git/config",
                Some(&session),
                payload,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            std::fs::read_to_string(tmp.path().join("sakka.toml")).unwrap(),
            before
        );
    }
}
