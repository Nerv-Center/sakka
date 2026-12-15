//! A held Git restore must keep current credential and post-write authority.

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

struct Fixture {
    _tmp: tempfile::TempDir,
    state: Arc<crate::serve::AppState>,
    user_id: i64,
    session: String,
    version: String,
    original: String,
    path: std::path::PathBuf,
}

async fn fixture() -> Fixture {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "blog", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "git-restorer",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "blog", "space-admin").await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "blog",
        "general",
        "secret",
        user_id,
        false,
        "public",
    )
    .await;
    sqlx::query("UPDATE spaces SET git_remote='fixture' WHERE slug='blog'")
        .execute(&state.pool)
        .await
        .unwrap();
    let path = tmp.path().join("content/blog/general/secret.typ");
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        original.replace(
            "title = \"secret\"",
            "title = \"CTF{git_restore_after_password_revocation}\"",
        ),
    )
    .unwrap();
    let version = sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/blog/general/secret.typ"],
        "Synthetic older version",
    )
    .unwrap()
    .unwrap()
    .to_string();
    std::fs::write(&path, &original).unwrap();
    sakka_git::commit_to_codename(
        tmp.path(),
        "fixture",
        &["content/blog/general/secret.typ"],
        "Synthetic current version",
    )
    .unwrap();
    Fixture {
        _tmp: tmp,
        state,
        user_id,
        session,
        version,
        original,
        path,
    }
}

struct HeldRestore {
    body_tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    request: tokio::task::JoinHandle<axum::response::Response>,
}

async fn hold_restore(app: Router, session: &str) -> HeldRestore {
    let (body_tx, rx) = tokio::sync::mpsc::channel(2);
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method("POST")
        .uri("/git/restore")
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
        .expect("restore reached JSON body extraction");
    HeldRestore { body_tx, request }
}

async fn finish_restore(held: HeldRestore, version: &str) -> StatusCode {
    let tail = format!(
        "\"space\":\"blog\",\"category\":\"general\",\"slug\":\"secret\",\"version_id\":\"{version}\"}}"
    );
    held.body_tx.send(Ok(Bytes::from(tail))).await.unwrap();
    drop(held.body_tx);
    held.request.await.unwrap().status()
}

async fn assert_held_restore_denied(password: bool) {
    let f = fixture().await;
    let app = crate::api::router(f.state.clone());
    let held = hold_restore(app.clone(), &f.session).await;
    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&f.session),
                serde_json::json!({
                    "current": "test-password-xyz",
                    "new": "Synthetic-New-Git-Restore-3281!"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(changed.status(), StatusCode::OK);
    } else {
        sakka_db::permissions::delete(&f.state.pool, f.user_id, "blog")
            .await
            .unwrap();
    }
    let expected = if password {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::FORBIDDEN
    };
    assert_eq!(finish_restore(held, &f.version).await, expected);
    assert_eq!(std::fs::read_to_string(&f.path).unwrap(), f.original);
    let title: String = sqlx::query_scalar(
        "SELECT title FROM posts WHERE space='blog' AND category='general' AND slug='secret'",
    )
    .fetch_one(&f.state.pool)
    .await
    .unwrap();
    assert_eq!(title, "secret");
}

#[tokio::test]
async fn held_restore_cannot_publish_after_password_change() {
    assert_held_restore_denied(true).await;
}

#[tokio::test]
async fn held_restore_cannot_publish_after_space_grant_removal() {
    assert_held_restore_denied(false).await;
}

#[tokio::test]
async fn current_space_writer_can_restore_historical_post() {
    let f = fixture().await;
    let app = crate::api::router(f.state.clone());
    let result = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/git/restore",
            Some(&f.session),
            serde_json::json!({
                "space": "blog", "category": "general", "slug": "secret",
                "version_id": f.version
            }),
        ))
        .await
        .unwrap();
    assert_eq!(result.status(), StatusCode::OK);
    assert!(
        std::fs::read_to_string(&f.path)
            .unwrap()
            .contains("CTF{git_restore_after_password_revocation}")
    );
}
