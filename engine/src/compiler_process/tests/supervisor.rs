use super::*;
use crate::compiler_process::tests::support::{
    LONG_PERMIT_WAIT, WORKER_FAILURE_WAIT, assert_child_gone, join_within, probe_path,
};
use std::time::Instant;

fn request() -> CompileRequest {
    CompileRequest {
        data: vec![],
        body: "= Recovered".into(),
        modules: vec![],
        spoiler_labels_json: "{}".into(),
        media_base: "/media".into(),
    }
}

#[test]
fn cancellation_and_shutdown_reap_before_capacity_is_reused() {
    for shutdown in [false, true] {
        let service = fault_service("wait", Duration::from_secs(5));
        let permit = service.try_reserve().unwrap();
        let cancel = CancelSignal::default();
        let running = service.clone();
        let signal = cancel.clone();
        let job = std::thread::spawn(move || running.compile_reserved(permit, request(), signal));
        let deadline = Instant::now() + Duration::from_secs(4);
        while service.0.last_pid.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(service.try_reserve(), Err(CompileError::Busy)));
        if shutdown {
            service.shutdown();
        } else {
            cancel.cancel();
        }
        assert!(matches!(job.join().unwrap(), Err(CompileError::Cancelled)));
        assert_child_gone(&service);
        if !shutdown {
            assert!(service.try_reserve().is_ok());
        }
    }
}

#[test]
fn cancellation_before_launch_creates_no_worker() {
    let service = fault_service("wait", Duration::from_secs(5));
    let cancel = CancelSignal::default();
    cancel.cancel();
    assert!(matches!(
        service.compile_reserved(service.try_reserve().unwrap(), request(), cancel),
        Err(CompileError::Cancelled)
    ));
    assert_eq!(service.0.last_pid.load(Ordering::Acquire), 0);
    assert!(service.try_reserve().is_ok());
}

#[test]
fn malformed_crashing_and_flooding_workers_are_reaped() {
    for operation in [
        "crash",
        "panic",
        "stdout-flood",
        "stderr-flood",
        "truncated",
    ] {
        let service = fault_service(operation, WORKER_FAILURE_WAIT);
        let result = service.compile_reserved(
            service.try_reserve().unwrap(),
            request(),
            CancelSignal::default(),
        );
        // The worker's own failure ended the request, not the deadline.
        assert!(
            matches!(&result, Err(error) if !matches!(error, CompileError::Deadline)),
            "{operation}: {result:?}"
        );
        assert_child_gone(&service);
        assert!(service.try_reserve().is_ok());
    }
}

#[test]
fn one_hundred_failure_recovery_cycles_leave_no_workers_or_handle_growth() {
    let cold = crate::compiler_process::tests::support::handle_count();
    let valid = CompilerService::fixture(
        probe_path(),
        vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
        Duration::from_secs(30),
    );
    // Windows initializes process-wide runtime handles on the first launch.
    // Record that cost, then measure repeated failures against a warm baseline.
    assert!(
        valid
            .compile_reserved(
                valid.try_reserve().unwrap(),
                request(),
                CancelSignal::default()
            )
            .is_ok()
    );
    assert_child_gone(&valid);
    let baseline = crate::compiler_process::tests::support::handle_count();
    eprintln!("cold handles {cold}; initialized baseline {baseline}");
    for index in 0..100 {
        let failed = fault_service(
            ["crash", "truncated", "stdout-flood", "stderr-flood"][index % 4],
            WORKER_FAILURE_WAIT,
        );
        assert!(
            failed
                .compile_reserved(
                    failed.try_reserve().unwrap(),
                    request(),
                    CancelSignal::default()
                )
                .is_err()
        );
        assert_child_gone(&failed);
        assert!(
            valid
                .compile_reserved(
                    valid.try_reserve().unwrap(),
                    request(),
                    CancelSignal::default()
                )
                .unwrap()
                .contains("Recovered")
        );
        assert_child_gone(&valid);
        if matches!(index, 0 | 1 | 9 | 49 | 99) {
            eprintln!(
                "cycle {}: {} handles (baseline {baseline})",
                index + 1,
                crate::compiler_process::tests::support::handle_count()
            );
        }
    }
    let after = crate::compiler_process::tests::support::handle_count();
    assert!(
        after <= baseline + 2,
        "handle growth: {baseline} -> {after}"
    );
}

fn fault_service(operation: &str, timeout: Duration) -> CompilerService {
    CompilerService::fixture(
        probe_path(),
        vec!["--fault-worker".into(), operation.into()],
        timeout,
    )
}

#[test]
fn supervisor_keeps_capacity_until_the_owner_drops_it() {
    let service = fault_service("wait", Duration::from_secs(2));
    let permit = service.try_reserve().unwrap();
    assert!(matches!(service.try_reserve(), Err(CompileError::Busy)));
    drop(permit);
    assert!(service.try_reserve().is_ok());
}

#[test]
fn supervisor_deadline_reaps_a_worker_that_never_reads_input() {
    let service = fault_service("wait", Duration::from_millis(500));
    let mut source = request();
    source.body = "x".repeat(crate::compiler_process::MAX_DOCUMENT_BYTES);
    let start = Instant::now();
    assert!(matches!(
        service.compile_reserved(
            service.try_reserve().unwrap(),
            source,
            CancelSignal::default()
        ),
        Err(CompileError::Deadline)
    ));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(service.try_reserve().is_ok());
}

#[test]
fn supervisor_returns_real_compilation_and_sanitizes_worker_html() {
    let service = CompilerService::fixture(
        probe_path(),
        vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
        Duration::from_secs(30),
    );
    let result = service
        .compile_reserved(
            service.try_reserve().unwrap(),
            request(),
            CancelSignal::default(),
        )
        .unwrap();
    assert!(result.contains("Recovered"));
    let service = fault_service("unsafe-html", WORKER_FAILURE_WAIT);
    let result = service
        .compile_reserved(
            service.try_reserve().unwrap(),
            request(),
            CancelSignal::default(),
        )
        .unwrap();
    assert!(!result.contains("script"));
    assert!(!result.contains("onerror"));
    assert!(result.contains("Safe"));
}

#[test]
fn sanitized_output_must_still_fit_the_html_limit() {
    let service = fault_service("expanding-html", Duration::from_secs(30));
    let result = service.compile_reserved(
        service.try_reserve().unwrap(),
        request(),
        CancelSignal::default(),
    );
    assert!(
        matches!(result, Err(CompileError::OutputLimit)),
        "Output length after sanitizing: {:?}",
        result.as_ref().map(String::len)
    );
    assert_child_gone(&service);
    assert!(service.try_reserve().is_ok());
}

#[test]
fn isolated_compiler_consumes_only_its_captured_csv_snapshot() {
    let path = "/sakka-data/11111111-2222-4333-8444-555555555555.csv";
    let service = CompilerService::fixture(
        probe_path(),
        vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
        Duration::from_secs(30),
    );
    let mut input = request();
    input.body = format!(
        "#table(columns: 3, ..if csv(\"{path}\").len() > 0 {{ (table.header(..csv(\"{path}\").first()), ..csv(\"{path}\").slice(1).flatten()) }} else {{ () }})"
    );
    input
        .data
        .push(sakka_content::compiler::virtual_inputs::VirtualDataFile {
            path: path.into(),
            bytes: "Name,Value,City\n0012,=SUM(A1),桜\n".as_bytes().to_vec(),
        });
    let html = service
        .compile_reserved(
            service.try_reserve().unwrap(),
            input.clone(),
            CancelSignal::default(),
        )
        .unwrap();
    for value in [
        "<th>Name</th>",
        "<td>0012</td>",
        "<td>=SUM(A1)</td>",
        "<td>桜</td>",
    ] {
        assert!(html.contains(value), "{html}");
    }
    assert_child_gone(&service);
    input.data[0].bytes.clear();
    assert_eq!(
        service
            .compile_reserved(
                service.try_reserve().unwrap(),
                input.clone(),
                CancelSignal::default()
            )
            .unwrap(),
        "<table></table>"
    );
    assert_child_gone(&service);
    input.data.clear();
    assert!(matches!(
        service.compile_reserved(
            service.try_reserve().unwrap(),
            input,
            CancelSignal::default()
        ),
        Err(CompileError::Source(_))
    ));
    assert_child_gone(&service);
}

/// A waiter on a full card pool, started on its own thread, with its result
/// and the time it took.
fn wait_on_full_pool(
    service: &CompilerService,
    cancel: &CancelSignal,
) -> std::thread::JoinHandle<(Result<(), CompileError>, Duration)> {
    let waiting = service.clone();
    let cancel = cancel.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        let result = waiting.reserve_waiting(&cancel).map(drop);
        (result, start.elapsed())
    })
}

#[test]
fn a_build_compile_waits_for_a_free_permit_past_a_worker_time_limit() {
    let service = CompilerService::standalone();
    let permits: Vec<_> = (0..service.0.capacity)
        .map(|_| service.try_reserve().unwrap())
        .collect();
    let caller = service.clone();
    let compile = std::thread::spawn(move || caller.compile(request(), CancelSignal::default()));
    std::thread::sleep(LONG_PERMIT_WAIT);
    assert_eq!(service.launches(), 0);
    drop(permits);
    let result = join_within(compile, "the compile never got a permit");
    assert!(
        result.as_ref().is_ok_and(|html| html.contains("Recovered")),
        "{result:?}"
    );
    assert_child_gone(&service);
}

#[test]
fn a_permit_wait_ends_on_shutdown_and_cancel() {
    for end in ["shutdown", "cancel"] {
        let service = CompilerService::standalone_cards();
        let permits: Vec<_> = (0..crate::compiler_process::CARD_PERMITS)
            .map(|_| service.try_reserve().unwrap())
            .collect();
        let cancel = CancelSignal::default();
        let waiter = wait_on_full_pool(&service, &cancel);
        std::thread::sleep(Duration::from_millis(100));
        if end == "shutdown" {
            service.shutdown();
        } else {
            cancel.cancel();
        }
        let (result, waited) = join_within(waiter, &format!("{end}: the wait did not end"));
        assert!(
            matches!(result, Err(CompileError::Cancelled)),
            "{end}: {result:?}"
        );
        assert!(waited < Duration::from_secs(5), "{end}: waited {waited:?}");
        drop(permits);
    }
}
