//! Raster uploads and social cards through real worker processes.

#[cfg(feature = "serve")]
use crate::compiler_process::raster::WebpOutcome;
use crate::compiler_process::{
    CompileError, MAX_RASTER_INPUT_BYTES, MAX_STORED_IMAGE_BYTES, ProcessLimits,
    raster::{CardOutcome, CardRequest, CardText, CleanOutcome},
    supervisor::{CancelSignal, CompilerService},
    tests::support::{
        CPU_LIMIT_WAIT, LONG_PERMIT_WAIT, WORKER_FAILURE_WAIT, answer_from_full_pool,
        assert_child_gone, join_within, probe_path, test_png,
    },
};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn fault_service(operation: &str, limits: ProcessLimits, timeout: Duration) -> CompilerService {
    CompilerService::fixture_limited(
        probe_path(),
        vec!["--fault-worker".into(), operation.into()],
        limits,
        timeout,
    )
}

fn clean(service: &CompilerService, data: Vec<u8>) -> Result<CleanOutcome, CompileError> {
    service.clean_image(data, "x.png", CancelSignal::default())
}

fn card_request(cover: Option<Vec<u8>>) -> CardRequest {
    CardRequest {
        text: CardText {
            site_card: false,
            site_title: "Hanami Weekly".into(),
            title: "Cherry blossoms under the night sky".into(),
            summary: "A walk along the river.".into(),
            space_name: "Travel".into(),
            category_name: "Notes".into(),
            date: "2026-12-04".into(),
            tags: vec!["spring".into()],
            bg: "#101418".into(),
            fg: "#f4f4f4".into(),
            accent: "#d9467a".into(),
            cover_focal: None,
        },
        icon: None,
        cover: cover.map(Arc::new),
    }
}

// Workers clean images and make WebP variants only with the serve feature,
// in the sakka binary and in the compiler_probe example alike, so the next
// three tests need it.
#[cfg(feature = "serve")]
#[test]
fn a_png_is_cleaned_by_a_worker_that_then_exits() {
    let service = CompilerService::standalone_raster_uploads();
    let result = clean(&service, test_png(64, 48));
    assert!(matches!(result, Ok(CleanOutcome::Cleaned(_))), "{result:?}");
    assert_child_gone(&service);
    assert_ne!(service.last_pid(), 0);
}

#[cfg(feature = "serve")]
#[test]
fn a_webp_variant_comes_from_a_worker() {
    let service = CompilerService::standalone_raster_uploads();
    let result = service.webp_variant(test_png(256, 256), 80.0, CancelSignal::default());
    let Ok(WebpOutcome::Variant(webp)) = result else {
        panic!("no WebP variant: {result:?}");
    };
    assert_eq!(&webp[..4], b"RIFF");
    assert_eq!(&webp[8..12], b"WEBP");
    assert_child_gone(&service);
    assert_ne!(service.last_pid(), 0);
}

#[cfg(feature = "serve")]
#[test]
fn a_webp_refusal_from_the_worker_carries_its_reason() {
    let service = CompilerService::standalone_raster_uploads();
    let result = service.webp_variant(test_png(30_001, 1), 80.0, CancelSignal::default());
    assert!(
        matches!(&result, Ok(WebpOutcome::Refused(reason))
            if reason.starts_with("Failed to decode image for WebP conversion: ")),
        "{result:?}"
    );
    assert_child_gone(&service);
    assert_ne!(service.last_pid(), 0);
}

#[test]
fn a_card_comes_from_a_worker() {
    let service = CompilerService::standalone_cards();
    let result = service.render_card(card_request(None), CancelSignal::default());
    assert!(
        matches!(&result, Ok(CardOutcome::Drawn { png, .. }) if png.starts_with(b"\x89PNG")),
        "{result:?}"
    );
    assert_child_gone(&service);
    assert_ne!(service.last_pid(), 0);
}

#[test]
fn an_input_over_the_limit_starts_no_worker() {
    let uploads = CompilerService::standalone_raster_uploads();
    let result = clean(&uploads, vec![0; MAX_RASTER_INPUT_BYTES + 1]);
    assert!(
        matches!(result, Err(CompileError::InputLimit)),
        "{result:?}"
    );
    let result = uploads.webp_variant(
        vec![0; MAX_RASTER_INPUT_BYTES + 1],
        80.0,
        CancelSignal::default(),
    );
    assert!(
        matches!(result, Err(CompileError::InputLimit)),
        "{result:?}"
    );
    assert_eq!(uploads.last_pid(), 0);

    let cards = CompilerService::standalone_cards();
    // 513 MiB held for this test; the request is refused before any copy.
    let cover = vec![0; MAX_STORED_IMAGE_BYTES + 1];
    let result = cards.render_card(card_request(Some(cover)), CancelSignal::default());
    assert!(
        matches!(result, Err(CompileError::InputLimit)),
        "{result:?}"
    );
    assert_eq!(cards.last_pid(), 0);
}

#[test]
fn a_crashing_raster_worker_fails_the_request() {
    let service = fault_service("crash", ProcessLimits::RASTER, WORKER_FAILURE_WAIT);
    let result = clean(&service, test_png(64, 48));
    // A worker that dies before it answers is reported as the first pipe
    // error, or as a failed worker when every pipe closed cleanly.
    assert!(
        matches!(
            result,
            Err(CompileError::WorkerFailed(_) | CompileError::Protocol(_))
        ),
        "{result:?}"
    );
    assert_child_gone(&service);
}

#[test]
fn a_panicking_raster_worker_fails_the_request() {
    let service = fault_service("panic", ProcessLimits::RASTER, WORKER_FAILURE_WAIT);
    let result = clean(&service, test_png(64, 48));
    // A worker that dies before it answers is reported as the first pipe
    // error, or as a failed worker when every pipe closed cleanly.
    assert!(
        matches!(
            result,
            Err(CompileError::WorkerFailed(_) | CompileError::Protocol(_))
        ),
        "{result:?}"
    );
    assert_child_gone(&service);
}

#[test]
fn a_webp_variant_that_is_not_a_webp_file_is_not_returned() {
    let service = fault_service("webp-not-webp", ProcessLimits::RASTER, WORKER_FAILURE_WAIT);
    let result = service.webp_variant(test_png(64, 48), 80.0, CancelSignal::default());
    assert!(
        matches!(result, Err(CompileError::Protocol(_))),
        "{result:?}"
    );
    assert_ne!(service.last_pid(), 0);
}

#[test]
fn a_card_that_is_not_a_social_card_png_is_not_returned() {
    let service = fault_service("card-not-png", ProcessLimits::RASTER, WORKER_FAILURE_WAIT);
    let result = service.render_card(card_request(None), CancelSignal::default());
    assert!(
        matches!(result, Err(CompileError::Protocol(_))),
        "{result:?}"
    );
    assert_ne!(service.last_pid(), 0);
}

#[test]
fn a_spinning_raster_worker_is_stopped() {
    let service = fault_service(
        "spin",
        ProcessLimits {
            cpu_seconds: 1,
            ..ProcessLimits::RASTER
        },
        CPU_LIMIT_WAIT,
    );
    let result = clean(&service, test_png(64, 48));
    assert!(
        matches!(result, Err(CompileError::ResourceLimit)),
        "{result:?}"
    );
    assert_child_gone(&service);
}

#[test]
fn a_worker_writing_garbage_gives_an_error_without_hanging() {
    let timeout = WORKER_FAILURE_WAIT;
    let service = fault_service("stdout-flood", ProcessLimits::RASTER, timeout);
    let start = Instant::now();
    let result = clean(&service, test_png(64, 48));
    assert!(result.is_err(), "{result:?}");
    assert!(!matches!(result, Err(CompileError::Deadline)), "{result:?}");
    assert!(start.elapsed() < timeout, "{result:?}");
    assert_child_gone(&service);
}

#[test]
fn a_full_upload_pool_answers_busy_without_waiting() {
    let service = CompilerService::standalone_raster_uploads();
    let permits: Vec<_> = (0..crate::compiler_process::RASTER_UPLOAD_PERMITS)
        .map(|_| service.try_reserve().unwrap())
        .collect();
    let png = test_png(64, 48);
    let caller = service.clone();
    let result = answer_from_full_pool(permits, move || clean(&caller, png));
    assert!(matches!(result, Err(CompileError::Busy)), "{result:?}");
    assert_eq!(service.launches(), 0);
}

#[test]
fn a_card_waits_for_a_free_permit_past_a_worker_time_limit() {
    let service = CompilerService::standalone_cards();
    let permits: Vec<_> = (0..crate::compiler_process::CARD_PERMITS)
        .map(|_| service.try_reserve().unwrap())
        .collect();
    let caller = service.clone();
    let card =
        std::thread::spawn(move || caller.render_card(card_request(None), CancelSignal::default()));
    std::thread::sleep(LONG_PERMIT_WAIT);
    assert_eq!(service.launches(), 0);
    drop(permits);
    let result = join_within(card, "the card never got a permit");
    assert!(
        matches!(result, Ok(CardOutcome::Drawn { .. })),
        "{result:?}"
    );
    assert_child_gone(&service);
}

#[test]
fn a_stopped_raster_pool_refuses() {
    let uploads = CompilerService::standalone_raster_uploads();
    uploads.shutdown();
    let result = clean(&uploads, test_png(64, 48));
    assert!(matches!(result, Err(CompileError::Cancelled)), "{result:?}");
    let result = uploads.webp_variant(test_png(64, 48), 80.0, CancelSignal::default());
    assert!(matches!(result, Err(CompileError::Cancelled)), "{result:?}");
    assert_eq!(uploads.last_pid(), 0);

    let cards = CompilerService::standalone_cards();
    cards.shutdown();
    let result = cards.render_card(card_request(None), CancelSignal::default());
    assert!(matches!(result, Err(CompileError::Cancelled)), "{result:?}");
    assert_eq!(cards.last_pid(), 0);
}
