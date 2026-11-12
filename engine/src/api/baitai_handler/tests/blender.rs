use super::*;

// ── Blender tests ────────────────────────────────────────────────────────

/// Claim with `?kinds=blender` returns only a blender job when both a video
/// and a blender job are enqueued. The video job (older) must be skipped.
#[tokio::test]
async fn claim_with_kinds_blender_skips_video_job() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    let backend = state.backend(&state.default_backend).unwrap();
    backend
        .upload("clip.mkv", b"VIDEODATA", "video/x-matroska")
        .await
        .unwrap();
    backend
        .upload("scene.blend", b"BLENDDATA", "application/x-blender")
        .await
        .unwrap();

    // Enqueue video first (older), then blender.
    enqueue_bound(
        &state,
        "clip.mkv",
        None,
        &state.default_backend,
        "video",
        0,
        None,
    )
    .await
    .unwrap();
    let blender_id = enqueue_bound(
        &state,
        "scene.blend",
        None,
        &state.default_backend,
        "blender",
        0,
        Some(r#"{"frame":1,"format":"png","engine":null}"#),
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim with ?kinds=blender — must skip the older video job and return
    // the blender job.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next?kinds=blender")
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
    let job = parsed.job.expect("a blender job must be returned");
    assert_eq!(
        job.id, blender_id,
        "must return the blender job, not the video job"
    );
    assert_eq!(job.kind, baitai_types::JobKind::Blender);
}

/// Full blender round-trip: enqueue, claim, verify Job.blender + variants,
/// PUT bytes, complete, verify storage path, job done.
#[tokio::test]
async fn blender_job_round_trip() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    let backend = state.backend(&state.default_backend).unwrap();
    backend
        .upload("renders/scene.blend", b"BLENDDATA", "application/x-blender")
        .await
        .unwrap();

    let params_json = r#"{"frame":3,"format":"png","engine":null}"#;
    enqueue_bound(
        &state,
        "renders/scene.blend",
        Some("renders"),
        &state.default_backend,
        "blender",
        0,
        Some(params_json),
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim — next_job must populate Job.blender with exactly one variant (/variant/png).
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
    let job = parsed.job.expect("a blender job");
    assert_eq!(
        job.kind,
        baitai_types::JobKind::Blender,
        "kind must be Blender"
    );
    assert!(
        job.blender.is_some(),
        "Job.blender must be populated for blender jobs"
    );
    let bp = job.blender.as_ref().unwrap();
    assert_eq!(bp.frame, 3, "frame must match params_json");
    assert_eq!(bp.format, "png", "format must match params_json");
    assert_eq!(
        job.outputs.len(),
        1,
        "blender job must have exactly one output"
    );
    assert_eq!(
        job.outputs[0].format, "png",
        "blender output format must be png"
    );
    assert!(job.video.is_none(), "video must be None for a blender job");

    // PUT fake PNG bytes via the capability URL — NO auth header.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&job.outputs[0].url)
                .body(Body::from("PNGDATA"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "PUT variant must succeed"
    );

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

    // Variant must land at the server-derived blender variant path.
    // blender_variant_path("renders/scene.blend", 3, "png") =
    //   "renders/.variants/scene.blend.f0003.png"
    let stored = backend
        .get("renders/.variants/scene.blend.f0003.png")
        .await
        .unwrap();
    assert_eq!(
        &stored[..],
        b"PNGDATA",
        "bytes must land at the server-derived blender path"
    );
    let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.status, "done");
}

/// PUT /variant/avif on a blender job → 400 (format not valid for blender).
#[tokio::test]
async fn put_variant_avif_on_blender_job_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("s.blend", b"x", "application/x-blender")
        .await
        .unwrap();
    enqueue_bound(
        &state,
        "s.blend",
        None,
        &state.default_backend,
        "blender",
        0,
        Some(r#"{"frame":1,"format":"png","engine":null}"#),
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim the blender job.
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

    let id = sakka_db::baitai_jobs::list_recent(&state.pool, 1)
        .await
        .unwrap()[0]
        .id;

    // PUT /variant/avif on a blender job → 400.
    let claim = claim_token_for(&state, id).await;
    let res = app
        .clone()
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
        res.status(),
        StatusCode::BAD_REQUEST,
        "avif format must be rejected on a blender job"
    );
}
