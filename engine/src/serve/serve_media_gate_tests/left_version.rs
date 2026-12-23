//! A picture that an earlier file of a name left behind is not served for the
//! next one.

use super::*;
use axum::body::{Body, to_bytes};
use axum::http::header;
use sakka_db::test_support::HANG_LIMIT;
use tower::ServiceExt;

const NAME: &str = "photo.png";

#[tokio::test]
async fn a_new_file_is_served_with_its_own_version() {
    let project = TempDir::new().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Pictures'\nbase_url = ''\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(test_app_state(project.path(), pool.clone()).await);
    let owner = sakka_db::users::create(&pool, "owner", "unused", sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let floor = sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES;
    sakka_db::settings::set(&pool, floor, "0").await.unwrap();
    // Left by an earlier file of the name, which was deleted.
    let version = sakka_media::variants::image_variant_paths(NAME).webp;
    state
        .default_media_backend()
        .upload(&version, b"old picture", "image/webp")
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO media_uploads (filename, token, pending, verified, retain_authority)
         VALUES ($1, 'earlier', FALSE, TRUE, TRUE)",
    )
    .bind(NAME)
    .execute(&pool)
    .await
    .unwrap();

    let mut body = format!(
        "--part\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{NAME}\"\r\n\
         Content-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend(crate::compiler_process::tests::support::test_png(256, 256));
    body.extend_from_slice(b"\r\n--part--\r\n");
    let mut upload = authed_request(&state, owner).await;
    *upload.method_mut() = axum::http::Method::POST;
    *upload.uri_mut() = "/media".parse().unwrap();
    upload.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("multipart/form-data; boundary=part"),
    );
    *upload.body_mut() = Body::from(body);
    let answer = crate::api::router(state.clone())
        .oneshot(upload)
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    // The version is made and stored after the answer, under the same claim.
    tokio::time::timeout(HANG_LIMIT, async {
        while sqlx::query_scalar::<_, bool>("SELECT pending FROM media_uploads WHERE filename = $1")
            .bind(NAME)
            .fetch_one(&pool)
            .await
            .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the upload ends");

    let mut read = authed_request(&state, owner).await;
    *read.uri_mut() = format!("/media/{NAME}").parse().unwrap();
    read.headers_mut()
        .insert(header::ACCEPT, HeaderValue::from_static("image/webp"));
    let answer = axum::Router::new()
        .route("/media/{*path}", axum::routing::get(serve_media))
        .with_state(state)
        .oneshot(read)
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(answer.headers()[header::CONTENT_TYPE], "image/webp");
    let picture = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    assert!(picture.starts_with(b"RIFF"), "the old picture is served");
}
