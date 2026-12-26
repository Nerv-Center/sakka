//! Worker byte capabilities must expire when their canonical filename is reused.

use crate::api::{auth::AuthUser, baitai_submit, media};
use crate::serve::AppState;
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    http::{Request, StatusCode},
};
use std::sync::Arc;
use tower::ServiceExt;

mod admission;
#[cfg(windows)]
mod windows_aliases;

async fn original(
    directory: &std::path::Path,
) -> (Arc<AppState>, AuthUser, sakka_db::media::MediaRow) {
    original_named(directory, "photo.png").await
}

async fn original_named(
    directory: &std::path::Path,
    filename: &str,
) -> (Arc<AppState>, AuthUser, sakka_db::media::MediaRow) {
    std::fs::write(
        directory.join("sakka.toml"),
        "title = 'Worker test'\nbase_url = ''\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let id = sakka_db::users::create(&pool, "owner", "*", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(directory, pool.clone()).await);
    state
        .default_media_backend()
        .upload_new(filename, b"old private original", "image/png")
        .await
        .unwrap();
    let row = sakka_db::media::MediaRow {
        filename: filename.into(),
        content_type: "image/png".into(),
        size: 20,
        sha256: "a".repeat(64),
        uploaded_at: 1,
        uploaded_by: Some(id),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    sakka_db::media::upsert(&pool, &row).await.unwrap();
    (
        state,
        AuthUser {
            id,
            username: "owner".into(),
            role: "admin".into(),
        },
        row,
    )
}

/// Queue an AVIF encode of `row`, unclaimed.
async fn queue(
    state: &Arc<AppState>,
    row: &sakka_db::media::MediaRow,
) -> sakka_db::baitai_jobs::JobRow {
    let id = baitai_submit::submit_system(state, row, baitai_types::JobKind::Avif, 80, None)
        .await
        .unwrap();
    sakka_db::baitai_jobs::get(&state.pool, id)
        .await
        .unwrap()
        .unwrap()
}

/// Queue an AVIF encode of `row` and claim it as its uploader's worker.
async fn submit(state: &Arc<AppState>, row: &sakka_db::media::MediaRow) -> baitai_types::Job {
    queue(state, row).await;
    claim(state, row.uploaded_by.unwrap()).await
}

/// Claim the oldest job through `GET /v1/baitai/jobs/next` with a new worker
/// token of `owner`, returning the job and the caps minted for the claim.
async fn claim(state: &Arc<AppState>, owner: i64) -> baitai_types::Job {
    let raw = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &state.pool,
        owner,
        "worker",
        &crate::api::auth::sha256_hex(&raw),
        "baitai",
        None,
    )
    .await
    .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", format!("Bearer {raw}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    serde_json::from_slice::<baitai_types::NextJobResponse>(&body)
        .unwrap()
        .job
        .expect("a claimable job")
}

async fn replace(
    state: &Arc<AppState>,
    user: &AuthUser,
    old: &sakka_db::media::MediaRow,
    private: bool,
) {
    let Json(deleted) = media::delete(
        State(state.clone()),
        Extension(user.clone()),
        media::test_session_headers(&state.pool, user.id).await,
        Path(old.filename.clone()),
    )
    .await
    .unwrap();
    assert_eq!(deleted.deleted, old.filename);
    let replacement = sakka_db::media::MediaRow {
        sha256: "b".repeat(64),
        uploaded_at: 2,
        is_private: private,
        ..old.clone()
    };
    let (claim, _) =
        sakka_db::media::uploads::reserve(&state.pool, &replacement, Some(user.id), false)
            .await
            .unwrap()
            .unwrap();
    state
        .default_media_backend()
        .upload_new(
            &replacement.filename,
            b"new unrelated private bytes",
            "image/png",
        )
        .await
        .unwrap();
    sakka_db::media::uploads::publish(claim, &replacement, Some(user.id))
        .await
        .unwrap();
}

#[tokio::test]
async fn old_source_capability_cannot_read_a_reused_private_filename() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original(tmp.path()).await;
    let job = submit(&state, &row).await;
    replace(&state, &user, &row, true).await;
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .uri(&job.download_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "an old capability must not authorize another object at the same path"
    );
}

#[tokio::test]
async fn old_output_capability_cannot_publish_private_derivatives_after_public_reuse() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original(tmp.path()).await;
    let job = submit(&state, &row).await;
    let outputs = job.outputs.clone();
    replace(&state, &user, &row, false).await;
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&outputs[0].url)
                .body(Body::from("old private derivative"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "a delayed private result must not attach to a replacement public original"
    );
    assert!(
        state
            .default_media_backend()
            .get(&sakka_media::variants::image_variant_paths(&row.filename).avif)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn legacy_worker_routes_cannot_access_a_reused_filename() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original(tmp.path()).await;
    let raw = "worker-version-test";
    let token_id = sakka_db::api_tokens::create(
        &state.pool,
        user.id,
        "worker",
        &crate::api::auth::sha256_hex(raw),
        "baitai",
        None,
    )
    .await
    .unwrap();
    let job = queue(&state, &row).await;
    let claimed = sakka_db::baitai_jobs::claim_next(&state.pool, token_id, 600, &[])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.id, job.id);
    replace(&state, &user, &row, true).await;
    let app = crate::api::router(state);
    let source = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/baitai/jobs/{}/source", job.id))
                .header("authorization", format!("Bearer {raw}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let output = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/v1/baitai/jobs/{}/variant/avif", job.id))
                .header("authorization", format!("Bearer {raw}"))
                .body(Body::from("old private derivative"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(source.status(), StatusCode::FORBIDDEN);
    assert_eq!(output.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn stale_submission_cannot_bind_a_replacement_owners_current_version() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original(tmp.path()).await;
    let _ = submit(&state, &row).await;
    replace(&state, &user, &row, true).await;
    assert!(
        baitai_submit::submit_system(&state, &row, baitai_types::JobKind::Avif, 80, None)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn sibling_formats_and_output_retries_keep_the_same_source_capability_valid() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, _, row) = original(tmp.path()).await;
    let first = submit(&state, &row).await;
    baitai_submit::submit_system(&state, &row, baitai_types::JobKind::Jxl, 80, None)
        .await
        .unwrap();
    let second = claim(&state, row.uploaded_by.unwrap()).await;
    let revision = sakka_db::media::versions::get(&state.pool, &row.filename)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    for job in [&first, &first, &second] {
        let outputs = job.outputs.clone();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&outputs[0].url)
                    .body(Body::from("matching derivative"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
    assert_eq!(
        sakka_db::media::versions::get(&state.pool, &row.filename)
            .await
            .unwrap(),
        revision
    );
    let source = app
        .oneshot(
            Request::builder()
                .uri(&first.download_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(source.status(), StatusCode::OK);
}

#[tokio::test]
async fn explicit_admin_retry_rebinds_an_unchanged_source_for_the_next_claim() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original(tmp.path()).await;
    let token = sakka_db::api_tokens::create(
        &state.pool,
        user.id,
        "worker",
        "retry-worker-hash",
        "baitai",
        None,
    )
    .await
    .unwrap();
    let id = sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        &row.filename,
        None,
        &row.backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    sakka_db::baitai_jobs::claim_next(&state.pool, token, 600, &[])
        .await
        .unwrap()
        .unwrap();
    sakka_db::test_support::baitai_jobs::mark_failed(&state.pool, id, "unbound legacy work", 0)
        .await
        .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &session, user.id, 3600)
        .await
        .unwrap();
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "cookie",
        format!("sakka_session={session}").parse().unwrap(),
    );
    let Json(response) = crate::api::baitai_admin_handler::retry_job(
        State(state.clone()),
        Extension(user.clone()),
        headers,
        Path(id),
    )
    .await
    .unwrap();
    assert!(response.retried);
    assert_eq!(
        sakka_db::baitai_jobs::get(&state.pool, id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "pending"
    );
    let job = claim(&state, user.id).await;
    let source = crate::api::router(state)
        .oneshot(
            Request::builder()
                .uri(&job.download_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(source.status(), StatusCode::OK);
}
