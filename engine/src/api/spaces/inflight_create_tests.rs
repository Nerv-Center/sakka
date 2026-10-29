//! Space creation must recheck administrator authority after reading the body.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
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

#[tokio::test]
async fn held_space_create_cannot_finish_after_password_change() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-space-create-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = crate::api::router(state.clone());
    let body = br#"{"name":"Held Revoked Space","description":"CTF{space_created_after_password_revocation}","theme":"vanilla-base"}"#;
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/spaces")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), started.notified())
        .await
        .expect("space create reached JSON body extraction");
    let change = crate::api::rbac_http_test::put_request(
        "/auth/password",
        Some(&session),
        serde_json::json!({
            "current": "test-password-xyz",
            "new": "Synthetic-New-Space-Password-3928!"
        }),
    );
    assert_eq!(
        app.clone().oneshot(change).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(crate::api::rbac_http_test::get_request(
                "/auth/me",
                Some(&session)
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    tx.send(Ok(Bytes::copy_from_slice(&body[1..])))
        .await
        .unwrap();
    drop(tx);
    let response = held.await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let slug = "held-revoked-space";
    assert!(
        sakka_db::spaces::get(&state.pool, slug)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::permissions::get(&state.pool, user_id, slug)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::theme_assignments::get(&state.pool, &format!("space.{slug}"))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::categories::get(&state.pool, slug, "general")
            .await
            .unwrap()
            .is_none()
    );
    assert!(!tmp.path().join("content").join(slug).exists());
}

#[tokio::test]
async fn current_admin_creates_complete_space_through_router() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "current-space-create-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let request = Request::builder()
        .method("POST")
        .uri("/spaces")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"name":"Complete New Space","theme":"vanilla-base"}"#,
        ))
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let slug = "complete-new-space";
    assert!(
        sakka_db::spaces::get(&state.pool, slug)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        sakka_db::permissions::get(&state.pool, user_id, slug)
            .await
            .unwrap()
            .unwrap()
            .role,
        "space-admin"
    );
    assert_eq!(
        sakka_db::theme_assignments::get(&state.pool, &format!("space.{slug}"))
            .await
            .unwrap()
            .as_deref(),
        Some("vanilla-base")
    );
    assert!(
        sakka_db::categories::get(&state.pool, slug, "general")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        tmp.path()
            .join("content")
            .join(slug)
            .join("general")
            .is_dir()
    );
}

#[tokio::test]
async fn failed_creation_preserves_preexisting_content_directory() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "failed-space-create-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let original = tmp.path().join("content/occupied/general");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(original.join("original.txt"), "keep me").unwrap();
    sqlx::query("CREATE TRIGGER deny_occupied BEFORE INSERT ON categories WHEN NEW.space='occupied' BEGIN SELECT RAISE(FAIL, 'synthetic category failure'); END")
        .execute(&state.pool)
        .await
        .unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/spaces")
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::from(r#"{"name":"Occupied","theme":"vanilla-base"}"#))
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert!(response.status().is_server_error());
    assert_eq!(
        std::fs::read_to_string(original.join("original.txt")).unwrap(),
        "keep me"
    );
    assert!(
        sakka_db::spaces::get(&state.pool, "occupied")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::permissions::get(&state.pool, user_id, "occupied")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::theme_assignments::get(&state.pool, "space.occupied")
            .await
            .unwrap()
            .is_none()
    );
}
