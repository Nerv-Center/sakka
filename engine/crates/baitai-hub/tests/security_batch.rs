//! Exploit regressions for the standalone job hub's role and resource bounds.

#![allow(clippy::unwrap_used, reason = "integration test helpers")]

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use baitai_hub::{HubState, auth, db};
use tokio::sync::{Notify, mpsc};
use tokio_stream::Stream;
use tower::ServiceExt;

async fn state() -> (Arc<HubState>, i64, i64, i64) {
    let pool = db::init_in_memory().await.unwrap();
    let state = HubState::new(pool);
    let submit_a = db::keys::create(&state.pool, &auth::sha256_hex("submit-a"), "submit", "a")
        .await
        .unwrap();
    let submit_b = db::keys::create(&state.pool, &auth::sha256_hex("submit-b"), "submit", "b")
        .await
        .unwrap();
    let worker = db::keys::create(&state.pool, &auth::sha256_hex("worker"), "worker", "w")
        .await
        .unwrap();
    (state, submit_a, submit_b, worker)
}

fn job_body() -> serde_json::Value {
    serde_json::json!({
        "kind": "avif",
        "media_filename": "space/photo.png",
        "space": "space",
        "backend": "local",
        "quality": 80,
        "params": null,
        "download_url": "https://media.example/api/media-cap/read-token",
        "outputs": [{
            "format": "avif",
            "url": "https://media.example/api/media-cap/write-token"
        }]
    })
}

async fn send_json(
    state: Arc<HubState>,
    method: &str,
    uri: &str,
    key: &str,
    value: serde_json::Value,
) -> axum::response::Response {
    send_json_with_claim(state, method, uri, key, value, None).await
}

async fn send_json_with_claim(
    state: Arc<HubState>,
    method: &str,
    uri: &str,
    key: &str,
    value: serde_json::Value,
    claim: Option<&str>,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {key}"))
        .header("content-type", "application/json");
    if let Some(token) = claim {
        request = request.header("x-baitai-claim", token);
    }
    baitai_hub::router(state)
        .oneshot(request.body(Body::from(value.to_string())).unwrap())
        .await
        .unwrap()
}

async fn enqueue(state: &HubState, creator: i64) -> i64 {
    db::jobs::enqueue(
        &state.pool,
        "space/photo.png",
        Some("space"),
        "local",
        "avif",
        80,
        None,
        Some(creator),
        Some("https://media.example/api/media-cap/read-token"),
        Some(r#"[{"format":"avif","url":"https://media.example/api/media-cap/write-token"}]"#),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn another_submit_key_cannot_read_job_status() {
    let (state, owner, _, _) = state().await;
    let id = enqueue(&state, owner).await;
    let response = baitai_hub::router(state)
        .oneshot(
            Request::builder()
                .uri(format!("/v1/jobs/{id}"))
                .header("authorization", "Bearer submit-b")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn submit_cannot_enqueue_a_job_with_no_outputs() {
    let (state, _, _, _) = state().await;
    let mut body = job_body();
    body["outputs"] = serde_json::json!([]);
    let response = send_json(state, "POST", "/v1/jobs", "submit-a", body).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn submit_cannot_amplify_one_job_into_many_encodes() {
    let (state, _, _, _) = state().await;
    let mut body = job_body();
    body["outputs"] = serde_json::Value::Array(vec![
        serde_json::json!({
            "format": "avif",
            "url": "https://media.example/api/media-cap/write-token"
        });
        9
    ]);
    let response = send_json(state, "POST", "/v1/jobs", "submit-a", body).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn submit_cannot_store_a_large_unchecked_params_document() {
    let (state, _, _, _) = state().await;
    let mut body = job_body();
    body["params"] = serde_json::json!({"padding": "x".repeat(100_000)});
    let response = send_json(state, "POST", "/v1/jobs", "submit-a", body).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn worker_failure_diagnostics_are_bounded_before_storage() {
    let (state, owner, _, worker) = state().await;
    let id = enqueue(&state, owner).await;
    let claim = db::jobs::claim_next(&state.pool, worker, 600, &[])
        .await
        .unwrap()
        .unwrap();
    let response = send_json_with_claim(
        state.clone(),
        "POST",
        &format!("/v1/baitai/jobs/{id}/fail"),
        "worker",
        serde_json::json!({
            "error": "E".repeat(100_000),
            "stage": "S".repeat(100_000),
            "log": "L".repeat(100_000)
        }),
        claim.claim_token.as_deref(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let row = db::jobs::get(&state.pool, id).await.unwrap().unwrap();
    assert!(row.last_error.as_deref().unwrap().len() <= 2000);
    assert!(row.error_log.as_deref().unwrap().len() <= 16_384);
}

#[tokio::test]
async fn concurrent_submit_requests_cannot_exceed_the_key_quota() {
    let (state, owner, _, _) = state().await;
    for _ in 0..999 {
        enqueue(&state, owner).await;
    }
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..32 {
        let state = state.clone();
        tasks.spawn(async move {
            send_json(state, "POST", "/v1/jobs", "submit-a", job_body())
                .await
                .status()
        });
    }
    while let Some(result) = tasks.join_next().await {
        let status = result.unwrap();
        assert!(status == StatusCode::OK || status == StatusCode::TOO_MANY_REQUESTS);
    }
    assert!(
        db::jobs::count_pending_for_creator(&state.pool, owner)
            .await
            .unwrap()
            <= 1000
    );
}

#[tokio::test]
async fn old_worker_cannot_complete_a_reassigned_job() {
    let (state, owner, _, first_worker) = state().await;
    let second_worker =
        db::keys::create(&state.pool, &auth::sha256_hex("worker-two"), "worker", "w2")
            .await
            .unwrap();
    let id = enqueue(&state, owner).await;
    let first = db::jobs::claim_next(&state.pool, first_worker, 600, &[])
        .await
        .unwrap()
        .unwrap();
    // Model an in-flight request that passed the handler's `claimed()` read.
    let observed = db::jobs::get(&state.pool, id).await.unwrap().unwrap();
    assert_eq!(observed.claimed_by, Some(first_worker));
    sqlx::query("UPDATE baitai_jobs SET claimed_at = 1 WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await
        .unwrap();
    db::jobs::claim_next(&state.pool, second_worker, 600, &[])
        .await
        .unwrap()
        .unwrap();
    assert!(
        !db::jobs::mark_done_claimed(
            &state.pool,
            id,
            first_worker,
            first.claim_token.as_deref().unwrap(),
        )
        .await
        .unwrap()
    );
    let row = db::jobs::get(&state.pool, id).await.unwrap().unwrap();
    assert_eq!(row.status, "processing");
    assert_eq!(row.claimed_by, Some(second_worker));
}

#[tokio::test]
async fn old_worker_sharing_a_key_cannot_complete_a_reassigned_job() {
    let (state, owner, _, shared_worker) = state().await;
    let id = enqueue(&state, owner).await;
    let first = db::jobs::claim_next(&state.pool, shared_worker, 600, &[])
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE baitai_jobs SET claimed_at = 1 WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await
        .unwrap();
    let second = db::jobs::claim_next(&state.pool, shared_worker, 600, &[])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.claimed_by, second.claimed_by);
    assert_ne!(first.claim_token, second.claim_token);
    // This represents a completion request carrying the old claim's authority.
    assert!(
        !db::jobs::mark_done_claimed(
            &state.pool,
            id,
            shared_worker,
            first.claim_token.as_deref().unwrap(),
        )
        .await
        .unwrap()
    );
}

struct ObservedBody {
    receiver: mpsc::Receiver<Result<Bytes, std::io::Error>>,
    polled: Arc<Notify>,
}

impl Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.polled.notify_one();
        self.receiver.poll_recv(cx)
    }
}

#[tokio::test]
async fn revoked_submit_key_cannot_finish_a_held_request() {
    let (state, key_id, _, _) = state().await;
    let (sender, receiver) = mpsc::channel(2);
    let polled = Arc::new(Notify::new());
    let body = Body::from_stream(ObservedBody {
        receiver,
        polled: polled.clone(),
    });
    let request = Request::builder()
        .method("POST")
        .uri("/v1/jobs")
        .header("authorization", "Bearer submit-a")
        .header("content-type", "application/json")
        .body(body)
        .unwrap();
    let task = tokio::spawn(baitai_hub::router(state.clone()).oneshot(request));
    polled.notified().await;
    sqlx::query("UPDATE baitai_api_keys SET revoked = 1 WHERE id = ?")
        .bind(key_id)
        .execute(&state.pool)
        .await
        .unwrap();
    sender
        .send(Ok(Bytes::from(job_body().to_string())))
        .await
        .unwrap();
    drop(sender);
    assert_eq!(
        task.await.unwrap().unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        db::jobs::count_pending_for_creator(&state.pool, key_id)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn one_submit_key_cannot_retain_unbounded_terminal_history() {
    let (state, creator, _, _) = state().await;
    for _ in 0..1005 {
        let id = enqueue(&state, creator).await;
        sqlx::query("UPDATE baitai_jobs SET status = 'processing' WHERE id = ?")
            .bind(id)
            .execute(&state.pool)
            .await
            .unwrap();
        db::jobs::mark_done(&state.pool, id).await.unwrap();
    }
    let terminal: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM baitai_jobs WHERE created_by = ? AND status = 'done'",
    )
    .bind(creator)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(
        terminal <= 1000,
        "retained {terminal} completed jobs for one key"
    );
}
