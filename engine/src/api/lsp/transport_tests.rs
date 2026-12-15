//! Real process regressions for transport backpressure and worker cleanup.
use super::*;
use crate::compiler_process::tests::support::{probe_path, process_exists};

#[tokio::test]
async fn queues_bound_both_messages_and_bytes_and_release_cancelled_reservations() {
    let (sender, mut receiver) = mpsc::channel(QUEUE_MESSAGES);
    let budget = Arc::new(Semaphore::new(QUEUE_BYTES));
    for _ in 0..QUEUE_MESSAGES {
        send(&sender, &budget, vec![b'x']).await.unwrap();
    }
    let extra = send(&sender, &budget, vec![b'x']);
    tokio::pin!(extra);
    assert!(
        tokio::time::timeout(Duration::from_millis(25), &mut extra)
            .await
            .is_err()
    );
    assert_eq!(budget.available_permits(), QUEUE_BYTES - QUEUE_MESSAGES - 1);
    drop(receiver.recv().await.unwrap());
    extra.await.unwrap();
    drop(receiver);
    assert_eq!(budget.available_permits(), QUEUE_BYTES);
    let (sender, receiver) = mpsc::channel(QUEUE_MESSAGES);
    send(&sender, &budget, vec![b'x'; MAX_FRAME]).await.unwrap();
    send(&sender, &budget, vec![b'x'; MAX_FRAME]).await.unwrap();
    assert_eq!(budget.available_permits(), 0);
    assert!(
        tokio::time::timeout(
            Duration::from_millis(25),
            send(&sender, &budget, vec![b'x'])
        )
        .await
        .is_err()
    );
    assert!(matches!(
        send(&sender, &budget, vec![0; MAX_FRAME + 65]).await,
        Err(CompileError::InputLimit)
    ));
    drop(receiver);
    assert_eq!(budget.available_permits(), QUEUE_BYTES);
}

async fn exercise(
    operation: &str,
    mut limits: SessionLimits,
    initialized_value: bool,
) -> Result<(), CompileError> {
    let project = tempfile::tempdir().unwrap();
    let cancel = CancelSignal::default();
    let _cancel = crate::compiler_process::supervisor::CancelOnDrop(cancel.clone());
    let initialized = Arc::new(AtomicBool::new(initialized_value));
    let capacity = Arc::new(Semaphore::new(1));
    let permit = capacity.clone().acquire_owned().await.unwrap();
    let (input, reader) = mpsc::channel(QUEUE_MESSAGES);
    let (writer, mut output) = mpsc::channel(QUEUE_MESSAGES);
    let budget = Arc::new(Semaphore::new(QUEUE_BYTES));
    let (ready, receive) = oneshot::channel();
    let channels = Channels {
        input: reader,
        output: writer,
        output_budget: Arc::new(Semaphore::new(QUEUE_BYTES)),
        ready,
        cancel: cancel.clone(),
        initialized,
        runtime: tokio::runtime::Handle::current(),
    };
    let modules = crate::compiler_process::sources::load_modules(project.path(), 0).unwrap();
    let image = probe_path();
    if operation == "healthy" {
        limits.initialize = Duration::from_secs(10);
    }
    // On Windows a probe's startup can be charged over 100 ms of CPU, so the
    // budget used for the "cpu" fault would end these with ResourceLimit.
    if matches!(operation, "healthy" | "wait") {
        limits.window_cpu = Duration::MAX;
    }
    let supervisor = tokio::task::spawn_blocking(move || {
        run_with_limits(image, modules, channels, permit, limits)
    });
    let ready = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, receive)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        capacity.available_permits(),
        0,
        "A live child must retain admission"
    );
    let request =
        serde_json::json!({"id":1,"method":"initialize","params":{"probe":operation}}).to_string();
    send(
        &input,
        &budget,
        crate::api::lsp::lsp_frame(request.as_bytes()),
    )
    .await
    .unwrap();
    if operation == "healthy" {
        let reply = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, output.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&reply.bytes).unwrap()["id"],
            1
        );
        cancel.cancel();
    } else if operation == "wait" && initialized_value {
        // A child that has stopped reading must not pin the pipe writer.
        send(&input, &budget, vec![b'x'; MAX_FRAME]).await.unwrap();
    }
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while !cancel.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Transport did not stop after its limit");
    if capacity.available_permits() != 0 {
        assert!(!process_exists(ready.pid));
    }
    drop(input);
    drop(output);
    let result = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, supervisor)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(capacity.available_permits(), 1);
    assert!(
        !process_exists(ready.pid),
        "Language server survived cleanup"
    );
    result
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn malformed_output_floods_and_stalled_pipes_are_reaped_before_recovery() {
    let limits = SessionLimits {
        initialize: Duration::from_secs(2),
        write: Duration::from_millis(150),
        window: Duration::from_secs(1),
        window_cpu: Duration::from_millis(100),
        process: ProcessLimits::LANGUAGE_SERVER,
    };
    for operation in [
        "header",
        "oversize",
        "truncated",
        "stderr",
        "flood",
        "wait",
        "cpu",
        "memory",
    ] {
        let result = exercise(operation, limits, true).await;
        match operation {
            "cpu" => assert!(
                matches!(result, Err(CompileError::ResourceLimit)),
                "{operation}: {result:?}"
            ),
            "wait" => assert!(
                matches!(result, Err(CompileError::Deadline)),
                "{operation}: {result:?}"
            ),
            _ => assert!(result.is_err(), "{operation}: {result:?}"),
        }
        exercise("healthy", limits, true).await.unwrap();
    }
    let result = exercise("wait", limits, false).await;
    assert!(
        matches!(result, Err(CompileError::Deadline)),
        "wait before initialize: {result:?}"
    );
    exercise("healthy", limits, true).await.unwrap();
}
