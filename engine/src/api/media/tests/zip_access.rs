//! ZIP downloads must apply the same source read policy as direct media reads.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn outsider_admin_cannot_download_private_media_in_zip() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "zip-private", "private").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "zip-public", "public").await;
    let (owner_id, owner_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "zip-owner",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (_, outsider_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "zip-outsider",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, owner_id, "zip-private", "author")
        .await;
    let private_name = "zip-private/secret.txt";
    let private_bytes = b"private ZIP canary";
    let public_name = "zip-public/public.txt";
    let backend = state.backend("local").unwrap();
    for (filename, bytes, private) in [
        (private_name, private_bytes.as_ref(), true),
        (public_name, b"public".as_ref(), false),
    ] {
        backend.upload(filename, bytes, "text/plain").await.unwrap();
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "text/plain".into(),
                size: bytes.len() as i64,
                sha256: "fixture".into(),
                uploaded_at: 1,
                uploaded_by: Some(owner_id),
                backend: "local".into(),
                is_private: private,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }
    let app = crate::api::router(state);
    for filenames in [vec![private_name], vec![public_name, private_name]] {
        let send = |token: &str| {
            Request::builder()
                .method("POST")
                .uri("/admin/media/download-zip")
                .header("cookie", format!("sakka_session={token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"filenames":filenames}).to_string(),
                ))
                .unwrap()
        };
        let denied = app.clone().oneshot(send(&outsider_token)).await.unwrap();
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);

        let allowed = app.clone().oneshot(send(&owner_token)).await.unwrap();
        assert_eq!(allowed.status(), StatusCode::OK);
        let data = axum::body::to_bytes(allowed.into_body(), 1 << 20)
            .await
            .unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        use std::io::Read;
        let mut extracted = Vec::new();
        archive
            .by_name("secret.txt")
            .unwrap()
            .read_to_end(&mut extracted)
            .unwrap();
        assert_eq!(extracted, private_bytes);
    }
}
