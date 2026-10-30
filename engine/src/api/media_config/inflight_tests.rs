//! Real-router regression for a held media-backend write after demotion.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use tokio::sync::{Notify, mpsc};
use tower::ServiceExt;

const URI: &str = "/media/config";
const FLAG: &str = "CTF{inflight_media_backend}";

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
async fn held_media_backend_put_cannot_finish_after_operator_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-media-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-media-operator",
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
        "held-media-token",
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
        "standing-media-token",
        &sakka_auth::sha256_hex(&standing_token),
        "user",
        None,
    )
    .await
    .unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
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
    let rest = format!(
        "\"name\":\"ctf_inflight_media_backend\",\"type\":\"local\",\"public_url\":\"https://example.invalid/{FLAG}\"}}"
    );
    tx.send(Ok(Bytes::from(rest))).await.unwrap();
    drop(tx);
    assert_eq!(pending.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let saved = sakka_content::config::SiteConfig::load(tmp.path()).unwrap();
    assert!(
        !saved
            .media
            .backends
            .contains_key("ctf_inflight_media_backend")
    );

    let current = Request::builder()
        .method("PUT")
        .uri(URI)
        .header("authorization", format!("Bearer {standing_token}"))
        .header("content-type", "application/json")
        .body(Body::from(format!(
            "{{\"name\":\"ctf_inflight_media_backend\",\"type\":\"local\",\"public_url\":\"https://example.invalid/{FLAG}\"}}"
        )))
        .unwrap();
    assert_eq!(
        crate::api::router(state)
            .oneshot(current)
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let saved = sakka_content::config::SiteConfig::load(tmp.path()).unwrap();
    assert_eq!(
        saved.media.backends["ctf_inflight_media_backend"]
            .public_url
            .as_deref(),
        Some("https://example.invalid/CTF{inflight_media_backend}")
    );
}
