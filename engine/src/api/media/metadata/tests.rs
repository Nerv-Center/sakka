use super::*;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tower::ServiceExt;

async fn seed_file(state: &AppState, name: &str, uploaded_by: Option<i64>, is_private: bool) {
    let bytes = b"metadata test bytes";
    state
        .backend("local")
        .unwrap()
        .upload(name, bytes, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: name.to_string(),
            content_type: "image/png".to_string(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by,
            backend: "local".to_string(),
            is_private,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

async fn response_json(response: axum::response::Response) -> (StatusCode, Value) {
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
    (status, value)
}

async fn get_metadata_response(
    state: &std::sync::Arc<AppState>,
    path: &str,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let response = crate::api::router(state.clone())
        .oneshot(crate::api::rbac_http_test::get_request(
            &format!("/media-metadata/{path}"),
            token,
        ))
        .await
        .unwrap();
    response_json(response).await
}

async fn put_metadata_response(
    state: &std::sync::Arc<AppState>,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let response = crate::api::router(state.clone())
        .oneshot(crate::api::rbac_http_test::put_request(
            &format!("/media-metadata/{path}"),
            token,
            body,
        ))
        .await
        .unwrap();
    response_json(response).await
}

async fn post_move_response(
    state: &std::sync::Arc<AppState>,
    path: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    response_json(response).await
}

#[tokio::test]
async fn space_writer_sets_alt_text() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-space", "private").await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-author",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "meta-space", "author")
        .await;
    seed_file(&state, "meta-space/a.png", Some(user_id), false).await;

    let (status, body) = put_metadata_response(
        &state,
        "meta-space/a.png",
        Some(&token),
        serde_json::json!({"alt_text": "A cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["alt_text"], "A cat");
    assert_eq!(body["can_edit"], true);

    let (status, body) = get_metadata_response(&state, "meta-space/a.png", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["alt_text"], "A cat");
}

#[tokio::test]
async fn space_reader_cannot_set_metadata() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-space", "private").await;
    let (author_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (reader_id, reader_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-reader",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, author_id, "meta-space", "author")
        .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, reader_id, "meta-space", "reader")
        .await;
    seed_file(&state, "meta-space/a.png", Some(author_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "meta-space/a.png",
        Some(&reader_token),
        serde_json::json!({"alt_text": "A cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn reader_of_space_reads_metadata() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-space", "private").await;
    let (author_id, author_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-author",
        sakka_db::users::Role::User,
    )
    .await;
    let (reader_id, reader_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-reader",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, author_id, "meta-space", "author")
        .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, reader_id, "meta-space", "reader")
        .await;
    seed_file(&state, "meta-space/a.png", Some(author_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "meta-space/a.png",
        Some(&author_token),
        serde_json::json!({"alt_text": "A cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) =
        get_metadata_response(&state, "meta-space/a.png", Some(&reader_token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["alt_text"], "A cat");
    assert_eq!(body["can_edit"], false);
}

#[tokio::test]
async fn media_metadata_non_member_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-space", "private").await;
    let (owner_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-owner",
        sakka_db::users::Role::User,
    )
    .await;
    let (_, outsider_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-outsider",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, owner_id, "meta-space", "author")
        .await;
    seed_file(&state, "meta-space/a.png", Some(owner_id), false).await;

    let (hidden_status, hidden_body) =
        get_metadata_response(&state, "meta-space/a.png", Some(&outsider_token)).await;
    let (missing_status, missing_body) =
        get_metadata_response(&state, "meta-space/missing.png", Some(&outsider_token)).await;
    assert_eq!(hidden_status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_body, missing_body);
    assert_eq!(missing_status, StatusCode::NOT_FOUND);

    let (status, body) = put_metadata_response(
        &state,
        "meta-space/a.png",
        Some(&outsider_token),
        serde_json::json!({"alt_text": "A cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, missing_body);
}

#[tokio::test]
async fn root_file_uploader_sets_metadata() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "root-uploader",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "root.png", Some(user_id), false).await;

    let (status, body) = put_metadata_response(
        &state,
        "root.png",
        Some(&token),
        serde_json::json!({"alt_text": "A root cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["alt_text"], "A root cat");
}

#[tokio::test]
async fn other_user_cannot_set_root_file_metadata() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (owner_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "root-owner",
        sakka_db::users::Role::User,
    )
    .await;
    let (_, other_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "root-other",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "root.png", Some(owner_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "root.png",
        Some(&other_token),
        serde_json::json!({"alt_text": "A root cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;

    let (get_status, _) = get_metadata_response(&state, "root.png", None).await;
    let (put_status, _) = put_metadata_response(
        &state,
        "root.png",
        None,
        serde_json::json!({"alt_text": "A cat"}),
    )
    .await;
    assert_eq!(get_status, StatusCode::UNAUTHORIZED);
    assert_eq!(put_status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn alt_text_over_limit_is_400() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-limits",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "limits.png", Some(user_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "limits.png",
        Some(&token),
        serde_json::json!({"alt_text": "a".repeat(1_001)}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = put_metadata_response(
        &state,
        "limits.png",
        Some(&token),
        serde_json::json!({"alt_text": "a".repeat(1_000)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = put_metadata_response(
        &state,
        "limits.png",
        Some(&token),
        serde_json::json!({"caption": "c".repeat(2_001)}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn focal_over_10000_is_400() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-focal",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "focal.png", Some(user_id), false).await;

    let (status, body) = put_metadata_response(
        &state,
        "focal.png",
        Some(&token),
        serde_json::json!({"focal": {"x": 10_001, "y": 0}}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "focal point coordinates must be 0 to 10000");

    let (status, body) = put_metadata_response(
        &state,
        "focal.png",
        Some(&token),
        serde_json::json!({"focal": {"x": 10_000, "y": 10_000}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["focal"], serde_json::json!({"x": 10_000, "y": 10_000}));

    let (status, body) = get_metadata_response(&state, "focal.png", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["focal"], serde_json::json!({"x": 10_000, "y": 10_000}));
}

#[tokio::test]
async fn focal_of_the_wrong_type_is_bad_request() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-focal-type",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "focal-type.png", Some(user_id), false).await;

    for x in [
        serde_json::json!(-1),
        serde_json::json!(70_000),
        serde_json::json!(12.5),
    ] {
        let (status, body) = put_metadata_response(
            &state,
            "focal-type.png",
            Some(&token),
            serde_json::json!({"focal": {"x": x, "y": 0}}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "x={x}");
        assert_eq!(
            body["error"], "focal point coordinates must be 0 to 10000",
            "x={x}"
        );
    }
}

#[tokio::test]
async fn null_clears_and_absent_keeps() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-clear",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "clear.png", Some(user_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "clear.png",
        Some(&token),
        serde_json::json!({"alt_text": "a", "caption": "c"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = put_metadata_response(
        &state,
        "clear.png",
        Some(&token),
        serde_json::json!({"alt_text": null}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = get_metadata_response(&state, "clear.png", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["alt_text"].is_null());
    assert_eq!(body["caption"], "c");
}

#[tokio::test]
async fn unknown_field_is_refused() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-unknown",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "unknown.png", Some(user_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "unknown.png",
        Some(&token),
        serde_json::json!({"alt": "x"}),
    )
    .await;
    assert!(!status.is_success());

    let (status, body) = get_metadata_response(&state, "unknown.png", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["alt_text"].is_null());
}

#[tokio::test]
async fn alt_text_queues_a_build_and_caption_does_not() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-build",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "build.png", Some(user_id), false).await;

    let before = state.build_queue.requested();
    let (status, _) = put_metadata_response(
        &state,
        "build.png",
        Some(&token),
        serde_json::json!({"alt_text": "A cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state.build_queue.requested(), before + 1);

    let before_caption = state.build_queue.requested();
    let (status, _) = put_metadata_response(
        &state,
        "build.png",
        Some(&token),
        serde_json::json!({"caption": "A caption"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state.build_queue.requested(), before_caption);
}

#[tokio::test]
async fn move_file_keeps_metadata() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-from", "public").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-to", "public").await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-mover",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "meta-from", "author").await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "meta-to", "author").await;
    seed_file(&state, "meta-from/x.png", Some(user_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "meta-from/x.png",
        Some(&token),
        serde_json::json!({"alt_text": "A moved cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = post_move_response(
        &state,
        "/admin/media/move",
        &token,
        serde_json::json!({"from": "meta-from/x.png", "to": "meta-to/x.png"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = get_metadata_response(&state, "meta-to/x.png", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["alt_text"], "A moved cat");
    let (status, _) = get_metadata_response(&state, "meta-from/x.png", Some(&token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bulk_move_keeps_metadata() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-from", "public").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "meta-to", "public").await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-bulk-mover",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "meta-from", "author").await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "meta-to", "author").await;
    seed_file(&state, "meta-from/y.png", Some(user_id), false).await;

    let (status, _) = put_metadata_response(
        &state,
        "meta-from/y.png",
        Some(&token),
        serde_json::json!({"alt_text": "A bulk moved cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = post_move_response(
        &state,
        "/admin/media/bulk-move",
        &token,
        serde_json::json!({
            "filenames": ["meta-from/y.png"],
            "target_space": "meta-to"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = get_metadata_response(&state, "meta-to/y.png", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["alt_text"], "A bulk moved cat");
}

#[tokio::test]
async fn a_video_keeps_its_encodes_when_its_details_change() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "metadata-film",
        sakka_db::users::Role::User,
    )
    .await;
    seed_file(&state, "clip.mov", Some(user_id), false).await;
    sakka_db::test_support::baitai_jobs::finish_video(&state.pool, "clip.mov", "local")
        .await
        .unwrap();

    for patch in [
        serde_json::json!({"alt_text": "A cat"}),
        serde_json::json!({"caption": "The cat at home"}),
        serde_json::json!({"focal": {"x": 2500, "y": 7500}}),
    ] {
        let (status, body) =
            put_metadata_response(&state, "clip.mov", Some(&token), patch.clone()).await;
        assert_eq!(status, StatusCode::OK, "{patch}: {body}");
        let encode = sakka_db::baitai_jobs::video_variant(&state.pool, "clip.mov")
            .await
            .unwrap();
        assert_eq!(encode, Some(true), "{patch}");
    }
}
