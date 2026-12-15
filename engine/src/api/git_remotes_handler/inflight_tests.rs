//! A held remote write must retain current operator authority at persistence.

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
    fixture_for("git-remote-operator").await
}

async fn fixture_for(
    username: &str,
) -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        username,
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    (tmp, state, user_id, session)
}

async fn seed_remote(state: &crate::serve::AppState) {
    let now = sakka_content::dates::now_seconds();
    sakka_db::git_remotes::insert(
        &state.pool,
        &sakka_db::git_remotes::GitRemoteRow {
            codename: "synthetic-remote".into(),
            remote_url: "https://example.invalid/original.git".into(),
            auth_method: "none".into(),
            username: "original".into(),
            token: String::new(),
            created_at: now,
            updated_at: now,
        },
    )
    .await
    .unwrap();
}

struct HeldRemote {
    body_tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    request: tokio::task::JoinHandle<axum::response::Response>,
}

async fn hold_remote(app: Router, session: &str, update: bool) -> HeldRemote {
    let (body_tx, rx) = tokio::sync::mpsc::channel(2);
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(if update { "PUT" } else { "POST" })
        .uri(if update {
            "/admin/git-remotes/synthetic-remote"
        } else {
            "/admin/git-remotes"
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
    HeldRemote { body_tx, request }
}

async fn finish_remote(held: HeldRemote, update: bool) -> StatusCode {
    let suffix = if update {
        b"\"username\":\"CTF{git_remote_update_after_password_revocation}\"}".as_slice()
    } else {
        b"\"codename\":\"synthetic-remote\",\"remote_url\":\"https://example.invalid/new.git\",\"username\":\"CTF{git_remote_create_after_password_revocation}\"}".as_slice()
    };
    held.body_tx
        .send(Ok(Bytes::copy_from_slice(suffix)))
        .await
        .unwrap();
    drop(held.body_tx);
    held.request.await.unwrap().status()
}

async fn held_write_cannot_finish_after_revocation(update: bool, password: bool) {
    let (_tmp, state, user_id, session) = fixture().await;
    if update {
        seed_remote(&state).await;
    }
    let app = crate::api::router(state.clone());
    let held = hold_remote(app.clone(), &session, update).await;
    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current": "test-password-xyz",
                    "new": "Synthetic-New-Remote-Password-9341!"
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
    let fresh = app
        .oneshot(crate::api::rbac_http_test::get_request(
            "/admin/git-remotes",
            Some(&session),
        ))
        .await
        .unwrap();
    let expected = if password {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::FORBIDDEN
    };
    assert_eq!(fresh.status(), expected);
    assert_eq!(finish_remote(held, update).await, expected);
    let stored = sakka_db::git_remotes::get(&state.pool, "synthetic-remote")
        .await
        .unwrap();
    if update {
        assert_eq!(stored.unwrap().username, "original");
    } else {
        assert!(stored.is_none());
    }
}

#[tokio::test]
async fn held_create_cannot_finish_after_password_change() {
    held_write_cannot_finish_after_revocation(false, true).await;
}

#[tokio::test]
async fn held_update_cannot_finish_after_password_change() {
    held_write_cannot_finish_after_revocation(true, true).await;
}

#[tokio::test]
async fn held_create_cannot_finish_after_operator_removal() {
    held_write_cannot_finish_after_revocation(false, false).await;
}

#[tokio::test]
async fn held_update_cannot_finish_after_operator_removal() {
    held_write_cannot_finish_after_revocation(true, false).await;
}

#[tokio::test]
async fn current_operator_can_create_and_update_remote() {
    let (_tmp, state, _, session) = fixture().await;
    let app = crate::api::router(state.clone());
    let created = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/git-remotes",
            Some(&session),
            serde_json::json!({
                "codename": "synthetic-remote",
                "remote_url": "https://example.invalid/original.git"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let updated = app
        .oneshot(crate::api::rbac_http_test::put_request(
            "/admin/git-remotes/synthetic-remote",
            Some(&session),
            serde_json::json!({"username": "current-operator"}),
        ))
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::git_remotes::get(&state.pool, "synthetic-remote")
            .await
            .unwrap()
            .unwrap()
            .username,
        "current-operator"
    );
}

#[tokio::test]
async fn invalid_remote_inputs_do_not_mutate_rows() {
    let (_tmp, state, _, session) = fixture().await;
    seed_remote(&state).await;
    let app = crate::api::router(state.clone());
    for (uri, payload) in [
        (
            "/admin/git-remotes",
            serde_json::json!({"codename": "bad/name", "remote_url": "https://example.invalid/new.git"}),
        ),
        (
            "/admin/git-remotes/synthetic-remote",
            serde_json::json!({"remote_url": "file:///tmp/private"}),
        ),
    ] {
        let request = if uri == "/admin/git-remotes" {
            crate::api::rbac_http_test::post_request(uri, Some(&session), payload)
        } else {
            crate::api::rbac_http_test::put_request(uri, Some(&session), payload)
        };
        let result = app.clone().oneshot(request).await.unwrap();
        assert_eq!(result.status(), StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        sakka_db::git_remotes::get(&state.pool, "synthetic-remote")
            .await
            .unwrap()
            .unwrap()
            .username,
        "original"
    );
}

async fn held_delete_cannot_finish_after_revocation(password: bool) {
    let username = if password {
        "git-remote-delete-password"
    } else {
        "git-remote-delete-operator"
    };
    let (_tmp, state, user_id, session) = fixture_for(username).await;
    seed_remote(&state).await;
    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("git-remote-delete", username);
    let held_request = Request::builder()
        .method("DELETE")
        .uri("/admin/git-remotes/synthetic-remote")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held request must reach remote deletion")
        .unwrap();
    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current": "test-password-xyz",
                    "new": "Synthetic-New-Remote-Delete-4912!"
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
    resume.send(()).unwrap();
    let expected = if password {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::FORBIDDEN
    };
    assert_eq!(held.await.unwrap().status(), expected);
    assert!(
        sakka_db::git_remotes::get(&state.pool, "synthetic-remote")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn held_delete_cannot_finish_after_password_change() {
    held_delete_cannot_finish_after_revocation(true).await;
}

#[tokio::test]
async fn held_delete_cannot_finish_after_operator_removal() {
    held_delete_cannot_finish_after_revocation(false).await;
}

#[tokio::test]
async fn current_operator_can_delete_remote() {
    let (_tmp, state, _, session) = fixture_for("git-remote-delete-current").await;
    seed_remote(&state).await;
    let app = crate::api::router(state.clone());
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/admin/git-remotes/synthetic-remote")
                .header(header::COOKIE, format!("sakka_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        sakka_db::git_remotes::get(&state.pool, "synthetic-remote")
            .await
            .unwrap()
            .is_none()
    );
}
