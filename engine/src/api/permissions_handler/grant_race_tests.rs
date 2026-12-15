//! Real-router regressions for access grants held across space-role removal.

use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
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

async fn fixture() -> (
    tempfile::TempDir,
    sakka_db::Pool,
    axum::Router,
    i64,
    i64,
    String,
    String,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('proof','Proof','private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    let actor = sakka_db::users::create(
        &pool,
        "space-grant-actor",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let target = sakka_db::users::create(
        &pool,
        "ctf-held-grant-target",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&pool, actor, "proof", "space-admin")
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, standing, "proof", "space-admin")
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "grant-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let standing_session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &standing_session, standing, 3600)
        .await
        .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    (
        tmp,
        pool,
        crate::api::router(state),
        actor,
        target,
        token,
        standing_session,
    )
}

async fn hold_request(
    app: axum::Router,
    method: Method,
    uri: String,
    token: &str,
) -> (
    tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    tokio::task::JoinHandle<axum::response::Response>,
) {
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let in_flight = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("request reached body extraction");
    (tx, in_flight)
}

async fn remove_actor(app: axum::Router, actor: i64, standing_session: &str) {
    let request = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/admin/spaces/proof/permissions/{actor}"))
        .header(header::COOKIE, format!("sakka_session={standing_session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn held_direct_permission_grant_fails_after_space_admin_removal() {
    let (_tmp, pool, app, actor, target, token, standing_session) = fixture().await;
    let uri = format!("/admin/spaces/proof/permissions/{target}");
    let authorized = Request::builder()
        .method(Method::PUT)
        .uri(&uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(r#"{"role":"reader"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(authorized).await.unwrap().status(),
        StatusCode::OK
    );
    sakka_db::permissions::delete(&pool, target, "proof")
        .await
        .unwrap();

    let (tx, held) = hold_request(app.clone(), Method::PUT, uri, &token).await;
    remove_actor(app, actor, &standing_session).await;
    tx.send(Ok(Bytes::from_static(b"\"role\":\"editor\"}")))
        .await
        .unwrap();
    drop(tx);
    let response = held.await.unwrap();
    assert!(matches!(
        response.status(),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
    assert!(
        sakka_db::permissions::get(&pool, target, "proof")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn held_member_invite_fails_after_space_admin_removal() {
    let (_tmp, pool, app, actor, target, token, standing_session) = fixture().await;
    let (tx, held) = hold_request(
        app.clone(),
        Method::POST,
        "/spaces/proof/members".into(),
        &token,
    )
    .await;
    remove_actor(app, actor, &standing_session).await;
    tx.send(Ok(Bytes::from_static(
        b"\"username\":\"ctf-held-grant-target\",\"role\":\"editor\"}",
    )))
    .await
    .unwrap();
    drop(tx);
    let response = held.await.unwrap();
    assert!(matches!(
        response.status(),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
    assert!(
        sakka_db::permissions::get(&pool, target, "proof")
            .await
            .unwrap()
            .is_none()
    );
}
