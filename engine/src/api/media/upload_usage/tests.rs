use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

fn media_row(filename: &str, size: i64, uploaded_by: Option<i64>) -> sakka_db::media::MediaRow {
    sakka_db::media::MediaRow {
        filename: filename.to_owned(),
        content_type: "image/png".to_owned(),
        size,
        sha256: format!("sha-{filename}"),
        uploaded_at: 1,
        uploaded_by,
        backend: "local".to_owned(),
        is_private: false,
        probe_json: None,
    }
}

async fn body_json(response: axum::response::Response) -> Value {
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

async fn fixture() -> (TempDir, Arc<crate::serve::AppState>, String, String) {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "usage", "public").await;
    let (writer_id, writer_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "usage-writer",
        sakka_db::users::Role::User,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, writer_id, "usage", "author").await;
    let (_admin_id, admin_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "usage-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_DEFAULT_ALLOWANCE_BYTES,
        "1000",
    )
    .await
    .unwrap();
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "0",
    )
    .await
    .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &media_row("usage/file.png", 300, Some(writer_id)),
    )
    .await
    .unwrap();
    (tmp, state, writer_session, admin_session)
}

#[tokio::test]
async fn upload_usage_reports_own_usage_and_allowance() {
    let (_tmp, state, writer_session, admin_session) = fixture().await;
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_SITE_CAP_BYTES,
        "4000",
    )
    .await
    .unwrap();
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
        "8000",
    )
    .await
    .unwrap();
    let app = crate::api::router(state);

    let writer_response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::get_request(
            "/media/upload-usage",
            Some(&writer_session),
        ))
        .await
        .unwrap();
    assert_eq!(writer_response.status(), StatusCode::OK);
    let writer_body = body_json(writer_response).await;
    assert_eq!(
        writer_body,
        json!({
            "used_bytes": 300,
            "allowance_bytes": 1000,
            "site_used_bytes": null,
            "site_cap_bytes": null,
            "free_space_floor_bytes": null,
        })
    );

    let admin_response = app
        .oneshot(crate::api::rbac_http_test::get_request(
            "/media/upload-usage",
            Some(&admin_session),
        ))
        .await
        .unwrap();
    assert_eq!(admin_response.status(), StatusCode::OK);
    let admin_body = body_json(admin_response).await;
    assert_eq!(
        admin_body,
        json!({
            "used_bytes": 0,
            "allowance_bytes": null,
            "site_used_bytes": 300,
            "site_cap_bytes": 4000,
            "free_space_floor_bytes": 8000,
        })
    );
}

#[tokio::test]
async fn upload_usage_no_write_role_denied() {
    let (_tmp, state, _writer_session, _admin_session) = fixture().await;
    let (_reader_id, reader_session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "usage-reader",
        sakka_db::users::Role::User,
    )
    .await;
    let app = crate::api::router(state);

    let usage_response = app
        .clone()
        .oneshot(crate::api::rbac_http_test::get_request(
            "/media/upload-usage",
            Some(&reader_session),
        ))
        .await
        .unwrap();
    assert_eq!(usage_response.status(), StatusCode::FORBIDDEN);

    let upload_response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/media")
                .header("cookie", format!("sakka_session={reader_session}"))
                .header("content-type", "multipart/form-data; boundary=usage-denied")
                .body(Body::from("--usage-denied--\r\n"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upload_response.status(), StatusCode::FORBIDDEN);
}
