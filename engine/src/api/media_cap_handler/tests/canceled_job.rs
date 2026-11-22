//! Canceling an encode job must revoke its signed variant write URL.

use super::*;

#[tokio::test]
async fn canceled_job_cannot_store_variant_through_its_capability() {
    let tmp = TempDir::new().unwrap();
    let state = test_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "blog", "public").await;
    let backend = state.default_backend.clone();
    let variant = "blog/.variants/cat.png.avif";
    let cap = bound_cap(&state, &backend, variant, CapOp::Write, now() + 3600).await;
    let read_cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() + 3600).await;
    let source_url = format!("/media-cap/{read_cap}");
    let output_url = format!("/media-cap/{cap}");
    let outputs = serde_json::json!([{"format":"avif","url":output_url}]).to_string();
    let job_id = sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "blog/cat.png",
        Some("blog"),
        &backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    sqlx::query("UPDATE baitai_jobs SET download_url = $1, outputs_json = $2 WHERE id = $3")
        .bind(&source_url)
        .bind(&outputs)
        .bind(job_id)
        .execute(&state.pool)
        .await
        .unwrap();
    let (_, admin_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "cancel-cap-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = crate::api::router(state.clone());
    let canceled = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/admin/baitai/jobs/{job_id}/cancel"))
                .header("cookie", format!("sakka_session={admin_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(canceled.status(), StatusCode::OK);
    let read = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(source_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read.status(), StatusCode::FORBIDDEN);
    let stored = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(output_url)
                .body(Body::from("FORGED AFTER CANCEL"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stored.status(), StatusCode::FORBIDDEN);
    assert!(state.backend(&backend).unwrap().get(variant).await.is_err());
}
