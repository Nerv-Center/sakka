use super::*;

/// A job with an unrecognised kind must be terminally failed and NOT
/// dispatched to the worker. Before this fix, `unwrap_or(JobKind::Avif)`
/// would have returned it as an Avif job, causing wrong-format data to be
/// written to the original's avif variant path.
#[tokio::test]
async fn next_job_fails_unrecognised_kind() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    // Enqueue a job with a bogus kind string that JobKind::parse cannot recognise.
    let bogus_id = enqueue_bound(
        &state,
        "x.png",
        None,
        &state.default_backend,
        "bogus",
        0,
        None,
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // GET /next — must return {"job": null}, not dispatch the bogus job.
    let res = app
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
    assert!(
        parsed.job.is_none(),
        "bogus-kind job must not be dispatched; got: {:?}",
        parsed.job
    );

    // The bogus job must be in terminal 'failed' state in the DB.
    let row = sakka_db::baitai_jobs::get(&state.pool, bogus_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.status, "failed",
        "bogus-kind job must be marked terminal failed"
    );
    assert_eq!(row.last_error.as_deref(), Some("unrecognised job kind"));
}

/// POST /fail with stage + exit_code + log persists all fields to error_log.
/// Mirrors the worker contract end-to-end at the HTTP layer.
#[tokio::test]
async fn fail_with_diagnostics_persists_stage_exit_code_and_log() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("x.png", b"x", "image/png")
        .await
        .unwrap();
    let job_id = enqueue_bound(
        &state,
        "x.png",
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

    // Claim the job so it is 'processing'.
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

    // POST /fail with full diagnostics.
    let claim = claim_token_for(&state, job_id).await;
    let fail_body = serde_json::json!({
        "error": "ffmpeg transcode failed",
        "stage": "transcode",
        "exit_code": 1,
        "log": "ffmpeg: invalid data found when processing input\nError reading stream"
    })
    .to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v1/baitai/jobs/{job_id}/fail"))
                .header("authorization", &auth)
                .header("x-baitai-claim", &claim)
                .header("content-type", "application/json")
                .body(Body::from(fail_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT, "fail must return 204");

    // Verify the row: last_error set, error_log has the right entry.
    let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.last_error.as_deref(), Some("ffmpeg transcode failed"));

    let entries: Vec<sakka_db::baitai_jobs::AttemptFailure> =
        serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.stage, "transcode", "stage must persist");
    assert_eq!(entry.exit_code, Some(1), "exit_code must persist");
    assert!(
        entry.log.contains("invalid data"),
        "log tail must contain the captured stderr, got: {:?}",
        entry.log
    );
    assert_eq!(entry.summary, "ffmpeg transcode failed");
}

/// POST /fail with only `error` remains a valid payload for updated workers.
#[tokio::test]
async fn fail_old_payload_without_diagnostics_still_works() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;

    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("y.png", b"y", "image/png")
        .await
        .unwrap();
    let job_id = enqueue_bound(
        &state,
        "y.png",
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

    // Old-style payload: only `error`.
    let claim = claim_token_for(&state, job_id).await;
    let fail_body = r#"{"error":"encoder produced no output"}"#;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v1/baitai/jobs/{job_id}/fail"))
                .header("authorization", &auth)
                .header("x-baitai-claim", &claim)
                .header("content-type", "application/json")
                .body(Body::from(fail_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "old-style fail payload must be accepted"
    );

    let row = sakka_db::baitai_jobs::get(&state.pool, job_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.last_error.as_deref(),
        Some("encoder produced no output")
    );

    let entries: Vec<sakka_db::baitai_jobs::AttemptFailure> =
        serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
    assert_eq!(entries.len(), 1);
    // When stage is absent the handler defaults to "encode".
    assert_eq!(
        entries[0].stage, "encode",
        "missing stage defaults to 'encode'"
    );
}

/// Security: PUT /variant/avif to a VIDEO job must be rejected with 400.
/// The format/kind mismatch guard must cover cross-kind uploads.
#[tokio::test]
async fn put_variant_rejects_image_format_on_video_job() {
    let tmp = TempDir::new().unwrap();
    let (state, raw) = state_with_baitai_token(tmp.path()).await;
    state
        .backend(&state.default_backend)
        .unwrap()
        .upload("v.mkv", b"x", "video/x-matroska")
        .await
        .unwrap();
    enqueue_bound(
        &state,
        "v.mkv",
        None,
        &state.default_backend,
        "video",
        0,
        None,
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let auth = format!("Bearer {raw}");

    // Claim the video job.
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

    // PUT /variant/avif to a video job → 400 (format/kind mismatch).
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
        "avif format must be rejected on a video job"
    );

    // PUT /variant/jxl to a video job → also 400.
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
    assert_eq!(
        res.status(),
        StatusCode::BAD_REQUEST,
        "jxl format must be rejected on a video job"
    );
}
