//! Batch media requests answer with the status of what they changed.

use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{grant_space_role, post_request, seed_space};
use axum::body::to_bytes;
use axum::http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tower::ServiceExt;

async fn post(
    state: Arc<crate::serve::AppState>,
    session: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = crate::api::router(state)
        .oneshot(post_request(path, Some(session), body))
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn media_row(
    pool: &sakka_db::Pool,
    filename: &str,
    data: &[u8],
    owner: i64,
    backend: &str,
    sha256: Option<&str>,
) {
    sakka_db::media::upsert(
        pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: data.len() as i64,
            sha256: sha256
                .map(str::to_owned)
                .unwrap_or_else(|| hex_sha256(data)),
            uploaded_at: 1,
            uploaded_by: Some(owner),
            backend: backend.into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

fn hex_sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn upload(state: &crate::serve::AppState, filename: &str, data: &[u8]) {
    state
        .backend("local")
        .unwrap()
        .upload(filename, data, "image/png")
        .await
        .unwrap();
}

async fn setup() -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let (tmp, state, owner, session) = operator().await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    (tmp, state, owner, session)
}

fn failed(body: &Value, index: usize) -> &Value {
    &body["failed"][index]
}

#[tokio::test]
async fn a_bulk_move_that_moves_some_files_answers_ok() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    upload(&state, "b.png", b"b").await;
    media_row(&state.pool, "news/b.png", b"b", owner, "local", None).await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-move",
        json!({"filenames":["a.png","b.png"],"target_space":"news"}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.get("error").is_none(), "{body}");
    assert_eq!(body["moved"].as_array().unwrap().len(), 1);
    assert_eq!(failed(&body, 0)["filename"], "b.png");
    assert_eq!(failed(&body, 0)["status"], 409);
}

#[tokio::test]
async fn a_bulk_move_that_moves_nothing_answers_the_failure_status() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "b.png", b"b").await;
    media_row(&state.pool, "news/b.png", b"b", owner, "local", None).await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-move",
        json!({"filenames":["b.png"],"target_space":"news"}),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("1 file(s) could not be moved: ")
    );
    assert!(body["moved"].as_array().unwrap().is_empty());
    assert_eq!(failed(&body, 0)["status"], 409);
}

#[tokio::test]
async fn a_bulk_move_that_moves_nothing_answers_500_after_a_server_failure() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "c.png", b"c").await;
    media_row(&state.pool, "c.png", b"c", owner, "missing-backend", None).await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-move",
        json!({"filenames":["c.png"],"target_space":"news"}),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed(&body, 0)["status"], 500);
}

#[tokio::test]
async fn a_bulk_move_whose_rows_fail_answers_500() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    media_row(&state.pool, "a.png", b"a", owner, "local", None).await;
    sakka_db::test_support::reject_write(&state.pool, "media", "DELETE").await;

    let (status, body) = post(
        state.clone(),
        &session,
        "/admin/media/bulk-move",
        json!({"filenames":["a.png"],"target_space":"news"}),
    )
    .await;
    sakka_db::test_support::allow_write(&state.pool, "media", "DELETE").await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["error"], body["db_sync_error"]);
    assert!(
        state
            .backend("local")
            .unwrap()
            .get("news/a.png")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_bulk_move_whose_variant_cleanup_fails_answers_500() {
    let (tmp, state, _owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    let variant_dir = tmp
        .path()
        .join("media")
        .join(sakka_media::variants::thumbnail_path("a.png"));
    std::fs::create_dir_all(&variant_dir).unwrap();
    std::fs::write(variant_dir.join("inside"), b"variant").unwrap();

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-move",
        json!({"filenames":["a.png"],"target_space":"news"}),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        body["error"],
        "1 file(s) were moved in storage but the media database could not be updated. Run a media resync to reconcile."
    );
}

#[tokio::test]
async fn a_bulk_move_records_each_moved_file() {
    let (_tmp, state, _owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    upload(&state, "c.png", b"c").await;

    let (status, body) = post(
        state.clone(),
        &session,
        "/admin/media/bulk-move",
        json!({"filenames":["a.png","c.png"],"target_space":"news"}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body["failed"].as_array().unwrap().is_empty());
    let mut rows = sakka_db::audit::list(&state.pool, 100, 0)
        .await
        .unwrap()
        .into_iter()
        .filter(|row| row.action == sakka_db::audit::actions::MEDIA_MOVE)
        .map(|row| (row.resource_id, row.detail))
        .collect::<Vec<_>>();
    rows.sort();
    assert_eq!(
        rows,
        vec![
            (Some("news/a.png".into()), Some("moved from a.png".into())),
            (Some("news/c.png".into()), Some("moved from c.png".into())),
        ]
    );
}

#[tokio::test]
async fn a_bulk_delete_that_deletes_some_files_answers_ok() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    upload(&state, "c.png", b"c").await;
    media_row(&state.pool, "c.png", b"c", owner, "missing-backend", None).await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-delete",
        json!({"filenames":["a.png","c.png"]}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.get("error").is_none(), "{body}");
    assert_eq!(body["deleted"], json!(["a.png"]));
    assert_eq!(failed(&body, 0)["status"], 500);
}

#[tokio::test]
async fn a_bulk_delete_that_deletes_nothing_answers_500() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "c.png", b"c").await;
    media_row(&state.pool, "c.png", b"c", owner, "missing-backend", None).await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-delete",
        json!({"filenames":["c.png"]}),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("1 file(s) could not be deleted: ")
    );
    assert_eq!(failed(&body, 0)["status"], 500);
}

#[tokio::test]
async fn a_bulk_delete_whose_variant_cleanup_fails_answers_500() {
    let (tmp, state, _owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    let variant_dir = tmp
        .path()
        .join("media")
        .join(sakka_media::variants::thumbnail_path("a.png"));
    std::fs::create_dir_all(&variant_dir).unwrap();
    std::fs::write(variant_dir.join("inside"), b"variant").unwrap();

    let (status, body) = post(
        state,
        &session,
        "/admin/media/bulk-delete",
        json!({"filenames":["a.png"]}),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        body["error"],
        "1 file(s) were deleted in storage but the media database could not be updated. Run a media resync to reconcile."
    );
}

#[tokio::test]
async fn a_bulk_delete_whose_row_delete_fails_answers_500() {
    let (_tmp, state, owner, session) = setup().await;
    upload(&state, "a.png", b"a").await;
    media_row(&state.pool, "a.png", b"a", owner, "local", None).await;
    sakka_db::test_support::reject_write(&state.pool, "media", "DELETE").await;

    let (status, body) = post(
        state.clone(),
        &session,
        "/admin/media/bulk-delete",
        json!({"filenames":["a.png"]}),
    )
    .await;
    sakka_db::test_support::allow_write(&state.pool, "media", "DELETE").await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        body["error"],
        "1 file(s) were deleted in storage but the media database could not be updated. Run a media resync to reconcile."
    );
}

async fn migration_setup() -> (tempfile::TempDir, Arc<crate::serve::AppState>, i64, String) {
    let (tmp, mut state, owner, session) = operator().await;
    let state_mut = Arc::get_mut(&mut state).expect("state not shared yet");
    super::destination::record_test_local_backend(state_mut, "destination");
    state_mut.media_backends.insert(
        "destination".into(),
        Arc::new(sakka_media::local::LocalBackend::new(
            &tmp.path().join("destination"),
        )),
    );
    (tmp, state, owner, session)
}

#[tokio::test]
async fn a_migration_that_moves_some_files_answers_ok() {
    let (_tmp, state, owner, session) = migration_setup().await;
    upload(&state, "a.png", b"a").await;
    upload(&state, "d.png", b"d").await;
    media_row(&state.pool, "a.png", b"a", owner, "local", None).await;
    media_row(
        &state.pool,
        "d.png",
        b"d",
        owner,
        "local",
        Some(&"0".repeat(64)),
    )
    .await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/migrate",
        json!({
            "source":"local",
            "destination":"destination",
            "filenames":["a.png","d.png"],
            "delete_source":false,
            "dry_run":false
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.get("error").is_none(), "{body}");
    assert_eq!(body["migrated"], 1);
    assert_eq!(failed(&body, 0)["filename"], "d.png");
    assert_eq!(failed(&body, 0)["status"], 500);
}

#[tokio::test]
async fn a_migration_that_moves_nothing_answers_500() {
    let (_tmp, state, owner, session) = migration_setup().await;
    upload(&state, "d.png", b"d").await;
    media_row(
        &state.pool,
        "d.png",
        b"d",
        owner,
        "local",
        Some(&"0".repeat(64)),
    )
    .await;

    let (status, body) = post(
        state,
        &session,
        "/admin/media/migrate",
        json!({
            "source":"local",
            "destination":"destination",
            "filenames":["d.png"],
            "delete_source":false,
            "dry_run":false
        }),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("1 file(s) could not be migrated: checksum mismatch")
    );
    assert_eq!(failed(&body, 0)["status"], 500);
}
