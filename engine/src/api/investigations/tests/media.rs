//! Original delivery, response-buffer admission and exact file identities.
use super::*;
use sha2::{Digest, Sha256};

pub(super) async fn seed(f: &Fixture, filename: &str, data: &[u8], content_type: &str) {
    f.state
        .backend("local")
        .unwrap()
        .upload(filename, data, content_type)
        .await
        .unwrap();
    sakka_db::media::upsert(
        &f.state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: content_type.into(),
            size: data.len() as i64,
            sha256: Sha256::digest(data)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn original_media_is_download_safe_and_each_get_is_audited() {
    let f = Fixture::new().await;
    let bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><text>Reported original</text></svg>";
    seed(&f, "vault/file.svg", bytes, "image/svg+xml").await;
    let grant = f.grant("/media/vault/file.svg").await;
    let id = grant["id"].as_str().unwrap();
    let path = format!("/admin/investigations/{id}/content");
    for range in [None, Some("bytes=0-3"), None] {
        let mut request = Request::builder()
            .uri(&path)
            .header("cookie", format!("sakka_session={}", f.token))
            .header("accept", "image/avif,image/webp,*/*");
        if let Some(range) = range {
            request = request.header("range", range);
        }
        let response = crate::api::router(f.state.clone())
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.headers()["content-disposition"]
                .to_str()
                .unwrap()
                .starts_with("attachment")
        );
        assert!(
            response.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("sandbox")
        );
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(response.headers()["accept-ranges"], "none");
        assert_eq!(
            to_bytes(response.into_body(), 1024).await.unwrap().as_ref(),
            bytes
        );
    }
    assert_eq!(
        f.send(Some(&f.token), "HEAD", &path, serde_json::json!({}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let views: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM investigation_events WHERE grant_id=$1 AND action='viewed'",
    ))
    .bind(id)
    .fetch_one(&f.state.pool)
    .await
    .unwrap();
    assert_eq!(
        views, 3,
        "one event per admitted GET, including ranges and retries"
    );
    assert_eq!(f.state.investigation_semaphore.available_permits(), 2);
}

#[tokio::test]
async fn response_buffers_keep_admission_until_their_bytes_are_released() {
    let f = Fixture::new().await;
    seed(&f, "vault/file.txt", b"exact original", "text/plain").await;
    let grant = f.grant("/media/vault/file.txt").await;
    let path = format!(
        "/admin/investigations/{}/content",
        grant["id"].as_str().unwrap()
    );
    let request = || {
        Request::builder()
            .uri(&path)
            .header("cookie", format!("sakka_session={}", f.token))
            .body(Body::empty())
            .unwrap()
    };
    let first = crate::api::router(f.state.clone())
        .oneshot(request())
        .await
        .unwrap();
    let second = crate::api::router(f.state.clone())
        .oneshot(request())
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(f.state.investigation_semaphore.available_permits(), 0);
    assert_eq!(
        f.send(Some(&f.token), "GET", &path, serde_json::json!({}))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    drop(first);
    assert_eq!(
        f.send(Some(&f.token), "GET", &path, serde_json::json!({}))
            .await
            .0,
        StatusCode::OK
    );
    drop(second);
    assert_eq!(f.state.investigation_semaphore.available_permits(), 2);
}

#[tokio::test]
async fn changed_originals_and_expired_grants_return_no_bytes() {
    let f = Fixture::new().await;
    seed(&f, "vault/file.txt", b"exact original", "text/plain").await;
    let grant = f.grant("/media/vault/file.txt").await;
    let path = format!(
        "/admin/investigations/{}/content",
        grant["id"].as_str().unwrap()
    );
    sakka_db::media::set_visibility(&f.state.pool, "vault/file.txt", false)
        .await
        .unwrap();
    sakka_db::media::set_visibility(&f.state.pool, "vault/file.txt", true)
        .await
        .unwrap();
    let (status, _, bytes) = f
        .send(Some(&f.token), "GET", &path, serde_json::json!({}))
        .await;
    assert_eq!(status, StatusCode::GONE);
    assert!(!bytes.windows(14).any(|w| w == b"exact original"));
    let grant = f.grant("/media/vault/file.txt").await;
    let now = sakka_content::dates::now_seconds();
    sqlx::query(sakka_db::sq(
        "UPDATE investigation_grants SET created_at=$1,expires_at=$2 WHERE id=$3",
    ))
    .bind(now - 3601)
    .bind(now - 1)
    .bind(grant["id"].as_str().unwrap())
    .execute(&f.state.pool)
    .await
    .unwrap();
    let path = format!(
        "/admin/investigations/{}/content",
        grant["id"].as_str().unwrap()
    );
    assert_eq!(
        f.send(Some(&f.token), "GET", &path, serde_json::json!({}))
            .await
            .0,
        StatusCode::GONE
    );
}
