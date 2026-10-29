//! Real-router regression for a bundle freeze held across demotion.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use tokio::sync::{Notify, mpsc};
use tower::ServiceExt;

const URI: &str = "/bundles/ctf_inflight_bundle/freeze";
const INITIAL: &str = "// Synthetic bundle for a disposable site\n#let marker = 1\n";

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
async fn held_bundle_freeze_cannot_write_after_admin_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-bundle-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-bundle-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-bundle-token",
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
        "standing-bundle-token",
        &sakka_auth::sha256_hex(&standing_token),
        "user",
        None,
    )
    .await
    .unwrap();
    let lib = tmp.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let file = lib.join("ctf_inflight_bundle.typ");
    std::fs::write(&file, INITIAL).unwrap();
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
    tx.send(Ok(Bytes::from_static(b"\"frozen\":true}")))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(pending.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), INITIAL);

    let current = Request::builder()
        .method("PUT")
        .uri(URI)
        .header("authorization", format!("Bearer {standing_token}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"frozen":true}"#))
        .unwrap();
    assert_eq!(
        crate::api::router(state)
            .oneshot(current)
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .starts_with("// @frozen\n")
    );
}
