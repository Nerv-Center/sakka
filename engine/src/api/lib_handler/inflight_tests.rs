//! Real-router regression for a library write held across operator demotion.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use tokio::sync::{Notify, mpsc};
use tower::ServiceExt;

const URI: &str = "/lib/ctf_inflight_library";
const CONTENT: &str = "#let proof = \"CTF{inflight_library_module}\"\n";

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
async fn held_library_put_cannot_plant_file_after_operator_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-library-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-library-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&pool, actor).await.unwrap();
    sakka_db::operators::grant(&pool, standing).await.unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-library-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let standing_token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        standing,
        "standing-library-token",
        &sakka_auth::sha256_hex(&standing_token),
        "user",
        None,
    )
    .await
    .unwrap();
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state.clone());
    let (tx, rx) = mpsc::channel(2);
    let started = Arc::new(Notify::new());
    let request = Request::builder()
        .method("PUT")
        .uri(URI)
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
        b"\"content\":\"#let proof = \\\"CTF{inflight_library_module}\\\"\\n\"}",
    )))
    .await
    .unwrap();
    drop(tx);
    let path = tmp.path().join("lib").join("ctf_inflight_library.typ");
    assert_eq!(pending.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(!path.exists());

    let current = Request::builder()
        .method("PUT")
        .uri(URI)
        .header("authorization", format!("Bearer {standing_token}"))
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({"content": CONTENT}).to_string(),
        ))
        .unwrap();
    assert_eq!(
        crate::api::router(state)
            .oneshot(current)
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), CONTENT);
}
