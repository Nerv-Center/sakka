//! SVG validation through real worker processes.

use crate::compiler_process::{
    CompileError, MAX_SVG_BYTES, ProcessLimits,
    supervisor::{CancelSignal, CompilerService},
    tests::support::{assert_child_gone, probe_path},
};
use std::time::{Duration, Instant};

const STATIC_SVG: &str =
    r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="1" height="1" fill="red"/></svg>"#;
const ACTIVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg"><script>x()</script></svg>"#;

fn fault_service(operation: &str, limits: ProcessLimits, timeout: Duration) -> CompilerService {
    CompilerService::fixture_limited(
        probe_path(),
        vec!["--fault-worker".into(), operation.into()],
        limits,
        timeout,
    )
}

fn validate(service: &CompilerService, data: &'static str) -> Result<bool, CompileError> {
    service.validate_svg(data, CancelSignal::default())
}

#[test]
fn a_static_svg_is_accepted_and_active_content_is_refused() {
    let service = CompilerService::standalone_svg();
    assert!(validate(&service, STATIC_SVG).unwrap());
    assert_child_gone(&service);
    assert!(!validate(&service, ACTIVE_SVG).unwrap());
    assert_child_gone(&service);
}

#[test]
fn an_empty_file_is_refused() {
    let service = CompilerService::standalone_svg();
    assert!(!validate(&service, "").unwrap());
    assert_child_gone(&service);
}

#[test]
fn a_document_past_the_depth_limit_is_refused_or_fails() {
    let service = CompilerService::standalone_svg();
    // The root and MAX_ELEMENT_DEPTH groups: one element past the limit.
    let groups = sakka_content::svg::MAX_ELEMENT_DEPTH;
    let document = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#,
        "<g>".repeat(groups),
        "</g>".repeat(groups)
    );
    let result = service.validate_svg(document, CancelSignal::default());
    assert!(matches!(result, Ok(false)), "{result:?}");
    assert_child_gone(&service);
    let document = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#,
        "<g>".repeat(3_000),
        "</g>".repeat(3_000)
    );
    let result = service.validate_svg(document, CancelSignal::default());
    eprintln!("3,000 levels: {result:?}");
    assert!(
        matches!(
            result,
            Ok(false) | Err(CompileError::WorkerFailed(_) | CompileError::Protocol(_))
        ),
        "{result:?}"
    );
    assert_child_gone(&service);
    assert!(validate(&service, STATIC_SVG).unwrap());
}

#[test]
fn a_file_over_the_size_limit_is_refused_without_a_worker() {
    let service = fault_service("wait", ProcessLimits::SVG_VALIDATOR, Duration::from_secs(5));
    assert!(matches!(
        service.validate_svg(vec![0; MAX_SVG_BYTES + 1], CancelSignal::default()),
        Err(CompileError::InputLimit)
    ));
    assert_eq!(service.last_pid(), 0);
}

#[test]
fn a_worker_that_fails_gives_an_error_and_leaves_nothing_running() {
    for operation in [
        "crash",
        "panic",
        "truncated",
        "stdout-flood",
        "stderr-flood",
        "stack-overflow",
    ] {
        let service = fault_service(
            operation,
            ProcessLimits::SVG_VALIDATOR,
            Duration::from_secs(5),
        );
        let start = Instant::now();
        let result = validate(&service, STATIC_SVG);
        assert!(result.is_err(), "{operation}: {result:?}");
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{operation}: {result:?}"
        );
        assert_child_gone(&service);
        assert!(service.try_reserve().is_ok(), "{operation}");
    }
}

#[test]
fn a_worker_over_its_cpu_limit_is_stopped() {
    let service = fault_service(
        "spin",
        ProcessLimits {
            cpu_seconds: 1,
            ..ProcessLimits::SVG_VALIDATOR
        },
        Duration::from_secs(30),
    );
    let start = Instant::now();
    let result = validate(&service, STATIC_SVG);
    assert!(
        matches!(result, Err(CompileError::ResourceLimit)),
        "{result:?}"
    );
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_child_gone(&service);
}

#[test]
fn a_worker_past_the_wall_limit_is_stopped() {
    let service = fault_service(
        "wait",
        ProcessLimits::SVG_VALIDATOR,
        Duration::from_millis(200),
    );
    let result = validate(&service, STATIC_SVG);
    assert!(matches!(result, Err(CompileError::Deadline)), "{result:?}");
    assert_child_gone(&service);
    assert!(service.try_reserve().is_ok());
}

#[test]
fn a_full_pool_answers_busy_at_once() {
    let service = fault_service("wait", ProcessLimits::SVG_VALIDATOR, Duration::from_secs(5));
    let permit = service.try_reserve().unwrap();
    let start = Instant::now();
    let result = validate(&service, STATIC_SVG);
    assert!(matches!(result, Err(CompileError::Busy)), "{result:?}");
    assert!(start.elapsed() < Duration::from_millis(100));
    assert_eq!(service.last_pid(), 0);
    drop(permit);
}

#[test]
fn a_stopped_pool_refuses() {
    let service = fault_service("wait", ProcessLimits::SVG_VALIDATOR, Duration::from_secs(5));
    service.shutdown();
    let result = validate(&service, STATIC_SVG);
    assert!(matches!(result, Err(CompileError::Cancelled)), "{result:?}");
    assert_eq!(service.last_pid(), 0);
}
