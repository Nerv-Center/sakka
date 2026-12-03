use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tower::ServiceExt;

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

fn different_png() -> Vec<u8> {
    let png = vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64,
        0xf8, 0xcf, 0x50, 0x0f, 0x00, 0x03, 0x86, 0x01, 0x80, 0x5a, 0x34, 0x7d, 0x6b, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    sakka_media::convert::sanitize_image(&png, "photo.png")
        .unwrap()
        .unwrap()
}

fn upload_request(session: &str, filename: &str, data: &[u8]) -> Request<Body> {
    let boundary = "sakka-upload-limits-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\nlimits\r\n")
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

    Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap()
}

async fn body_text(response: axum::response::Response) -> String {
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

async fn writer_fixture(
    name: &str,
) -> (
    tempfile::TempDir,
    std::sync::Arc<crate::serve::AppState>,
    String,
    i64,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "limits", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        name,
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "limits", "author").await;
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
    (tmp, state, session, user_id)
}

#[tokio::test]
async fn upload_over_allowance_returns_507_and_stores_nothing() {
    let (tmp, state, session, _user_id) = writer_fixture("upload-limit-writer").await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
        "10",
    )
    .await
    .unwrap();
    let filename = "over-limit.png";
    let response = crate::api::router(state.clone())
        .oneshot(upload_request(&session, filename, &tiny_png()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
    let response_body = body_text(response).await;
    assert!(response_body.contains("Could not upload over-limit.png:"));

    let listing = crate::api::router(state.clone())
        .oneshot(crate::api::rbac_http_test::get_request(
            "/media",
            Some(&session),
        ))
        .await
        .unwrap();
    assert_eq!(listing.status(), StatusCode::OK);
    assert!(!body_text(listing).await.contains(filename));
    assert!(
        !tmp.path()
            .join("media")
            .join("limits")
            .join(filename)
            .exists()
    );
    assert!(
        sakka_db::media::find(&state.pool, &format!("limits/{filename}"))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn writer_site_cap_refusal_omits_totals() {
    let (_tmp, state, session, _user_id) = writer_fixture("site-cap-writer").await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_SITE_CAP_BYTES,
        "1",
    )
    .await
    .unwrap();
    let filename = "site-cap-refused.png";
    let response = crate::api::router(state)
        .oneshot(upload_request(&session, filename, &tiny_png()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
    let body = body_text(response).await;
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        json["error"],
        "Could not upload site-cap-refused.png: the site's upload limit is reached."
    );
    assert!(!body.contains(" of "));
}

#[tokio::test]
async fn admin_site_cap_refusal_includes_totals() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "limits", "public").await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "site-cap-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, admin_id, "limits", "author").await;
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
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_SITE_CAP_BYTES,
        "1",
    )
    .await
    .unwrap();

    let response = crate::api::router(state)
        .oneshot(upload_request(&session, "admin-site-cap.png", &tiny_png()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
    let body = body_text(response).await;
    assert!(body.contains("the site's upload limit is reached, "));
    assert!(body.contains(" used. This file is "));
}

#[tokio::test]
async fn identical_file_reuse_is_not_refused_at_the_limit() {
    let (_tmp, state, session, _user_id) = writer_fixture("upload-reuse-writer").await;
    let filename = "reused.png";
    let bytes = tiny_png();
    let app = crate::api::router(state.clone());

    let first = app
        .clone()
        .oneshot(upload_request(&session, filename, &bytes))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let _ = body_text(first).await;

    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
        "1",
    )
    .await
    .unwrap();

    let second = app
        .oneshot(upload_request(&session, filename, &bytes))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_str(&body_text(second).await).unwrap();
    assert_eq!(body[0]["name"], "limits/reused.png");
}

#[tokio::test]
async fn uploading_after_existing_usage_enforces_the_default_allowance() {
    let (_tmp, state, session, user_id) = writer_fixture("upload-usage-writer").await;
    let png_a = tiny_png();
    let png_b = different_png();
    assert_ne!(png_a, png_b);
    let app = crate::api::router(state.clone());

    let first = app
        .clone()
        .oneshot(upload_request(&session, "first.png", &png_a))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let _ = body_text(first).await;

    let used = sakka_db::media::upload_limits::used_by_user(&state.pool, user_id)
        .await
        .unwrap();
    assert_eq!(used, png_a.len() as u64);
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
        &(used + png_b.len() as u64 - 1).to_string(),
    )
    .await
    .unwrap();

    let second = app
        .oneshot(upload_request(&session, "second.png", &png_b))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert!(
        body_text(second)
            .await
            .contains("your upload limit is reached")
    );
}

#[tokio::test]
async fn upload_refuses_when_the_free_space_floor_is_too_high() {
    let (_tmp, state, session, _user_id) = writer_fixture("upload-floor-writer").await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        &u64::MAX.to_string(),
    )
    .await
    .unwrap();

    let response = crate::api::router(state)
        .oneshot(upload_request(&session, "floor-refused.png", &tiny_png()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert!(
        body_text(response)
            .await
            .contains("the server's disk is too full")
    );
}
