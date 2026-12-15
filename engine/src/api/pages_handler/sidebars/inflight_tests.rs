//! Held sidebar mutations must retain current operator authority to commit.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use sakka_content::page_document::PageDocument;
use sakka_content::sidebar_document::SidebarDraft;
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

async fn fixture(seed: bool) -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let theme = tmp.path().join("themes/news");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "[regions]\nsidebar=true\n").unwrap();
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "sidebar-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    if seed {
        sakka_db::sidebars::create(&state.pool, "sidebar", &draft("Original"))
            .await
            .unwrap();
    }
    (tmp, state, user_id, session)
}

fn draft(title: &str) -> SidebarDraft {
    SidebarDraft {
        title: title.into(),
        document: PageDocument {
            theme: Some("news".into()),
            ..Default::default()
        },
        targets: vec![],
    }
}

struct HeldRequest {
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    request: tokio::task::JoinHandle<axum::response::Response>,
    remaining: Bytes,
}

async fn hold_sidebar(app: Router, session: &str, mode: &str) -> HeldRequest {
    let (method, uri, payload) = match mode {
        "create" => (
            "POST",
            "/admin/sidebars",
            serde_json::json!({"title":"CTF{sidebar_create_after_password_revocation}","theme":"news"}),
        ),
        "save" => (
            "PUT",
            "/admin/sidebars/sidebar/editor",
            serde_json::json!({"draft": draft("CTF{sidebar_save_after_password_revocation}"),"expected_revision":0}),
        ),
        "publish" => (
            "POST",
            "/admin/sidebars/sidebar/publish",
            serde_json::json!({"expected_revision":0,"request_id":"ctf-sidebar-publish-after-revocation"}),
        ),
        _ => panic!("unknown sidebar mode"),
    };
    let body = serde_json::to_vec(&payload).unwrap();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(method)
        .uri(uri)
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
        .expect("sidebar request reached JSON body extraction");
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
        "SELECT COUNT(*) FROM publication_operations WHERE request_id='ctf-sidebar-publish-after-revocation'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

async fn assert_held_denied(mode: &str, password: bool) {
    let (_tmp, state, user_id, session) = fixture(mode != "create").await;
    let app = crate::api::router(state.clone());
    let held = hold_sidebar(app.clone(), &session, mode).await;
    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current":"test-password-xyz",
                    "new":"Synthetic-New-Sidebar-Password-2899!"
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
            "/admin/sidebars",
            Some(&session),
        ))
        .await
        .unwrap();
    assert_eq!(
        fresh.status(),
        if password {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::OK
        }
    );
    assert_eq!(finish(held).await, expected);
    let rows = sakka_db::sidebars::list(&state.pool).await.unwrap();
    match mode {
        "create" => assert!(rows.is_empty()),
        "save" => {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].title, "Original");
            assert_eq!(rows[0].revision, 0);
        }
        "publish" => {
            assert_eq!(rows.len(), 1);
            assert_eq!(queue_count(&state).await, 0);
        }
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn held_create_cannot_finish_after_password_change() {
    assert_held_denied("create", true).await;
}

#[tokio::test]
async fn held_save_cannot_finish_after_password_change() {
    assert_held_denied("save", true).await;
}

#[tokio::test]
async fn held_publish_cannot_enqueue_after_password_change() {
    assert_held_denied("publish", true).await;
}

#[tokio::test]
async fn held_create_cannot_finish_after_operator_removal() {
    assert_held_denied("create", false).await;
}

#[tokio::test]
async fn held_save_cannot_finish_after_operator_removal() {
    assert_held_denied("save", false).await;
}

#[tokio::test]
async fn held_publish_cannot_enqueue_after_operator_removal() {
    assert_held_denied("publish", false).await;
}

#[tokio::test]
async fn current_operator_can_create_save_and_publish() {
    let (_tmp, state, _, session) = fixture(false).await;
    let app = crate::api::router(state.clone());
    let created = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/sidebars",
            Some(&session),
            serde_json::json!({"title":"Current","theme":"news"}),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(created.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let created: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let slug = created["slug"].as_str().unwrap();
    let saved = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &format!("/admin/sidebars/{slug}/editor"),
            Some(&session),
            serde_json::json!({"draft":draft("Updated"),"expected_revision":0}),
        ))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let published = app
        .oneshot(crate::api::rbac_http_test::post_request(
            &format!("/admin/sidebars/{slug}/publish"),
            Some(&session),
            serde_json::json!({
                "expected_revision":1,
                "request_id":"ctf-sidebar-publish-after-revocation"
            }),
        ))
        .await
        .unwrap();
    let status = published.status();
    let body = axum::body::to_bytes(published.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(queue_count(&state).await, 1);
}

#[tokio::test]
async fn global_token_cannot_create_sidebar() {
    let (_tmp, state, _, _) = fixture(false).await;
    let request = Request::builder()
        .method("POST")
        .uri("/admin/sidebars")
        .header(header::AUTHORIZATION, "Bearer rbac-test-token")
        .extension(crate::api::local_peer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"title":"Global","theme":"news"}"#))
        .unwrap();
    let denied = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert!(
        sakka_db::sidebars::list(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
}
