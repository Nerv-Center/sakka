//! Real-router regression for a login-theme assignment completed after demotion.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use tokio::sync::{Notify, mpsc};
use tower::ServiceExt;

use crate::serve::AppState;

struct HeldBody {
    rx: mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<Notify>,
}

impl tokio_stream::Stream for HeldBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

#[tokio::test]
async fn held_login_theme_assignment_cannot_complete_after_admin_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("themes/CTF{inflight_login_theme}")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-theme-actor",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::users::create(
        &pool,
        "standing-theme-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-theme-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state.clone());
    let (tx, rx) = mpsc::channel(2);
    let started = Arc::new(Notify::new());
    let request = Request::builder()
        .method("PUT")
        .uri("/theme-assignments")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from_stream(HeldBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let pending = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    started.notified().await;

    assert!(
        sakka_db::users::update_role(&state.pool, actor, sakka_db::users::Role::User)
            .await
            .unwrap()
    );
    tx.send(Ok(Bytes::from_static(
        b"\"scope\":\"login\",\"theme_slug\":\"CTF{inflight_login_theme}\"}",
    )))
    .await
    .unwrap();
    drop(tx);
    assert_eq!(pending.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::theme_assignments::get(&state.pool, "login")
            .await
            .unwrap()
            .is_none()
    );
}
