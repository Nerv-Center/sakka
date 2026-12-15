//! Held TOTP setup confirmation after password revokes the presenting session.

use super::*;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: std::sync::Arc<tokio::sync::Notify>,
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
async fn held_confirm_cannot_store_secret_after_password_revokes_session() {
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let old_password = "Synthetic-Old-TOTP-Password-2839!";
    let password_hash = crate::api::auth::hash_password(old_password).unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "held-totp-enrollment",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let mut application = crate::serve::test_app_state(temporary.path(), pool.clone()).await;
    application.api_token_hash = Some(crate::api::auth::hash_password("synthetic-global").unwrap());
    let state = Arc::new(application);
    let secret = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
    state.totp_pending.lock().await.insert(
        user_id,
        (zeroize::Zeroizing::new(secret.into()), Instant::now()),
    );
    let code = totp_from_base32(secret)
        .unwrap()
        .generate_current()
        .unwrap();
    let app = crate::api::router(state.clone());

    let (body_tx, body_rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(2);
    let body_started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/auth/totp/setup/confirm")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: body_started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, body_started.notified())
        .await
        .expect("held request must pass authentication and reach body extraction");

    let password_change = Request::builder()
        .method(Method::PUT)
        .uri("/auth/password")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"current":"Synthetic-Old-TOTP-Password-2839!","new":"Synthetic-New-TOTP-Password-3948!"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(password_change).await.unwrap().status(),
        StatusCode::OK
    );
    let fresh = Request::builder()
        .method(Method::GET)
        .uri("/auth/totp/status")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(fresh).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    body_tx
        .send(Ok(Bytes::from(format!(r#""code":"{code}"}}"#))))
        .await
        .unwrap();
    drop(body_tx);
    let response = held.await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::totp::get_secret(&pool, user_id)
            .await
            .unwrap()
            .is_none()
    );
}
