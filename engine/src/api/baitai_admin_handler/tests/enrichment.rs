//! Encoding queue response enrichment regressions.
use super::*;

// ── DTO enrichment: params, output_path, error_log ────────────────────────

/// A video job with params_json exposes parsed `params` (crf/av1/etc.) and
/// an `output_path` ending in `.av1.mp4` (when av1=true).
#[tokio::test]
async fn list_jobs_exposes_video_params_and_output_path() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "studio", "public").await;

    let params_json = r#"{"normalize":true,"optimize":true,"crf":28,"av1":true,"max_height":720}"#;
    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "studio/clip.mkv",
        Some("studio"),
        "local",
        "video",
        0,
        Some(params_json),
    )
    .await
    .unwrap();

    let tok = create_session(&state.pool, "admin-params", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job = &val["jobs"][0];

    // params must be parsed
    let params = &job["params"];
    assert_eq!(params["crf"], 28, "crf must be 28");
    assert_eq!(params["av1"], true, "av1 must be true");
    assert_eq!(params["normalize"], true);
    assert_eq!(params["optimize"], true);
    assert_eq!(params["max_height"], 720);

    // output_path for av1=true video must end with .av1.mp4
    let output_path = job["output_path"]
        .as_str()
        .expect("output_path must be present");
    assert!(
        output_path.ends_with(".av1.mp4"),
        "av1 video output_path must end with .av1.mp4, got: {output_path}"
    );

    // backend must be surfaced
    assert_eq!(job["backend"], "local");
}

/// A failed job with an error_log exposes a structured JSON array where the
/// last element carries the expected stage, exit_code, summary, and log.
#[tokio::test]
async fn list_jobs_exposes_error_log_for_failed_job() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "studio", "public").await;

    // Create an API token owner (claimed_by FK).
    let hash = crate::api::auth::hash_password("pw").expect("hash");
    let uid = sakka_db::users::create(
        &state.pool,
        "enc-owner-err",
        &hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let tok_hash = crate::api::auth::sha256_hex("baitai-raw-tok-err");
    let tid = sakka_db::api_tokens::create(&state.pool, uid, "enc-err", &tok_hash, "baitai", None)
        .await
        .unwrap();

    let jid = sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "studio/clip.mkv",
        Some("studio"),
        "local",
        "video",
        0,
        None,
    )
    .await
    .unwrap();

    // Claim and drive to terminal-failed with full diagnostics.
    sakka_db::baitai_jobs::claim_next(&state.pool, tid, 600, &[])
        .await
        .unwrap();
    sakka_db::baitai_jobs::mark_failed_detailed(
        &state.pool,
        jid,
        "boom",
        "transcode",
        Some(1),
        "ffmpeg: bad",
        1, // max_attempts=1 → terminal
    )
    .await
    .unwrap();

    let admin_tok = create_session(&state.pool, "admin-errlog", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&admin_tok)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job = &val["jobs"][0];

    // last_error must be the summary string
    assert_eq!(job["last_error"], "boom");

    // error_log must be a non-empty JSON array
    let log_arr = job["error_log"]
        .as_array()
        .expect("error_log must be a JSON array");
    assert!(!log_arr.is_empty(), "error_log must not be empty");

    // The last entry must carry the expected diagnostics
    let last = log_arr.last().unwrap();
    assert_eq!(last["stage"], "transcode", "stage must be transcode");
    assert_eq!(last["exit_code"], 1, "exit_code must be 1");
    assert_eq!(last["summary"], "boom", "summary must match");
    let log_str = last["log"].as_str().expect("log must be a string");
    assert!(
        log_str.contains("ffmpeg"),
        "log must contain the captured stderr, got: {log_str}"
    );
}

/// An avif job exposes `params: null` and an `output_path` ending `.avif`.
#[tokio::test]
async fn list_jobs_avif_job_has_null_params_and_avif_output_path() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "blog", "public").await;

    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "blog/photo.png",
        Some("blog"),
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap();

    let tok = create_session(&state.pool, "admin-avif", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job = &val["jobs"][0];

    // params must be null for image jobs
    assert!(
        job["params"].is_null(),
        "avif job params must be null, got: {}",
        job["params"]
    );

    // output_path must end with .avif
    let output_path = job["output_path"]
        .as_str()
        .expect("output_path must be present");
    assert!(
        output_path.ends_with(".avif"),
        "avif output_path must end with .avif, got: {output_path}"
    );
}

// -- DTO enrichment: source_specs -----------------------------------------------

/// A video job whose media row has probe_json exposes source_specs.
#[tokio::test]
async fn list_jobs_video_with_probe_exposes_source_specs() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "studio", "public").await;

    // Insert a media row and then set probe_json (upsert does not write probe_json).
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "studio/clip.mkv".to_string(),
            content_type: "video/x-matroska".into(),
            size: 42,
            sha256: "aabbcc".into(),
            uploaded_at: 1_000_000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    sakka_db::media::set_probe_json(
        &state.pool,
        "studio/clip.mkv",
        r#"{"codec":"h264","width":1920,"height":1080,"fps":29.97,"duration_secs":123.0}"#,
    )
    .await
    .unwrap();

    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "studio/clip.mkv",
        Some("studio"),
        "local",
        "video",
        0,
        None,
    )
    .await
    .unwrap();

    let tok = create_session(&state.pool, "admin-probe", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job = &val["jobs"][0];

    let specs = &job["source_specs"];
    assert!(
        !specs.is_null(),
        "source_specs must be present for a video job with probe_json"
    );
    assert_eq!(specs["codec"], "h264");
    assert_eq!(specs["width"], 1920);
    assert_eq!(specs["height"], 1080);
}

/// A video job whose media row has NO probe_json -> source_specs is null.
#[tokio::test]
async fn list_jobs_video_without_probe_has_null_source_specs() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "blog", "public").await;

    // Insert a media row WITHOUT probe_json (the default).
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "blog/video.mp4".to_string(),
            content_type: "video/mp4".into(),
            size: 100,
            sha256: "deadbeef".into(),
            uploaded_at: 1_000_000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "blog/video.mp4",
        Some("blog"),
        "local",
        "video",
        0,
        None,
    )
    .await
    .unwrap();

    let tok = create_session(
        &state.pool,
        "admin-probe-null",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job = &val["jobs"][0];
    assert!(
        job["source_specs"].is_null(),
        "source_specs must be null when no probe_json stored"
    );
}

/// Non-video (avif) job -> source_specs is always null.
#[tokio::test]
async fn list_jobs_non_video_has_null_source_specs() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "blog", "public").await;

    sakka_db::test_support::baitai_jobs::enqueue(
        &state.pool,
        "blog/photo.png",
        Some("blog"),
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap();

    let tok = create_session(&state.pool, "admin-probe-nv", sakka_db::users::Role::Admin).await;
    let app = crate::api::router(state);
    let resp = app
        .oneshot(get_req("/admin/baitai/jobs", Some(&tok)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let job = &val["jobs"][0];
    assert!(
        job["source_specs"].is_null(),
        "non-video job must always have null source_specs"
    );
}
