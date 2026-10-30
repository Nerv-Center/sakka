//! Held navigation saves must retain current space customization authority.

use std::sync::Arc;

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

async fn fixture(
    role: sakka_db::users::Role,
) -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('nav-race','Nav Race','public')",
    ))
    .execute(&state.pool)
    .await
    .unwrap();
    let (id, session) =
        crate::api::rbac_http_test::create_test_user(&state.pool, "nav-writer", role).await;
    (tmp, state, id, session)
}

fn payload() -> serde_json::Value {
    serde_json::json!({
        "draft":{"version":1,"menus":{"header":[{
            "id":"marker",
            "label":"CTF{navigation_saved_after_password_revocation}",
            "target":{"kind":"url","url":"https://example.invalid/"}
        }]}},
        "expected_revision":0
    })
}

async fn held_save(
    app: axum::Router,
    session: &str,
) -> (
    tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    tokio::task::JoinHandle<axum::response::Response>,
    Bytes,
) {
    let body = serde_json::to_vec(&payload()).unwrap();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("PUT")
        .uri("/spaces/nav-race/navigation/editor")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let task = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::timeout(std::time::Duration::from_secs(3), started.notified())
        .await
        .expect("navigation save reached body extraction");
    (tx, task, Bytes::copy_from_slice(&body[1..]))
}

async fn finish(
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    task: tokio::task::JoinHandle<axum::response::Response>,
    remaining: Bytes,
) -> StatusCode {
    tx.send(Ok(remaining)).await.unwrap();
    drop(tx);
    task.await.unwrap().status()
}

async fn stored(state: &crate::serve::AppState) -> Option<String> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT draft_json FROM space_navigation WHERE space_slug='nav-race'",
    ))
    .fetch_optional(&state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn navigation_save_rechecks_revoked_session() {
    let (_tmp, state, _, session) = fixture(sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state.clone());
    let (tx, task, remaining) = held_save(app.clone(), &session).await;
    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            serde_json::json!({
                "current":"test-password-xyz",
                "new":"Synthetic-New-Navigation-Password-2814!"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/spaces/nav-race/navigation/editor")
                    .header(header::COOKIE, format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(finish(tx, task, remaining).await, StatusCode::UNAUTHORIZED);
    assert!(stored(&state).await.is_none());
}

#[tokio::test]
async fn navigation_save_rechecks_space_role_and_policy() {
    for revoke_membership in [true, false] {
        let (_tmp, state, id, session) = fixture(sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, id, "nav-race", "space-admin")
            .await
            .unwrap();
        let app = crate::api::router(state.clone());
        let (tx, task, remaining) = held_save(app, &session).await;
        if revoke_membership {
            sakka_db::permissions::delete(&state.pool, id, "nav-race")
                .await
                .unwrap();
        } else {
            sakka_db::settings::set(
                &state.pool,
                &sakka_db::settings::space_customization_key("nav-race"),
                "false",
            )
            .await
            .unwrap();
        }
        assert_eq!(finish(tx, task, remaining).await, StatusCode::FORBIDDEN);
        assert!(stored(&state).await.is_none());
    }
}

#[tokio::test]
async fn navigation_save_rechecks_current_admin_and_revision() {
    let (_tmp, state, _, session) = fixture(sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state.clone());
    let request = || {
        Request::builder()
            .method("PUT")
            .uri("/spaces/nav-race/navigation/editor")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, format!("sakka_session={session}"))
            .body(Body::from(payload().to_string()))
            .unwrap()
    };
    assert_eq!(
        app.clone().oneshot(request()).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(stored(&state).await.unwrap().contains("CTF{"));
    assert_eq!(
        app.oneshot(request()).await.unwrap().status(),
        StatusCode::CONFLICT
    );
}
