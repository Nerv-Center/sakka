use super::*;
use crate::compiler_process::tests::support::{
    LONG_PERMIT_WAIT, PERMIT_WAITER_WAIT, WORKER_FAILURE_WAIT, assert_child_gone, join_within,
    probe_path,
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
        let permits = fill(&service);
        let cancel = CancelSignal::default();
        let waiter = queue_waiter(&service, &cancel, 1);
        let ended = Instant::now();
        if end == "shutdown" {
            service.shutdown();
        } else {
            cancel.cancel();
        }
        let result = join_within(waiter, &format!("{end}: the wait did not end"));
        let waited = ended.elapsed();
        assert!(
            matches!(result, Err(CompileError::Cancelled)),
            "{end}: {:?}",
            result.err()
        );
        assert!(waited < Duration::from_secs(5), "{end}: waited {waited:?}");
        assert_eq!(queued(&service), 0, "{end}");
        drop(permits);
        assert_eq!(active(&service), 0, "{end}");
    }
}

/// Every permit of `service`.
fn fill(service: &CompilerService) -> Vec<CompilePermit> {
    (0..service.0.capacity)
        .map(|_| service.try_reserve().unwrap())
        .collect()
}

fn queued(service: &CompilerService) -> usize {
    service.0.lock_admission().waiting.len()
}

/// The permits of `service` in use.
fn active(service: &CompilerService) -> usize {
    service.0.lock_admission().active
}

/// Starts a waiter on its own thread and returns once `position` callers,
/// it included, wait for a permit; panics if that takes longer than
/// [`PERMIT_WAITER_WAIT`].
fn queue_waiter(
    service: &CompilerService,
    cancel: &CancelSignal,
    position: usize,
) -> std::thread::JoinHandle<Result<CompilePermit, CompileError>> {
    let waiting = service.clone();
    let signal = cancel.clone();
    let waiter = std::thread::spawn(move || waiting.reserve_waiting(&signal));
    let deadline = Instant::now() + PERMIT_WAITER_WAIT;
    while queued(service) < position {
        assert!(Instant::now() < deadline, "waiter {position} never queued");
        std::thread::sleep(Duration::from_millis(1));
    }
    waiter
}

/// Sets its flag when dropped, so threads that watch the flag stop even when
/// the test panics.
struct StopOnDrop(Arc<AtomicBool>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Threads that keep calling `try_reserve` while a waiter is queued.
const ASKING_THREADS: usize = 4;
/// Permit releases a queued waiter must win in a row.
const RELEASE_ROUNDS: usize = 20;

#[test]
fn a_queued_waiter_gets_a_freed_permit_while_others_keep_asking() {
    let service = CompilerService::standalone_cards();
    let mut permits = fill(&service);
    let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
    let taken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let asking: Vec<_> = (0..ASKING_THREADS)
        .map(|_| {
            let (service, stop, taken) = (service.clone(), stop.0.clone(), taken.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    // Counted before the permit goes back, so the waiter
                    // that gets it next is joined after the count.
                    if let Ok(permit) = service.try_reserve() {
                        taken.fetch_add(1, Ordering::AcqRel);
                        drop(permit);
                    } else {
                        // Leaves the core to other tests' threads.
                        std::thread::yield_now();
                    }
                }
            })
        })
        .collect();
    let mut passed_over = 0;
    for _ in 0..RELEASE_ROUNDS {
        let waiter = queue_waiter(&service, &CancelSignal::default(), 1);
        let before = taken.load(Ordering::Acquire);
        drop(permits.pop());
        let permit = join_within(waiter, "the waiter never got a permit");
        if taken.load(Ordering::Acquire) != before {
            passed_over += 1;
        }
        permits.push(permit.unwrap());
    }
    drop(stop);
    for thread in asking {
        thread.join().unwrap();
    }
    assert_eq!(
        passed_over, 0,
        "try_reserve took a permit freed for the waiter in {passed_over} of {RELEASE_ROUNDS} rounds"
    );
}

/// Releases in which the oldest of two waiters must be served first.
const ORDER_ROUNDS: usize = 10;

#[test]
fn a_freed_permit_goes_to_the_oldest_waiter() {
    let service = CompilerService::standalone_cards();
    let mut permits = fill(&service);
    let cancel = CancelSignal::default();
    for round in 0..ORDER_ROUNDS {
        let first = queue_waiter(&service, &cancel, 1);
        let second = queue_waiter(&service, &cancel, 2);
        drop(permits.pop());
        let deadline = Instant::now() + PERMIT_WAITER_WAIT;
        while !first.is_finished() && !second.is_finished() {
            assert!(
                Instant::now() < deadline,
                "round {round}: no waiter was served"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            !second.is_finished(),
            "round {round}: the second waiter was served first"
        );
        let first = join_within(first, "the oldest waiter was not served").unwrap();
        assert_eq!(queued(&service), 1, "round {round}");
        drop(first);
        let second = join_within(second, "the second waiter was not served").unwrap();
        assert_eq!(queued(&service), 0, "round {round}");
        permits.push(second);
    }
}

#[test]
fn a_cancelled_waiter_does_not_block_the_one_behind_it() {
    let service = CompilerService::standalone_cards();
    let mut permits = fill(&service);
    let cancel = CancelSignal::default();
    let cancelled = queue_waiter(&service, &cancel, 1);
    let next = queue_waiter(&service, &CancelSignal::default(), 2);
    cancel.cancel();
    let result = join_within(cancelled, "the cancelled waiter kept waiting");
    assert!(
        matches!(result, Err(CompileError::Cancelled)),
        "{:?}",
        result.err()
    );
    drop(permits.pop());
    let permit = join_within(next, "the waiter behind a cancelled one was not served").unwrap();
    assert_eq!(queued(&service), 0);
    drop((permit, permits));
    assert_eq!(active(&service), 0);
}

#[test]
fn a_permit_freed_as_the_oldest_waiter_cancels_goes_to_the_next() {
    let service = CompilerService::standalone_cards();
    let mut permits = fill(&service);
    let cancel = CancelSignal::default();
    let cancelled = queue_waiter(&service, &cancel, 1);
    let next = queue_waiter(&service, &CancelSignal::default(), 2);
    cancel.cancel();
    drop(permits.pop());
    let result = join_within(cancelled, "the cancelled waiter kept waiting");
    assert!(
        matches!(result, Err(CompileError::Cancelled)),
        "{:?}",
        result.err()
    );
    let permit = join_within(next, "the next waiter was not served").unwrap();
    assert_eq!(queued(&service), 0);
    assert_eq!(active(&service), service.0.capacity);
    drop((permit, permits));
    assert_eq!(active(&service), 0);
}

#[test]
fn a_waiter_that_panics_while_queued_leaves_the_queue() {
    let service = CompilerService::standalone_cards();
    let permits = fill(&service);
    let shared = service.0.clone();
    let waiter = std::thread::spawn(move || {
        let _queued = QueuedTicket::join(&shared, &mut shared.lock_admission());
        panic!("a queued waiter panicked");
    });
    assert!(waiter.join().is_err());
    assert_eq!(queued(&service), 0);
    drop(permits);
    assert!(service.try_reserve().is_ok());
}
