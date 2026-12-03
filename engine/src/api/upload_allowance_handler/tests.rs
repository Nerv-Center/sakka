use axum::body::to_bytes;
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::upload_allowance_handler::{UploadAllowance, UploadAllowanceKind};

fn expected_allowance(kind: UploadAllowanceKind, bytes: Option<u64>) -> Value {
    serde_json::to_value(UploadAllowance { kind, bytes }).unwrap()
}

async fn body_json(response: axum::response::Response) -> Value {
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

async fn body_text(response: axum::response::Response) -> String {
    String::from_utf8(
        to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

async fn fixture() -> (TempDir, Arc<crate::serve::AppState>, i64, String, String) {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (_admin_id, admin_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "allowance-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (target_id, target_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "allowance-target",
        sakka_db::users::Role::User,
    )
    .await;
    (tmp, state, target_id, admin_session, target_session)
}

async fn listed_allowance(app: &axum::Router, admin_session: &str, target_id: i64) -> Value {
    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::get_request(
            "/admin/users",
            Some(admin_session),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    body["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|user| user["id"] == target_id)
        .unwrap()["upload_allowance"]
        .clone()
}

#[tokio::test]
async fn allowance_put_sets_and_clears_overrides() {
    let (_tmp, state, target_id, admin_session, _target_session) = fixture().await;
    let app = crate::api::router(state.clone());
    let uri = format!("/admin/users/{target_id}/upload-allowance");

    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &uri,
            Some(&admin_session),
            json!({"allowance": 2_097_152}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await,
        expected_allowance(UploadAllowanceKind::Bytes, Some(2_097_152))
    );
    assert_eq!(
        listed_allowance(&app, &admin_session, target_id).await,
        expected_allowance(UploadAllowanceKind::Bytes, Some(2_097_152))
    );

    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &uri,
            Some(&admin_session),
            json!({"allowance": "none"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await,
        expected_allowance(UploadAllowanceKind::None, None)
    );
    assert_eq!(
        listed_allowance(&app, &admin_session, target_id).await,
        expected_allowance(UploadAllowanceKind::None, None)
    );

    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &uri,
            Some(&admin_session),
            json!({"allowance": "default"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await,
        expected_allowance(UploadAllowanceKind::Default, None)
    );
    assert_eq!(
        listed_allowance(&app, &admin_session, target_id).await,
        expected_allowance(UploadAllowanceKind::Default, None)
    );

    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &uri,
            Some(&admin_session),
            json!({"allowance": 1_048_575}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(body_text(response).await.contains("Enter at least 1 MB."));

    let response = app
        .oneshot(crate::api::rbac_http_test::put_request(
            "/admin/users/999999/upload-allowance",
            Some(&admin_session),
            json!({"allowance": 1_048_576}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(body_text(response).await.contains("User 999999 not found"));
}

#[tokio::test]
async fn allowance_put_requires_an_admin() {
    let (_tmp, state, target_id, _admin_session, target_session) = fixture().await;
    let app = crate::api::router(state.clone());
    let response = app
        .oneshot(crate::api::rbac_http_test::put_request(
            &format!("/admin/users/{target_id}/upload-allowance"),
            Some(&target_session),
            json!({"allowance": 2_097_152}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        sakka_db::media::upload_limits::allowance(&state.pool, target_id)
            .await
            .unwrap(),
        sakka_db::media::upload_limits::Allowance::Default
    );
}

fn tiny_png() -> Vec<u8> {
    let png = vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    sakka_media::convert::sanitize_image(&png, "photo.png")
        .unwrap()
        .unwrap()
}

fn upload_request(
    session: &str,
    filename: &str,
    data: &[u8],
) -> axum::http::Request<axum::body::Body> {
    let boundary = "sakka-allowance-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\nallowance-space\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    axum::http::Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(axum::body::Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn allowance_change_applies_to_the_next_upload() {
    let (tmp, state, writer_id, admin_session, writer_session) = fixture().await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "allowance-space", "public")
        .await;
    crate::api::rbac_http_test::grant_space_role(
        &state.pool,
        writer_id,
        "allowance-space",
        "author",
    )
    .await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "0",
    )
    .await
    .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::MEDIA_CONVERT_WEBP, "false")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "allowance-space/already-used.png".to_owned(),
            content_type: "image/png".to_owned(),
            size: 1_048_576,
            sha256: "sha-already-used".to_owned(),
            uploaded_at: 1,
            uploaded_by: Some(writer_id),
            backend: "local".to_owned(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let allowance_uri = format!("/admin/users/{writer_id}/upload-allowance");
    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &allowance_uri,
            Some(&admin_session),
            json!({"allowance": 1_048_576}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let upload = || upload_request(&writer_session, "next.png", &tiny_png());
    let response = app.clone().oneshot(upload()).await.unwrap();
    assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert!(
        body_text(response)
            .await
            .contains("your upload limit is reached")
    );

    let response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            &allowance_uri,
            Some(&admin_session),
            json!({"allowance": "none"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let response = app.oneshot(upload()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn allowance_put_rejects_a_value_above_the_database_range() {
    let (_tmp, state, target_id, admin_session, _target_session) = fixture().await;
    let app = crate::api::router(state.clone());
    let response = app
        .oneshot(crate::api::rbac_http_test::put_request(
            &format!("/admin/users/{target_id}/upload-allowance"),
            Some(&admin_session),
            json!({"allowance": 9_223_372_036_854_775_808u64}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(
        body_text(response)
            .await
            .contains("Allowance is too large.")
    );
    assert_eq!(
        sakka_db::media::upload_limits::allowance(&state.pool, target_id)
            .await
            .unwrap(),
        sakka_db::media::upload_limits::Allowance::Default
    );
}
