//! Real-router regression for held customization-policy writes.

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

async fn fixture() -> (tempfile::TempDir, Arc<AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "customization-actor",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::users::create(
        &pool,
        "standing-customization-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-customization-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    sakka_db::spaces::insert(
        &pool,
        &sakka_db::spaces::SpaceRow {
            slug: "proof-space".into(),
            name: "Proof Space".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();
    sakka_db::settings::set(
        &pool,
        &sakka_db::settings::space_customization_key("proof-space"),
        "false",
    )
    .await
    .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    (tmp, state, actor, token)
}

async fn start_held_write(
    state: Arc<AppState>,
    token: &str,
) -> (
    mpsc::Sender<Result<Bytes, std::io::Error>>,
    tokio::task::JoinHandle<axum::response::Response>,
) {
    let app = crate::api::router(state);
    let (tx, rx) = mpsc::channel(2);
    let started = Arc::new(Notify::new());
    let request = Request::builder()
        .method("PUT")
        .uri("/admin/spaces/proof-space/customization-policy")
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
    (tx, pending)
}

async fn finish_held_write(
    tx: mpsc::Sender<Result<Bytes, std::io::Error>>,
    pending: tokio::task::JoinHandle<axum::response::Response>,
) -> axum::response::Response {
    tx.send(Ok(Bytes::from_static(b"\"allow_space_admins\":true}")))
        .await
        .unwrap();
    drop(tx);
    pending.await.unwrap()
}

async fn allowed(state: &AppState) -> bool {
    sakka_db::settings::space_admin_customization_allowed(&state.pool, "proof-space").await
}

#[tokio::test]
async fn held_policy_write_cannot_complete_after_admin_demotion() {
    let (_tmp, state, actor, token) = fixture().await;
    let (tx, pending) = start_held_write(state.clone(), &token).await;
    sakka_db::users::update_role(&state.pool, actor, sakka_db::users::Role::User)
        .await
        .unwrap();
    assert_eq!(
        finish_held_write(tx, pending).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert!(!allowed(&state).await);
}

#[tokio::test]
async fn held_policy_write_cannot_cross_private_space_change() {
    let (_tmp, state, _actor, token) = fixture().await;
    let (tx, pending) = start_held_write(state.clone(), &token).await;
    let mut space = sakka_db::spaces::get(&state.pool, "proof-space")
        .await
        .unwrap()
        .unwrap();
    space.visibility = "private".parse().unwrap();
    sakka_db::spaces::update(&state.pool, "proof-space", &space)
        .await
        .unwrap();
    assert_eq!(
        finish_held_write(tx, pending).await.status(),
        StatusCode::NOT_FOUND
    );
    assert!(!allowed(&state).await);
}
