//! Raster uploads through the confined worker: which names go there, how each
//! worker answer reaches the uploader, and that a large image leaves the
//! server's memory flat.

use super::*;
use crate::api::media::MAX_FILE_SIZE;
use crate::compiler_process::{
    ProcessLimits,
    tests::support::{
        CPU_LIMIT_WAIT, WORKER_FAILURE_WAIT, peak_memory_bytes, png_header, probe_path, test_png,
    },
};
use axum::http::StatusCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const NOT_PROCESSED: &str = "Image file 'x.png' could not be processed";
const BUSY: &str = "Image processing is busy. Try again.";
const UNAVAILABLE: &str = "Image processing is unavailable.";
/// A 32 x 24 8-bit AVIF, and the same file with ten bytes of its AV1 data
/// changed so that the frame fails to decode.
const AVIF: &[u8] = include_bytes!("testdata/rgb8.avif");
const AVIF_FRAME_DECODE_ERROR: &[u8] = include_bytes!("testdata/rgb8-frame-decode-error.avif");

fn fault_service(operation: &str, limits: ProcessLimits, timeout: Duration) -> CompilerService {
    CompilerService::fixture_limited(
        probe_path(),
        vec!["--fault-worker".into(), operation.into()],
        limits,
        timeout,
    )
}

async fn prepare_file(
    raster: &CompilerService,
    data: Vec<u8>,
    filename: &str,
) -> Result<(Bytes, String), ApiError> {
    let permit = Arc::new(Semaphore::new(1)).acquire_owned().await.unwrap();
    prepare(
        permit,
        Bytes::from(data),
        filename.into(),
        CompilerService::standalone_svg(),
        raster.clone(),
    )
    .await
    .map(|(data, digest, _permit)| (data, digest))
}

fn assert_refused(result: Result<(Bytes, String), ApiError>, status: StatusCode, message: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.status(), status, "{error:?}");
    assert_eq!(error.1, message);
}

fn error_message(body: &[u8]) -> String {
    let body: serde_json::Value = serde_json::from_slice(body).unwrap();
    body["error"].as_str().unwrap().to_owned()
}

async fn state_with(
    project: &tempfile::TempDir,
    raster: CompilerService,
) -> crate::serve::AppState {
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Upload test'\nbase_url = ''\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(project.path(), pool).await;
    sakka_db::settings::set(&state.pool, sakka_db::settings::MEDIA_CONVERT_WEBP, "false")
        .await
        .unwrap();
    state.raster_uploads = raster;
    state
}

#[test]
fn every_listed_extension_is_one_sanitize_decodes() {
    let png = test_png(8, 8);
    for extension in RASTER_EXTENSIONS {
        for name in [
            format!("x.{extension}"),
            format!("x.{}", extension.to_uppercase()),
        ] {
            assert!(is_raster_name(&name), "{name}");
            let result = baitai_media::sanitize_image(&png, &name);
            assert!(matches!(result, Ok(Some(_))), "{name}: {result:?}");
        }
    }
    for name in [
        "x.mp4",
        "x.svg",
        "x.txt",
        "x.pdf",
        "x",
        "x.png.mp4",
        "x.png.txt",
    ] {
        assert!(!is_raster_name(name), "{name}");
        let result = baitai_media::sanitize_image(&png, name);
        assert!(matches!(result, Ok(None)), "{name}: {result:?}");
    }
    assert!(is_raster_name("x.tar.png"));
    assert!(is_raster_name("Photo.PNG"));
}

#[tokio::test]
async fn a_png_is_cleaned_by_the_worker() {
    let raster = CompilerService::standalone_raster_uploads();
    let png = test_png(64, 48);
    let expected = baitai_media::sanitize_image(&png, "x.png")
        .unwrap()
        .unwrap();
    let (data, digest) = prepare_file(&raster, png, "x.png").await.unwrap();
    assert_eq!(&data[..], &expected[..]);
    let expected_digest = Sha256::digest(&expected)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(digest, expected_digest);
    assert_ne!(raster.last_pid(), 0);
}

#[tokio::test]
async fn an_avif_is_cleaned_by_the_worker() {
    let raster = CompilerService::standalone_raster_uploads();
    let expected = baitai_media::sanitize_image(AVIF, "x.avif")
        .unwrap()
        .unwrap();
    let (data, _digest) = prepare_file(&raster, AVIF.to_vec(), "x.avif")
        .await
        .unwrap();
    assert_eq!(&data[..], &expected[..]);
    assert_ne!(raster.last_pid(), 0);
}

#[tokio::test]
async fn a_valid_avif_reaches_storage_through_the_upload_route() {
    let project = tempfile::TempDir::new().unwrap();
    let state = Arc::new(state_with(&project, CompilerService::standalone_raster_uploads()).await);
    let (status, body) = upload(router(state.clone()), "sample.avif", AVIF).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let row = sakka_db::media::find(&state.pool, "sample.avif")
        .await
        .unwrap()
        .expect("the cleaned file should have a media entry");
    assert_eq!(row.content_type, "image/avif");
    assert!(project.path().join("media").join("sample.avif").is_file());
}

/// The published rav1d 1.1.0 panics inside its C API on an AV1 frame that
/// fails to decode, which aborts the worker and answers "could not be
/// processed". baitai's copy of rav1d returns an error instead, so the
/// uploader gets the decoder's reason and nothing is stored.
#[tokio::test]
async fn an_avif_whose_frame_fails_to_decode_is_refused_with_the_reason() {
    let project = tempfile::TempDir::new().unwrap();
    let state = Arc::new(state_with(&project, CompilerService::standalone_raster_uploads()).await);
    let (status, body) = upload(router(state.clone()), "x.avif", AVIF_FRAME_DECODE_ERROR).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
    let message = error_message(&body);
    assert_ne!(
        message, "Image file 'x.avif' could not be processed",
        "the worker did not finish"
    );
    let reason = baitai_media::sanitize_image(AVIF_FRAME_DECODE_ERROR, "x.avif").unwrap_err();
    assert!(format!("{reason:#}").contains("rav1d error"), "{reason:#}");
    assert_eq!(
        message,
        format!("image sanitization failed for 'x.avif': {reason}")
    );
    assert!(
        sakka_db::media::find(&state.pool, "x.avif")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_video_starts_no_raster_worker() {
    let raster = CompilerService::standalone_raster_uploads();
    let video = b"\0\0\0\x18ftypisom\0\0\0\0isommp41".to_vec();
    let (data, _digest) = prepare_file(&raster, video.clone(), "x.mp4").await.unwrap();
    assert_eq!(&data[..], &video[..]);
    assert_eq!(raster.last_pid(), 0);
}

#[tokio::test]
async fn a_refused_image_keeps_todays_message() {
    let raster = CompilerService::standalone_raster_uploads();
    let result = prepare_file(&raster, b"\x89PNG\r\n\x1a\nnot a png".to_vec(), "x.png").await;
    assert_refused(
        result,
        StatusCode::BAD_REQUEST,
        "image sanitization failed for 'x.png': failed to decode PNG for sanitization",
    );
    assert_ne!(raster.last_pid(), 0, "the image was not sent to a worker");
}

#[tokio::test]
async fn a_crashing_worker_means_could_not_be_processed() {
    let raster = fault_service("crash", ProcessLimits::RASTER, WORKER_FAILURE_WAIT);
    let result = prepare_file(&raster, test_png(64, 48), "x.png").await;
    assert_refused(result, StatusCode::BAD_REQUEST, NOT_PROCESSED);
}

#[tokio::test]
async fn a_panicking_worker_means_could_not_be_processed() {
    let raster = fault_service("panic", ProcessLimits::RASTER, WORKER_FAILURE_WAIT);
    let result = prepare_file(&raster, test_png(64, 48), "x.png").await;
    assert_refused(result, StatusCode::BAD_REQUEST, NOT_PROCESSED);
}

#[tokio::test]
async fn a_spinning_worker_means_could_not_be_processed() {
    let raster = fault_service(
        "spin",
        ProcessLimits {
            cpu_seconds: 1,
            ..ProcessLimits::RASTER
        },
        CPU_LIMIT_WAIT,
    );
    let result = prepare_file(&raster, test_png(64, 48), "x.png").await;
    assert_refused(result, StatusCode::BAD_REQUEST, NOT_PROCESSED);
}

#[test]
fn every_raster_worker_error_has_its_response() {
    let reason = || String::from("reason");
    let bad_request = StatusCode::BAD_REQUEST;
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    for (error, status, message) in [
        (CompileError::ResourceLimit, bad_request, NOT_PROCESSED),
        (CompileError::OutputLimit, bad_request, NOT_PROCESSED),
        (
            CompileError::WorkerFailed(reason()),
            bad_request,
            NOT_PROCESSED,
        ),
        (CompileError::Protocol(reason()), bad_request, NOT_PROCESSED),
        (
            CompileError::InvalidInput(reason()),
            bad_request,
            NOT_PROCESSED,
        ),
        (CompileError::InputLimit, bad_request, NOT_PROCESSED),
        (CompileError::Deadline, unavailable, BUSY),
        (CompileError::Busy, unavailable, BUSY),
        (
            CompileError::IsolationUnavailable(reason()),
            unavailable,
            UNAVAILABLE,
        ),
        (CompileError::Cancelled, unavailable, UNAVAILABLE),
        (CompileError::Source(reason()), unavailable, UNAVAILABLE),
    ] {
        let refusal = raster_refusal("x.png", 10, error);
        assert_eq!(refusal.status(), status, "{refusal:?}");
        assert_eq!(refusal.1, message);
    }
}

#[tokio::test]
async fn a_stopped_pool_answers_503_and_stores_nothing() {
    let project = tempfile::TempDir::new().unwrap();
    let raster = CompilerService::standalone_raster_uploads();
    raster.shutdown();
    let state = Arc::new(state_with(&project, raster.clone()).await);
    let (status, body) = upload(router(state.clone()), "x.png", &test_png(64, 48)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body:?}");
    assert_eq!(error_message(&body), UNAVAILABLE);
    assert!(
        sakka_db::media::find(&state.pool, "x.png")
            .await
            .unwrap()
            .is_none()
    );
    assert!(!project.path().join("media").join("x.png").exists());
    assert_eq!(raster.last_pid(), 0);
}

#[tokio::test]
async fn a_panicking_worker_leaves_the_route_answering() {
    let project = tempfile::TempDir::new().unwrap();
    let state = Arc::new(
        state_with(
            &project,
            fault_service("panic", ProcessLimits::RASTER, WORKER_FAILURE_WAIT),
        )
        .await,
    );
    let (status, body) = upload(router(state.clone()), "x.png", &test_png(64, 48)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
    assert_eq!(error_message(&body), NOT_PROCESSED);

    let mut state = Arc::into_inner(state).expect("the router released the state");
    state.raster_uploads = CompilerService::standalone_raster_uploads();
    let state = Arc::new(state);
    let (status, body) = upload(router(state.clone()), "y.png", &test_png(64, 48)).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert!(
        sakka_db::media::find(&state.pool, "y.png")
            .await
            .unwrap()
            .is_some()
    );
    assert!(project.path().join("media").join("y.png").exists());
}

/// A router with the upload route and a `/ping` route over `state`.
fn router(state: Arc<crate::serve::AppState>) -> axum::Router {
    axum::Router::new()
        .route("/upload", axum::routing::post(crate::api::media::upload))
        .route("/ping", axum::routing::get(|| async { "pong" }))
        .layer(axum::Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "owner".into(),
            role: "admin".into(),
        }))
        .with_state(state)
}

/// Uploads `data` as `filename` through `app`, returning the status and body.
async fn upload(app: axum::Router, filename: &str, data: &[u8]) -> (StatusCode, Bytes) {
    use tower::ServiceExt;

    let mut body = format!(
        "--img\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(data);
    body.extend_from_slice(b"\r\n--img--\r\n");
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/upload")
                .header("content-type", "multipart/form-data; boundary=img")
                .body(axum::body::Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (status, body)
}

/// An RGBA PNG of zeros, written row by row so the pixels are never held.
fn zero_png(side: u32) -> Vec<u8> {
    use std::io::{Read, Seek, Write};

    // The stream writer owns its output, so the PNG goes to a file first.
    let mut file = tempfile::tempfile().unwrap();
    let mut encoder = png::Encoder::new(file.try_clone().unwrap(), side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut stream = encoder
        .write_header()
        .unwrap()
        .into_stream_writer()
        .unwrap();
    let row = vec![0; side as usize * 4];
    for _ in 0..side {
        stream.write_all(&row).unwrap();
    }
    stream.finish().unwrap();
    let mut bytes = Vec::new();
    file.rewind().unwrap();
    file.read_to_end(&mut bytes).unwrap();
    bytes
}

#[tokio::test]
#[ignore = "reads this process's peak memory; run it alone"]
async fn cleaning_a_large_image_leaves_server_memory_flat() {
    const MIB: u64 = 1024 * 1024;
    let project = tempfile::TempDir::new().unwrap();
    let state = Arc::new(state_with(&project, CompilerService::standalone_raster_uploads()).await);
    let app = router(state);

    let written = Instant::now();
    // 11,585 squared RGBA pixels decode to just under 512 MiB.
    let png = zero_png(11_585);
    eprintln!("wrote a {} byte PNG in {:?}", png.len(), written.elapsed());
    assert!(png.len() < MAX_FILE_SIZE, "{}", png.len());

    let before = peak_memory_bytes();
    let upload_app = app.clone();
    let uploaded = tokio::spawn(async move {
        let answer = upload(upload_app, "big.png", &png).await;
        (answer, Instant::now())
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let ping = tower::ServiceExt::oneshot(
        app.clone(),
        axum::http::Request::builder()
            .uri("/ping")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await
    .unwrap();
    let pinged = Instant::now();
    assert_eq!(ping.status(), StatusCode::OK);
    let ((status, body), upload_done) = uploaded.await.unwrap();
    let after = peak_memory_bytes();
    let growth = after.saturating_sub(before);
    eprintln!("peak memory grew by {growth} bytes ({} MiB)", growth / MIB);
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert!(pinged < upload_done, "/ping answered after the upload");
    assert!(
        growth < 64 * MIB,
        "peak memory grew by {} MiB",
        growth / MIB
    );

    let (status, body) = upload(app, "bomb.png", &png_header(30_001, 30_001)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
}
