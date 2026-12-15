//! Space-invitation creation held across membership revocation.

use axum::body::{Body, Bytes, to_bytes};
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

#[tokio::test]
async fn held_space_invitation_cannot_grant_after_admin_removal() {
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
        "space-invite-actor",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-invite-admin",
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
        "invite-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, standing, 3600)
        .await
        .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held = Request::builder()
        .method(Method::POST)
        .uri("/spaces/proof/invitations")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }))
        .unwrap();
    let in_flight = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("invitation request reached body extraction");

    let remove = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/admin/spaces/proof/permissions/{actor}"))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(remove).await.unwrap().status(), StatusCode::OK);
    body_tx
        .send(Ok(Bytes::from_static(b"\"role\":\"author\"}")))
        .await
        .unwrap();
    drop(body_tx);

    let response = in_flight.await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    eprintln!(
        "held space invitation: {status}: {}",
        String::from_utf8_lossy(&body)
    );
    assert!(matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
    let count: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM invitations WHERE invited_by=$1",
    ))
    .bind(actor)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0, "a denied invitation must not persist");
}
