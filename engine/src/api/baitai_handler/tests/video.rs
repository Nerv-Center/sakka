use super::*;

/// Full video round-trip: enqueue a video job with params_json, claim via
/// next_job (assert Job.video is populated + variants has /variant/mp4),
/// PUT fake MP4 bytes, complete, verify storage at the server-derived path.
#[tokio::test]
async fn video_job_round_trip() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    // Upload a fake video source so /source can serve it.
    let backend = state.backend(&state.default_backend).unwrap();
    backend
        .upload("media/clip.mkv", b"VIDEODATA", "video/x-matroska")
        .await
        .unwrap();

    // Enqueue a video job with VideoParams snapshot.
    let params = baitai_types::VideoParams {
        normalize: true,
        optimize: true,
        crf: 23,
        av1: false,
        max_height: 0,
    };
    let params_json = serde_json::to_string(&params).unwrap();
    enqueue_bound(
        &state,
        "media/clip.mkv",
        Some("media"),
        &state.default_backend,
        "video",
        0,
        Some(&params_json),
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim — next_job must populate Job.video and give exactly one variant (mp4 only).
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
    let job = parsed.job.expect("a video job");
    assert_eq!(job.kind, baitai_types::JobKind::Video, "kind must be Video");
    assert!(
        job.video.is_some(),
        "Job.video must be populated for video jobs"
    );
    let vp = job.video.unwrap();
    assert_eq!(vp.crf, 23);
    assert!(!vp.av1);
    assert_eq!(
        job.outputs.len(),
        1,
        "av1=false video job must have exactly one output"
    );
    assert_eq!(
        job.outputs[0].format, "mp4",
        "H.264 job output format must be mp4"
    );

    // PUT fake MP4 bytes via the capability URL — NO auth header.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&job.outputs[0].url)
                .body(Body::from("MP4DATA"))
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

    // Variant must land at the server-derived video variant path.
    let stored = backend.get("media/.variants/clip.mkv.mp4").await.unwrap();
    assert_eq!(
        &stored[..],
        b"MP4DATA",
        "video bytes must land at the server-derived path"
    );
    let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.status, "done");
}

/// Video job with av1=true must carry two variant URLs: /variant/mp4 first,
/// /variant/av1 second. Both PUTs must succeed and land at their derived paths.
#[tokio::test]
async fn video_job_av1_dual_variant_round_trip() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    let backend = state.backend(&state.default_backend).unwrap();
    backend
        .upload("media/film.mkv", b"VIDEODATA", "video/x-matroska")
        .await
        .unwrap();

    // Enqueue a video job with av1=true.
    let params = baitai_types::VideoParams {
        normalize: true,
        optimize: true,
        crf: 28,
        av1: true,
        max_height: 0,
    };
    let params_json = serde_json::to_string(&params).unwrap();
    enqueue_bound(
        &state,
        "media/film.mkv",
        Some("media"),
        &state.default_backend,
        "video",
        0,
        Some(&params_json),
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim — must give exactly two variants: mp4 first, av1 second.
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
    let job = parsed.job.expect("a video job with av1=true");
    assert_eq!(job.kind, baitai_types::JobKind::Video);
    assert_eq!(
        job.outputs.len(),
        2,
        "av1=true video job must have two outputs"
    );
    assert_eq!(job.outputs[0].format, "mp4", "first output must be mp4");
    assert_eq!(job.outputs[1].format, "av1", "second output must be av1");

    // PUT both variants via their capability URLs — NO auth header.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&job.outputs[0].url)
                .body(Body::from("MP4BYTES"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "PUT mp4 variant must succeed"
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(&job.outputs[1].url)
                .body(Body::from("AV1BYTES"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "PUT av1 variant must succeed"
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

    // Both variants must land at their server-derived paths.
    let mp4 = backend.get("media/.variants/film.mkv.mp4").await.unwrap();
    assert_eq!(
        &mp4[..],
        b"MP4BYTES",
        "mp4 bytes must land at .variants/film.mkv.mp4"
    );
    let av1 = backend
        .get("media/.variants/film.mkv.av1.mp4")
        .await
        .unwrap();
    assert_eq!(
        &av1[..],
        b"AV1BYTES",
        "av1 bytes must land at .variants/film.mkv.av1.mp4"
    );

    let done = sakka_db::baitai_jobs::get(&state.pool, job.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.status, "done");
}

/// Video with av1=false: variants has exactly ["mp4"]; av1=true: ["mp4","av1"].
/// Avif: ["avif"]. Blender: ["png"]. Validates the per-kind variant slots.
#[tokio::test]
async fn next_job_variants_per_kind() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    let backend = state.backend(&state.default_backend).unwrap();
    let auth = format!("Bearer {raw}");

    // Helper: extract format slugs from a claimed job's outputs.
    let fmt_slugs_of = |job: baitai_types::Job| -> Vec<String> {
        job.outputs.iter().map(|o| o.format.clone()).collect()
    };

    // avif → ["avif"]
    backend.upload("img.png", b"x", "image/png").await.unwrap();
    enqueue_bound(
        &state,
        "img.png",
        None,
        &state.default_backend,
        "avif",
        80,
        None,
    )
    .await
    .unwrap();
    let res = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
        .unwrap()
        .job
        .expect("avif job");
    assert_eq!(
        fmt_slugs_of(j),
        ["avif"],
        "avif job must have variants=[avif]"
    );

    // video av1=false → ["mp4"]
    backend
        .upload("v.mkv", b"x", "video/x-matroska")
        .await
        .unwrap();
    let vp_no_av1 = serde_json::to_string(&baitai_types::VideoParams {
        normalize: true,
        optimize: true,
        crf: 23,
        av1: false,
        max_height: 0,
    })
    .unwrap();
    enqueue_bound(
        &state,
        "v.mkv",
        None,
        &state.default_backend,
        "video",
        0,
        Some(&vp_no_av1),
    )
    .await
    .unwrap();
    let res = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
        .unwrap()
        .job
        .expect("video mp4 job");
    assert_eq!(
        fmt_slugs_of(j),
        ["mp4"],
        "video av1=false must have variants=[mp4]"
    );

    // video av1=true → ["mp4","av1"]
    backend
        .upload("a.mkv", b"x", "video/x-matroska")
        .await
        .unwrap();
    let vp_av1 = serde_json::to_string(&baitai_types::VideoParams {
        normalize: true,
        optimize: true,
        crf: 28,
        av1: true,
        max_height: 0,
    })
    .unwrap();
    enqueue_bound(
        &state,
        "a.mkv",
        None,
        &state.default_backend,
        "video",
        0,
        Some(&vp_av1),
    )
    .await
    .unwrap();
    let res = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
        .unwrap()
        .job
        .expect("video av1 job");
    assert_eq!(
        fmt_slugs_of(j),
        ["mp4", "av1"],
        "video av1=true must have variants=[mp4,av1]"
    );

    // blender → ["png"]
    backend
        .upload("s.blend", b"x", "application/x-blender")
        .await
        .unwrap();
    let bp = r#"{"frame":1,"format":"png","engine":null}"#;
    enqueue_bound(
        &state,
        "s.blend",
        None,
        &state.default_backend,
        "blender",
        0,
        Some(bp),
    )
    .await
    .unwrap();
    let res = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/baitai/jobs/next")
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let j = serde_json::from_slice::<baitai_types::NextJobResponse>(&bytes)
        .unwrap()
        .job
        .expect("blender job");
    assert_eq!(
        fmt_slugs_of(j),
        ["png"],
        "blender png job must have variants=[png]"
    );
}
