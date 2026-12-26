//! Exercise upload collisions through the real multipart handler and backends.

use crate::api::{auth::AuthUser, media};
use axum::{
    Extension, Router,
    body::Body,
    http::{Request, StatusCode},
    routing::post,
};
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn uploading_to_another_backend_cannot_take_existing_media_ownership() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let victim =
        sakka_db::users::create(&pool, "original-owner", "test", sakka_db::users::Role::User)
            .await
            .unwrap();
    let uploader =
        sakka_db::users::create(&pool, "new-uploader", "test", sakka_db::users::Role::User)
            .await
            .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, uploader, 3600)
        .await
        .unwrap();
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "proof", "public").await;
    sakka_db::permissions::set(&pool, uploader, "proof", "author")
        .await
        .unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Ownership test'\nbase_url = ''\n\
         [media.backends.local]\ntype = 'local'\n\
         [media.backends.second]\ntype = 'local'\n",
    )
    .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
    let config = sakka_content::config::SiteConfig::load(tmp.path()).unwrap();
    state.startup_media_backends =
        crate::api::media_config::MediaBackendDefinitions::read(&config.media);
    let second_root = tmp.path().join("second-backend");
    state.media_backends.insert(
        "second".into(),
        Arc::new(sakka_media::local::LocalBackend::new(&second_root)),
    );
    let original = b"%PDF-1.4 original private file";
    state
        .default_media_backend()
        .upload("private.pdf", original, "application/pdf")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &pool,
        &sakka_db::media::MediaRow {
            filename: "private.pdf".into(),
            content_type: "application/pdf".into(),
            size: original.len() as i64,
            sha256: "original".into(),
            uploaded_at: 1,
            uploaded_by: Some(victim),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let state = Arc::new(state);
    let app = Router::new()
        .route("/upload", post(media::upload))
        .layer(Extension(AuthUser {
            id: uploader,
            username: "new-uploader".into(),
            role: "user".into(),
        }))
        .with_state(state.clone());
    let body = "--audit\r\nContent-Disposition: form-data; name=\"backend\"\r\n\r\nsecond\r\n--audit\r\nContent-Disposition: form-data; name=\"file\"; filename=\"private.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 replacement\r\n--audit--\r\n";
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/upload")
                .header("cookie", format!("sakka_session={session}"))
                .header("content-type", "multipart/form-data; boundary=audit")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let row = sakka_db::media::find(&pool, "private.pdf")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.uploaded_by,
        Some(victim),
        "another backend must not bypass existing media ownership"
    );
    assert_eq!(row.backend, "local");
    assert!(row.is_private);
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let uploaded: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(uploaded[0]["name"], "private-2.pdf");
    let numbered = sakka_db::media::find(&pool, "private-2.pdf")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(numbered.uploaded_by, Some(uploader));
    assert_eq!(numbered.backend, "second");
    assert_eq!(
        state
            .default_media_backend()
            .get("private.pdf")
            .await
            .unwrap(),
        original
    );
    assert!(
        !second_root.join("media/private.pdf").exists(),
        "a taken name must not be written on another backend"
    );
}

#[tokio::test]
async fn uncertain_filename_cannot_be_made_public_after_a_successful_retry() {
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let id = sakka_db::users::create(&pool, "uploader", "*", sakka_db::users::Role::User)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(temporary.path(), pool.clone()).await);
    let mut row = sakka_db::media::MediaRow {
        filename: "uncertain.pdf".into(),
        content_type: "application/pdf".into(),
        size: 8,
        sha256: "original".into(),
        uploaded_at: 1,
        uploaded_by: Some(id),
        backend: "local".into(),
        is_private: true,
        probe_json: None,
    };
    let (claim, _) = sakka_db::media::uploads::reserve(&pool, &row, Some(id), false)
        .await
        .unwrap()
        .unwrap();
    claim.uncertain().await.unwrap();
    row.is_private = false;
    let (retry, _) = sakka_db::media::uploads::reserve(&pool, &row, Some(id), false)
        .await
        .unwrap()
        .unwrap();
    let published = sakka_db::media::uploads::publish(retry, &row, Some(id))
        .await
        .unwrap();
    assert!(published.is_private);
    let error = media::set_visibility(
        axum::extract::State(state),
        Extension(AuthUser { id, username: "uploader".into(), role: "user".into() }),
        media::test_session_headers(&pool, id).await,
        axum::extract::Path(row.filename.clone()),
        axum::Json(media::SetVisibilityRequest { is_private: false }),
    ).await.expect_err("an old remote completion must never gain public authority through a later visibility update");
    assert_eq!(error.0, StatusCode::CONFLICT);
    assert!(
        sakka_db::media::find(&pool, &row.filename)
            .await
            .unwrap()
            .unwrap()
            .is_private
    );
}
