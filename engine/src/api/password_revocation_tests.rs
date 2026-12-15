//! Password changes must revoke every credential that can act as the account.

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<axum::body::Bytes, std::io::Error>>,
    started: std::sync::Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<axum::body::Bytes, std::io::Error>;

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
async fn password_change_revokes_personal_token_before_admin_invitation() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let old_password = "Synthetic-Old-Password-2839!";
    let password_hash = crate::api::auth::hash_password(old_password).unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "synthetic-admin",
        &password_hash,
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let personal_token = sakka_auth::generate_token();
    let token_hash = sakka_auth::sha256_hex(&personal_token);
    sakka_db::api_tokens::create(
        &pool,
        user_id,
        "synthetic-automation",
        &token_hash,
        "user",
        None,
    )
    .await
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    let change = Request::builder()
        .method(Method::PUT)
        .uri("/auth/password")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"current":"Synthetic-Old-Password-2839!","new":"Synthetic-New-Password-3948!"}"#,
        ))
        .unwrap();
    let changed = app.clone().oneshot(change).await.unwrap();
    assert_eq!(changed.status(), StatusCode::OK);

    let invite = Request::builder()
        .method(Method::POST)
        .uri("/admin/invitations")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {personal_token}"))
        .body(Body::from(r#"{"role":"admin","scope_type":"site"}"#))
        .unwrap();
    let response = app.oneshot(invite).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    eprintln!("stale personal token invitation status: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!String::from_utf8_lossy(&body).contains("token_hash"));
}

#[tokio::test]
async fn in_flight_token_creation_cannot_mint_after_password_change() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let old_password = "Synthetic-Old-Password-2839!";
    let password_hash = crate::api::auth::hash_password(old_password).unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "synthetic-inflight-admin",
        &password_hash,
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let old_token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        user_id,
        "old-token",
        &sakka_auth::sha256_hex(&old_token),
        "user",
        None,
    )
    .await
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    // Token admission reads the request origin, which only the outer
    // network layer inserts.
    let app = crate::api::apply_global_limits(crate::api::router(state.clone()), state);

    // The body extractor polls only after the auth middleware has accepted
    // the old token. Hold the JSON body open until revocation commits.
    let (body_tx, body_rx) =
        tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(2);
    let body_started = std::sync::Arc::new(tokio::sync::Notify::new());
    let stream = ObservedBody {
        rx: body_rx,
        started: body_started.clone(),
    };
    body_tx
        .send(Ok(axum::body::Bytes::from_static(b"{")))
        .await
        .unwrap();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/auth/tokens")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {old_token}"))
        .body(Body::from_stream(stream))
        .unwrap();
    let in_flight = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, body_started.notified())
        .await
        .expect("in-flight request reached body extraction");

    let change = Request::builder()
        .method(Method::PUT)
        .uri("/auth/password")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"current":"Synthetic-Old-Password-2839!","new":"Synthetic-New-Password-3948!"}"#,
        ))
        .unwrap();
    assert_eq!(app.oneshot(change).await.unwrap().status(), StatusCode::OK);
    body_tx
        .send(Ok(axum::body::Bytes::from_static(
            b"\"name\":\"ctf-successor-token\",\"scope\":\"user\"}",
        )))
        .await
        .unwrap();
    drop(body_tx);
    let response = in_flight.await.unwrap();
    eprintln!("in-flight token creation status: {}", response.status());
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn in_flight_invitation_cannot_grant_admin_after_password_change() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let password_hash = crate::api::auth::hash_password("Synthetic-Old-Password-2839!").unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "synthetic-inflight-inviter",
        &password_hash,
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let old_token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        user_id,
        "old-token",
        &sakka_auth::sha256_hex(&old_token),
        "user",
        None,
    )
    .await
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);
    let (body_tx, body_rx) =
        tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(2);
    let body_started = std::sync::Arc::new(tokio::sync::Notify::new());
    let stream = ObservedBody {
        rx: body_rx,
        started: body_started.clone(),
    };
    body_tx
        .send(Ok(axum::body::Bytes::from_static(b"{")))
        .await
        .unwrap();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/admin/invitations")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {old_token}"))
        .body(Body::from_stream(stream))
        .unwrap();
    let in_flight = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, body_started.notified())
        .await
        .expect("in-flight invitation reached body extraction");

    let change = Request::builder()
        .method(Method::PUT)
        .uri("/auth/password")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"current":"Synthetic-Old-Password-2839!","new":"Synthetic-New-Password-3948!"}"#,
        ))
        .unwrap();
    assert_eq!(app.oneshot(change).await.unwrap().status(), StatusCode::OK);
    body_tx
        .send(Ok(axum::body::Bytes::from_static(
            b"\"role\":\"admin\",\"scope_type\":\"site\"}",
        )))
        .await
        .unwrap();
    drop(body_tx);
    let response = in_flight.await.unwrap();
    eprintln!("in-flight admin invitation status: {}", response.status());
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
