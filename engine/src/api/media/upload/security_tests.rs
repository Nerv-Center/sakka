//! Real-router regression for backend catalog disclosure through upload errors.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn ordinary_user_cannot_enumerate_media_backends_from_upload_error() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "backend-enumeration-attacker",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    crate::api::rbac_http_test::seed_space(&pool, tmp.path(), "proof", "public").await;
    sakka_db::permissions::set(&pool, user_id, "proof", "author")
        .await
        .unwrap();
    let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
    state.media_backends.insert(
        "ctf-private-backend".into(),
        Arc::new(sakka_media::local::LocalBackend::new(tmp.path())),
    );
    let app = crate::api::router(Arc::new(state));

    let catalog = Request::builder()
        .uri("/media/backends")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(catalog).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let boundary = "sakka-security-boundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"backend\"\r\n\r\nmissing\r\n--{boundary}--\r\n"
    );
    let request = Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = String::from_utf8_lossy(&body);
    println!("ordinary user invalid backend response: {body}");
    assert!(!body.contains("ctf-private-backend"));
}

#[tokio::test]
async fn user_without_space_write_cannot_plant_public_media() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "unscoped-upload-attacker",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let app = crate::api::router(Arc::new(
        crate::serve::test_app_state(tmp.path(), pool).await,
    ));
    let boundary = "sakka-upload-proof-boundary";
    let filename = "ctf_unscoped_media_upload.svg";
    let flag = "CTF{unscoped_media_upload}";
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"300\" height=\"40\"><text x=\"2\" y=\"24\">{flag}</text></svg>"
    );
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/svg+xml\r\n\r\n{svg}\r\n--{boundary}--\r\n"
    );
    let request = Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={session}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    println!(
        "unscoped upload response: {status} {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!tmp.path().join("media").join(filename).exists());
}
