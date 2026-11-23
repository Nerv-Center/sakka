use super::*;

#[tokio::test]
async fn claim_download_complete_round_trip() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    // Upload an original through the default backend so /source can serve it.
    let backend = state.backend(&state.default_backend).unwrap();
    backend
        .upload("blog/photo.png", b"PNGDATA", "image/png")
        .await
        .unwrap();
    // Enqueue an AVIF job for it.
    enqueue_bound(
        &state,
        "blog/photo.png",
        Some("blog"),
        &state.default_backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
    let job = parsed.job.expect("a job");
    assert_eq!(job.kind, baitai_types::JobKind::Avif);
    assert!(
        job.download_url.starts_with("/media-cap/"),
        "source is a capability URL"
    );

    // Download the original via the capability — NO auth header (cap is the auth).
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&job.download_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let src = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(&src[..], b"PNGDATA");

    // avif job has exactly one output (format "avif") via a capability URL.
    assert_eq!(job.outputs.len(), 1, "avif job must have one output");
    assert_eq!(job.outputs[0].format, "avif");
    assert!(
        job.outputs[0].url.starts_with("/media-cap/"),
        "variant target is a capability URL"
    );

    // PUT the variant via the capability — NO auth header.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&job.outputs[0].url)
                .body(Body::from("AVIFDATA"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // Complete.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v1/baitai/jobs/{}/complete", job.id))
                .header("authorization", &auth)
                .header("x-baitai-claim", job.claim_token.as_deref().unwrap())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // The variant landed at the server-derived .variants path; the job is done.
    let stored = state
        .backend(&state.default_backend)
        .unwrap()
        .get("blog/.variants/photo.png.avif")
        .await
        .unwrap();
    assert_eq!(&stored[..], b"AVIFDATA");
    let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.status, "done");
}

#[tokio::test]
async fn next_job_mints_caps_bound_to_the_claim() {
    // A job enqueued via the cap authority (submit-time minting) must have
    // next_job RELAY the stored caps verbatim — not re-mint at claim.
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("blog/cat.png", b"PNG", "image/png")
        .await
        .unwrap();

    let media_row = sakka_db::media::MediaRow {
        filename: "blog/cat.png".into(),
        content_type: "image/png".into(),
        size: 3,
        sha256: "abc".into(),
        uploaded_at: 1_000_000,
        uploaded_by: None,
        backend: state.default_backend.clone(),
        is_private: false,
        probe_json: None,
    };
    sakka_db::media::upsert(&state.pool, &media_row)
        .await
        .unwrap();
    public_space(&state, "blog/cat.png").await;
    let id = crate::api::baitai_submit::submit_system(
        &state,
        &media_row,
        baitai_types::JobKind::Avif,
        80,
        None,
    )
    .await
    .unwrap();

    let stored = sakka_db::baitai_jobs::get(&state.pool, id)
        .await
        .unwrap()
        .unwrap();
    assert!(stored.download_url.is_none(), "submit stores no caps");

    let res = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", format!("Bearer {raw}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let job = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
        .unwrap()
        .job
        .expect("a job");
    let token = job.download_url.strip_prefix("/media-cap/").unwrap();
    let cap = sakka_auth::media_cap::validate_media_cap(
        state.share_secret.as_bytes(),
        token,
        sakka_content::dates::now_seconds() as u64,
    )
    .unwrap();
    assert_eq!(cap.job_id, id, "the cap names the claimed job");
    assert_eq!(
        cap.claim_digest,
        Some(sakka_db::baitai_jobs::claim_digest(
            job.claim_token.as_deref().unwrap()
        )),
        "the cap is bound to this claim"
    );
    assert_eq!(job.outputs.len(), 1);
    assert_eq!(job.outputs[0].format, "avif");
}

#[tokio::test]
async fn put_variant_rejects_mismatched_format() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("a.png", b"x", "image/png")
        .await
        .unwrap();
    enqueue_bound(
        &state,
        "a.png",
        None,
        &state.default_backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim it (so it is 'processing' and claimed by this token).
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // The job is AVIF; PUT a JXL variant → 400.
    let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
        .await
        .unwrap()[0]
        .id;
    let claim = claim_token_for(&state, id).await;
    let res = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/v1/baitai/jobs/{id}/variant/jxl"))
                .header("authorization", &auth)
                .header("x-baitai-claim", &claim)
                .body(Body::from("x"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

/// A job whose media_filename tries to escape its directory (a hostile or
/// corrupted row, or a standalone deployment with no upstream sanitizer) must
/// be refused before any backend path op — both on source read and variant write.
#[tokio::test]
async fn claimed_job_rejects_traversal_media_filename() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    enqueue_bound(
        &state,
        "../../etc/evil.png",
        None,
        &state.default_backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");
    // Seed an already-processing corrupt row to exercise byte-plane path
    // validation independently of dispatch's rejection of unbound jobs.
    let token =
        sakka_db::test_support::api_token_by_hash(&state.pool, &crate::api::auth::sha256_hex(&raw))
            .await
            .unwrap()
            .unwrap();
    sakka_db::baitai_jobs::claim_next(&state.pool, token.id, 600, &[])
        .await
        .unwrap()
        .unwrap();
    let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
        .await
        .unwrap()[0]
        .id;
    let claim = claim_token_for(&state, id).await;

    let src = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/baitai/jobs/{id}/source"))
                .header("authorization", &auth)
                .header("x-baitai-claim", &claim)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        src.status(),
        StatusCode::BAD_REQUEST,
        "source read must reject traversal"
    );

    let put = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/v1/baitai/jobs/{id}/variant/avif"))
                .header("authorization", &auth)
                .header("x-baitai-claim", &claim)
                .body(Body::from("x"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        put.status(),
        StatusCode::BAD_REQUEST,
        "variant write must reject traversal"
    );
}

/// A retried job (one that PUT its variant but died before `complete`) must
/// not 500 because the destination already exists. Variant output is
/// deterministic, so overwriting is correct.
#[tokio::test]
async fn put_variant_is_idempotent_on_retry() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("blog/photo.png", b"PNGDATA", "image/png")
        .await
        .unwrap();
    enqueue_bound(
        &state,
        "blog/photo.png",
        Some("blog"),
        &state.default_backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim the job (puts it in 'processing' state).
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let parsed: baitai_types::NextJobResponse = serde_json::from_slice(&bytes).unwrap();
    let job = parsed.job.expect("a job should be claimed");
    assert_eq!(job.outputs.len(), 1, "avif job must have one output");
    let upload_url = job.outputs[0].url.clone();

    // First PUT — simulates the worker writing the variant before dying.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&upload_url)
                .body(Body::from("AVIFDATA_V1"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "first PUT must succeed"
    );

    // Second PUT (retry) — must NOT 500 even though the file already exists.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&upload_url)
                .body(Body::from("AVIFDATA_V2"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "retried PUT must be idempotent (not 500)"
    );

    // The stored bytes must reflect the latest PUT.
    let stored = state
        .backend(&state.default_backend)
        .unwrap()
        .get("blog/.variants/photo.png.avif")
        .await
        .unwrap();
    assert_eq!(
        &stored[..],
        b"AVIFDATA_V2",
        "retry must overwrite with latest data"
    );
}
