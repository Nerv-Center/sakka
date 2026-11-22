//! Per-space access to encoding queue metadata and state changes.

use super::*;

#[tokio::test]
async fn list_jobs_hides_unreadable_private_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "open", "public").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "vault", "private").await;
    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "open/clip.mp4",
        Some("open"),
        "local",
        "video",
        0,
        None,
    )
    .await
    .unwrap();
    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "vault/secret.mp4",
        Some("vault"),
        "local",
        "video",
        0,
        None,
    )
    .await
    .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "open/private.png".into(),
            content_type: "image/png".into(),
            size: 7,
            sha256: "a".repeat(64),
            uploaded_at: sakka_content::dates::now_seconds(),
            uploaded_by: None,
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "open/private.png",
        Some("open"),
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    let token = create_session(&state.pool, "queue-outsider", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state.clone());
    let response = app
        .clone()
        .oneshot(get_req("/admin/baitai/jobs", Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    let jobs = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    let names: Vec<_> = jobs["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|job| job["media_filename"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["open/clip.mp4"]);

    let id = sakka_db::users::find_by_username(&state.pool, "queue-outsider")
        .await
        .unwrap()
        .unwrap()
        .id;
    sakka_db::permissions::set(&state.pool, id, "vault", "reader")
        .await
        .unwrap();
    let response = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&token)))
        .await
        .unwrap();
    let body = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    let jobs = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    assert_eq!(jobs["jobs"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn cancel_private_job_requires_source_access() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "vault", "private").await;
    let job_id = sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "vault/secret.mp4",
        Some("vault"),
        "local",
        "video",
        0,
        None,
    )
    .await
    .unwrap();
    let token = create_session(&state.pool, "cancel-outsider", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state.clone());
    let uri = format!("/admin/baitai/jobs/{job_id}/cancel");
    let response = app
        .clone()
        .oneshot(post_req(&uri, Some(&token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        sakka_db::baitai_jobs::get(&state.pool, job_id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "pending"
    );

    let id = sakka_db::users::find_by_username(&state.pool, "cancel-outsider")
        .await
        .unwrap()
        .unwrap()
        .id;
    sakka_db::permissions::set(&state.pool, id, "vault", "reader")
        .await
        .unwrap();
    let response = app.oneshot(post_req(&uri, Some(&token))).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        sakka_db::baitai_jobs::get(&state.pool, job_id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "canceled"
    );
}
