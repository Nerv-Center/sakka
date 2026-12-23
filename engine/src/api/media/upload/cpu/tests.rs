//! Deterministic scheduling, cancellation and validation regressions.

use super::*;
use crate::compiler_process::{
    ProcessLimits,
    tests::support::{CPU_LIMIT_WAIT, WORKER_FAILURE_WAIT, assert_child_gone, probe_path},
};
use axum::http::StatusCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

#[tokio::test(flavor = "current_thread")]
async fn cpu_work_leaves_the_async_worker_responsive() {
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.acquire_owned().await.unwrap();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let job = tokio::spawn(run(permit, move || {
        started.send(()).unwrap();
        wait.recv_timeout(sakka_db::test_support::HANG_LIMIT)
            .unwrap();
    }));
    ready.await.unwrap();
    // Only the async worker can release this CPU task. Inline execution would
    // leave it blocked until the blocking-side timeout makes this test fail.
    release.send(()).unwrap();
    drop(job.await.unwrap().unwrap());
}

#[tokio::test]
async fn cancelling_the_awaiter_keeps_running_cpu_work_admitted() {
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.clone().acquire_owned().await.unwrap();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let job = tokio::spawn(run(permit, move || {
        started.send(()).unwrap();
        wait.recv_timeout(sakka_db::test_support::HANG_LIMIT)
            .unwrap();
    }));
    ready.await.unwrap();
    job.abort();
    assert!(job.await.unwrap_err().is_cancelled());
    assert!(semaphore.clone().try_acquire_owned().is_err());
    release.send(()).unwrap();
    let _released = semaphore.acquire_owned().await.unwrap();
}

#[tokio::test]
async fn sanitized_bytes_and_digest_are_preserved() {
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.clone().acquire_owned().await.unwrap();
    // A one-pixel 24-bit BMP, including the padded four-byte pixel row.
    let mut polyglot = vec![0_u8; 58];
    polyglot[..2].copy_from_slice(b"BM");
    for (offset, value) in [(2, 58_u32), (10, 54), (14, 40), (18, 1), (22, 1), (34, 4)] {
        polyglot[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    polyglot[26..28].copy_from_slice(&1_u16.to_le_bytes());
    polyglot[28..30].copy_from_slice(&24_u16.to_le_bytes());
    polyglot.extend_from_slice(b"<script>untrusted()</script>");
    let (clean, digest, permit) = prepare(
        permit,
        polyglot.into(),
        "image.bmp".into(),
        CompilerService::standalone_svg(),
        CompilerService::standalone_raster_uploads(),
    )
    .await
    .unwrap();
    assert!(!clean.windows(8).any(|part| part == b"<script>"));
    let expected_digest = Sha256::digest(&clean)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(digest, expected_digest);
    assert_eq!(semaphore.available_permits(), 0);
    drop(permit);
    assert_eq!(semaphore.available_permits(), 1);
}

#[tokio::test]
async fn busy_upload_rejects_before_polling_the_file_payload() {
    use axum::{
        Extension, Router,
        body::Body,
        http::{Request, StatusCode},
        routing::post,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio_stream::StreamExt;
    use tower::ServiceExt;

    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(project.path(), pool).await);
    let _busy = take_upload_slots(&state);
    let app = Router::new()
        .route("/upload", post(crate::api::media::upload))
        .layer(Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "owner".into(),
            role: "admin".into(),
        }))
        .with_state(state.clone());
    let headers = Ok::<_, std::io::Error>(Bytes::from_static(
        b"--audit\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.pdf\"\r\nContent-Type: application/pdf\r\n\r\n",
    ));
    let polled = Arc::new(AtomicBool::new(false));
    let payload_polled = polled.clone();
    let payload = std::iter::once_with(move || {
        payload_polled.store(true, Ordering::SeqCst);
        Ok::<_, std::io::Error>(Bytes::from_static(b"%PDF-1.4 data\r\n--audit--\r\n"))
    });
    let stream = tokio_stream::iter([headers]).chain(tokio_stream::iter(payload));
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/upload")
                .header("content-type", "multipart/form-data; boundary=audit")
                .body(Body::from_stream(stream))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        !polled.load(Ordering::SeqCst),
        "busy upload buffered its payload before admission"
    );
    assert!(
        sakka_db::media::find(&state.pool, "test.pdf")
            .await
            .unwrap()
            .is_none()
    );
}

/// Every upload slot the global token's account can still take.
fn take_upload_slots(state: &crate::serve::AppState) -> Vec<impl Sized + use<>> {
    std::iter::from_fn(|| state.upload_slots.try_acquire(0)).collect()
}

/// Polls `request` until the server has received a file of it completely.
/// Asks the file itself for its size. On Windows a folder listing shows an
/// open file's old size.
async fn until_received(project: &std::path::Path, request: impl Future) {
    let received = || {
        std::fs::read_dir(project.join(".sakka-receiving"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|file| std::fs::metadata(file.path()).is_ok_and(|metadata| metadata.len() > 0))
    };
    let poll = async {
        while !received() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        _ = request => panic!("the upload must wait while CPU work is busy"),
        done = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, poll) => done.unwrap(),
    }
}

async fn multipart_batch() -> (
    tempfile::TempDir,
    Arc<crate::serve::AppState>,
    axum::Router,
    axum::http::Request<axum::body::Body>,
) {
    let project = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Upload test'\nbase_url = ''\n",
    )
    .unwrap();
    let mut state = crate::serve::test_app_state(project.path(), pool).await;
    state.conversion_semaphore = Arc::new(Semaphore::new(1));
    let state = Arc::new(state);
    let app = axum::Router::new()
        .route("/upload", axum::routing::post(crate::api::media::upload))
        .layer(axum::Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "owner".into(),
            role: "admin".into(),
        }))
        .with_state(state.clone());
    let body = "--batch\r\nContent-Disposition: form-data; name=\"file\"; filename=\"one.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 first\r\n--batch\r\nContent-Disposition: form-data; name=\"file\"; filename=\"two.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 second\r\n--batch--\r\n";
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/upload")
        .header("content-type", "multipart/form-data; boundary=batch")
        .body(axum::body::Body::from(body))
        .unwrap();
    (project, state, app, request)
}

#[tokio::test]
async fn admitted_batch_waits_for_cpu_capacity_and_reaches_eof() {
    use tower::ServiceExt;
    let (project, state, app, request) = multipart_batch().await;
    let cpu_busy = state
        .conversion_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let mut response = Box::pin(app.oneshot(request));
    until_received(project.path(), &mut response).await;
    assert_eq!(take_upload_slots(&state).len(), 3);
    drop(cpu_busy);
    let response = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, response)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    for name in ["one.pdf", "two.pdf"] {
        assert!(
            sakka_db::media::find(&state.pool, name)
                .await
                .unwrap()
                .is_some()
        );
    }
    assert_eq!(take_upload_slots(&state).len(), 4);
    assert_eq!(state.conversion_semaphore.available_permits(), 1);
}

#[tokio::test]
async fn cancelled_parser_releases_request_admission_while_waiting_for_cpu() {
    use tower::ServiceExt;
    let (project, state, app, request) = multipart_batch().await;
    let cpu_busy = state
        .conversion_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let mut response = Box::pin(app.oneshot(request));
    until_received(project.path(), &mut response).await;
    assert_eq!(take_upload_slots(&state).len(), 3);
    drop(response);
    assert_eq!(take_upload_slots(&state).len(), 4);
    assert!(
        sakka_db::media::find(&state.pool, "one.pdf")
            .await
            .unwrap()
            .is_none()
    );
    drop(cpu_busy);
    assert_eq!(state.conversion_semaphore.available_permits(), 1);
}

const STATIC_SVG: &[u8] =
    br#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="1" height="1" fill="red"/></svg>"#;
const ACTIVE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>x()</script></svg>"#;
const ACTIVE_CONTENT: &str = "SVG file 'x.svg' contains unsupported or active content";
const NOT_VALIDATED: &str = "SVG file 'x.svg' could not be validated";
const BUSY: &str = "SVG validation is busy. Try again.";
const UNAVAILABLE: &str = "SVG validation is unavailable.";
/// A one-pixel PNG the sanitizer can decode and encode again.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn fault_service(operation: &str, limits: ProcessLimits, timeout: Duration) -> CompilerService {
    CompilerService::fixture_limited(
        probe_path(),
        vec!["--fault-worker".into(), operation.into()],
        limits,
        timeout,
    )
}

async fn prepare_file(
    svg: &CompilerService,
    data: &'static [u8],
    filename: &str,
) -> Result<(Bytes, String), ApiError> {
    let permit = Arc::new(Semaphore::new(1)).acquire_owned().await.unwrap();
    prepare(
        permit,
        Bytes::from_static(data),
        filename.into(),
        svg.clone(),
        CompilerService::standalone_raster_uploads(),
    )
    .await
    .map(|(data, digest, _permit)| (data, digest))
}

fn assert_refused(result: Result<(Bytes, String), ApiError>, status: StatusCode, message: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.status(), status, "{error:?}");
    assert_eq!(error.1, message);
}

#[tokio::test]
async fn a_static_svg_is_prepared_with_its_hash() {
    let service = CompilerService::standalone_svg();
    let (data, digest) = prepare_file(&service, STATIC_SVG, "x.svg").await.unwrap();
    assert_eq!(&data[..], STATIC_SVG);
    let expected = Sha256::digest(STATIC_SVG)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(digest, expected);
    assert_child_gone(&service);
}

#[tokio::test]
async fn active_content_gets_the_existing_refusal() {
    let service = CompilerService::standalone_svg();
    let result = prepare_file(&service, ACTIVE_SVG, "x.svg").await;
    assert_refused(result, StatusCode::BAD_REQUEST, ACTIVE_CONTENT);
    assert_child_gone(&service);
}

#[tokio::test]
async fn a_failed_worker_means_could_not_be_validated() {
    for operation in [
        "crash",
        "panic",
        "truncated",
        "stdout-flood",
        "stderr-flood",
        "stack-overflow",
    ] {
        let service = fault_service(operation, ProcessLimits::SVG_VALIDATOR, WORKER_FAILURE_WAIT);
        let result = prepare_file(&service, STATIC_SVG, "x.svg").await;
        assert_refused(result, StatusCode::BAD_REQUEST, NOT_VALIDATED);
        assert_child_gone(&service);
        assert!(service.try_reserve().is_ok(), "{operation}");
    }
}

#[tokio::test]
async fn a_malformed_verdict_means_could_not_be_validated() {
    // The flood's first nine bytes are a complete frame with the wrong magic.
    let service = fault_service(
        "stdout-flood",
        ProcessLimits::SVG_VALIDATOR,
        WORKER_FAILURE_WAIT,
    );
    let verdict = service.validate_svg(STATIC_SVG, CancelSignal::default());
    assert!(
        matches!(verdict, Err(CompileError::InvalidInput(_))),
        "{verdict:?}"
    );
    let result = prepare_file(&service, STATIC_SVG, "x.svg").await;
    assert_refused(result, StatusCode::BAD_REQUEST, NOT_VALIDATED);
}

#[tokio::test]
async fn a_worker_over_its_cpu_limit_means_could_not_be_validated() {
    let service = fault_service(
        "spin",
        ProcessLimits {
            cpu_seconds: 1,
            ..ProcessLimits::SVG_VALIDATOR
        },
        CPU_LIMIT_WAIT,
    );
    let result = prepare_file(&service, STATIC_SVG, "x.svg").await;
    assert_refused(result, StatusCode::BAD_REQUEST, NOT_VALIDATED);
    assert_child_gone(&service);
}

#[tokio::test]
async fn a_slow_worker_means_busy() {
    let service = fault_service(
        "wait",
        ProcessLimits::SVG_VALIDATOR,
        Duration::from_millis(200),
    );
    let result = prepare_file(&service, STATIC_SVG, "x.svg").await;
    assert_refused(result, StatusCode::SERVICE_UNAVAILABLE, BUSY);
    assert_child_gone(&service);
}

#[tokio::test]
async fn a_full_pool_means_busy() {
    let service = CompilerService::standalone_svg();
    let _first = service.try_reserve().unwrap();
    let _second = service.try_reserve().unwrap();
    let result = prepare_file(&service, STATIC_SVG, "x.svg").await;
    assert_refused(result, StatusCode::SERVICE_UNAVAILABLE, BUSY);
    assert_eq!(service.last_pid(), 0);
}

#[tokio::test]
async fn a_stopped_pool_means_unavailable() {
    let service = CompilerService::standalone_svg();
    service.shutdown();
    let result = prepare_file(&service, STATIC_SVG, "x.svg").await;
    assert_refused(result, StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE);
    assert_eq!(service.last_pid(), 0);
}

#[tokio::test]
async fn an_upper_case_extension_goes_through_the_worker() {
    let service = CompilerService::standalone_svg();
    let result = prepare_file(&service, ACTIVE_SVG, "X.SVG").await;
    assert_refused(
        result,
        StatusCode::BAD_REQUEST,
        "SVG file 'X.SVG' contains unsupported or active content",
    );
    assert_child_gone(&service);
}

#[tokio::test]
async fn other_files_start_no_worker() {
    let service = CompilerService::standalone_svg();
    prepare_file(&service, PNG, "x.png").await.unwrap();
    assert_eq!(service.last_pid(), 0);
}

#[test]
fn the_frame_limit_matches_the_upload_limit() {
    assert_eq!(
        crate::compiler_process::MAX_SVG_BYTES,
        crate::api::media::MAX_FILE_SIZE
    );
}

#[test]
fn every_worker_error_has_its_response() {
    let reason = || String::from("reason");
    let bad_request = StatusCode::BAD_REQUEST;
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    for (error, status, message) in [
        (CompileError::ResourceLimit, bad_request, NOT_VALIDATED),
        (CompileError::OutputLimit, bad_request, NOT_VALIDATED),
        (
            CompileError::WorkerFailed(reason()),
            bad_request,
            NOT_VALIDATED,
        ),
        (CompileError::Protocol(reason()), bad_request, NOT_VALIDATED),
        (
            CompileError::InvalidInput(reason()),
            bad_request,
            NOT_VALIDATED,
        ),
        (CompileError::InputLimit, bad_request, NOT_VALIDATED),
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
        let refusal = svg_refusal("x.svg", 10, error);
        assert_eq!(refusal.status(), status, "{refusal:?}");
        assert_eq!(refusal.1, message);
    }
}

/// Uploads a static `x.svg` through the route, returning the status and body.
async fn upload_svg(
    project: &tempfile::TempDir,
    validator: CompilerService,
) -> (Arc<crate::serve::AppState>, StatusCode, Bytes) {
    use tower::ServiceExt;

    std::fs::write(
        project.path().join("sakka.toml"),
        "title = 'Upload test'\nbase_url = ''\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let mut state = crate::serve::test_app_state(project.path(), pool).await;
    state.svg_validator = validator;
    let state = Arc::new(state);
    let app = axum::Router::new()
        .route("/upload", axum::routing::post(crate::api::media::upload))
        .layer(axum::Extension(crate::api::auth::AuthUser {
            id: 0,
            username: "owner".into(),
            role: "admin".into(),
        }))
        .with_state(state.clone());
    let mut body = b"--svg\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.svg\"\r\nContent-Type: image/svg+xml\r\n\r\n".to_vec();
    body.extend_from_slice(STATIC_SVG);
    body.extend_from_slice(b"\r\n--svg--\r\n");
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/upload")
                .header("content-type", "multipart/form-data; boundary=svg")
                .body(axum::body::Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (state, status, body)
}

#[tokio::test]
async fn an_upload_with_a_failed_validator_stores_nothing() {
    let project = tempfile::TempDir::new().unwrap();
    let validator = fault_service("crash", ProcessLimits::SVG_VALIDATOR, WORKER_FAILURE_WAIT);
    let (state, status, body) = upload_svg(&project, validator).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["error"], NOT_VALIDATED);
    assert!(
        sakka_db::media::find(&state.pool, "x.svg")
            .await
            .unwrap()
            .is_none()
    );
    assert!(!project.path().join("media").join("x.svg").exists());
}

#[tokio::test]
async fn an_upload_with_a_working_validator_is_stored() {
    let project = tempfile::TempDir::new().unwrap();
    let (state, status, _body) = upload_svg(&project, CompilerService::standalone_svg()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        sakka_db::media::find(&state.pool, "x.svg")
            .await
            .unwrap()
            .is_some()
    );
    assert!(project.path().join("media").join("x.svg").exists());
}
