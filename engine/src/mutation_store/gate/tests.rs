//! Project aliases, cancelled waiters, shared readers and independent OS owners.

use super::*;
use std::io::{Read, Write};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const CHILD: &str = "SAKKA_TEST_MUTATION_GATE_CHILD";

#[tokio::test]
async fn an_exclusive_owner_blocks_readers_and_other_writers() {
    let tmp = tempfile::tempdir().unwrap();
    let writer = exclusive(tmp.path()).await.unwrap();
    assert_eq!(writer.project(), tmp.path().canonicalize().unwrap());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), shared(tmp.path()))
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), exclusive(&tmp.path().join(".")))
            .await
            .is_err()
    );
    drop(writer);
    let reader = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, shared(tmp.path()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reader.project(), tmp.path().canonicalize().unwrap());
}

#[tokio::test]
async fn readers_share_ownership_and_block_writers_until_all_finish() {
    let tmp = tempfile::tempdir().unwrap();
    let first = shared(tmp.path()).await.unwrap();
    let second = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, shared(tmp.path()))
        .await
        .unwrap()
        .unwrap();
    drop(first);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), exclusive(tmp.path()))
            .await
            .is_err()
    );
    drop(second);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, exclusive(tmp.path()))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn unrelated_projects_do_not_share_a_queue() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let _held = exclusive(first.path()).await.unwrap();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, exclusive(second.path()))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn cancelling_a_waiter_cannot_leave_the_project_locked() {
    let tmp = tempfile::tempdir().unwrap();
    let owner = exclusive(tmp.path()).await.unwrap();
    let waiter = tokio::spawn({
        let path = tmp.path().to_owned();
        async move { exclusive(&path).await }
    });
    tokio::task::yield_now().await;
    waiter.abort();
    assert!(matches!(waiter.await, Err(error) if error.is_cancelled()));
    drop(owner);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, exclusive(tmp.path()))
        .await
        .unwrap()
        .unwrap();
}

async fn line(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    expected: &str,
) {
    while let Some(value) = lines.next_line().await.unwrap() {
        if value == expected {
            return;
        }
    }
    panic!("Child closed output before {expected}");
}

#[tokio::test]
async fn another_process_waits_for_the_independent_file_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let owner = exclusive(tmp.path()).await.unwrap();
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "mutation_store::gate::tests::process_child",
            "--nocapture",
        ])
        .env(CHILD, tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        line(&mut output, "gate-attempting"),
    )
    .await
    .unwrap();
    let early = tokio::time::timeout(
        Duration::from_millis(200),
        line(&mut output, "gate-acquired"),
    )
    .await;
    drop(owner);
    assert!(
        early.is_err(),
        "the second process ignored an independent owner"
    );
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        line(&mut output, "gate-acquired"),
    )
    .await
    .unwrap();
    child.stdin.take().unwrap().write_all(b"x").await.unwrap();
    assert!(
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn process_child() {
    let Some(project) = std::env::var_os(CHILD) else {
        return;
    };
    println!("gate-attempting");
    std::io::stdout().flush().unwrap();
    let _owner = exclusive(Path::new(&project)).await.unwrap();
    println!("gate-acquired");
    std::io::stdout().flush().unwrap();
    tokio::task::spawn_blocking(|| std::io::stdin().read_exact(&mut [0]))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn pending_lookup_does_not_initialize_metadata_under_shared_ownership() {
    let tmp = tempfile::tempdir().unwrap();
    let _read = shared(tmp.path()).await.unwrap();
    let root = tmp.path().join(crate::mutation_store::paths::STORE);
    assert!(!root.join("format").exists());
    assert!(
        crate::mutation_store::journal::pending(tmp.path())
            .unwrap()
            .is_empty()
    );
    assert!(
        !root.join("format").exists(),
        "a shared reader initialized writable metadata"
    );
    assert!(!root.join("operations").exists());
}

#[tokio::test]
async fn counters_report_gate_holders_and_waiters() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(observe::counts(tmp.path()), observe::GateCounts::default());
    let reader = shared(tmp.path()).await.unwrap();
    assert_eq!(
        observe::counts(tmp.path()),
        observe::GateCounts {
            shared_held: 1,
            exclusive_held: 0,
            exclusive_waiting: 0
        }
    );
    let path = tmp.path().to_owned();
    let (owned_tx, owned_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let writer = tokio::spawn(async move {
        let gate = exclusive(&path).await?;
        let _ = owned_tx.send(());
        let _ = release_rx.await;
        drop(gate);
        anyhow::Ok(())
    });
    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while observe::counts(tmp.path()).exclusive_waiting == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "writer never waited"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        observe::counts(&tmp.path().join(".")),
        observe::GateCounts {
            shared_held: 1,
            exclusive_held: 0,
            exclusive_waiting: 1
        }
    );
    drop(reader);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, owned_rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        observe::counts(tmp.path()),
        observe::GateCounts {
            shared_held: 0,
            exclusive_held: 1,
            exclusive_waiting: 0
        }
    );
    release_tx.send(()).unwrap();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, writer)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(observe::counts(tmp.path()), observe::GateCounts::default());
}

#[tokio::test]
async fn waiting_writers_take_the_gate_in_arrival_order() {
    let tmp = tempfile::tempdir().unwrap();
    let holder = exclusive(tmp.path()).await.unwrap();
    let order = Arc::new(Mutex::new(Vec::new()));

    let writer_a = tokio::spawn({
        let path = tmp.path().to_owned();
        let order = order.clone();
        async move {
            let gate = exclusive(&path).await.unwrap();
            order.lock().unwrap().push("A");
            drop(gate);
        }
    });
    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while observe::counts(tmp.path()).exclusive_waiting != 1 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "writer A never waited"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let writer_b = tokio::spawn({
        let path = tmp.path().to_owned();
        let order = order.clone();
        async move {
            let gate = exclusive(&path).await.unwrap();
            order.lock().unwrap().push("B");
            drop(gate);
        }
    });
    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while observe::counts(tmp.path()).exclusive_waiting != 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "writer B never waited"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    drop(holder);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, writer_a)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, writer_b)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*order.lock().unwrap(), vec!["A", "B"]);
}

#[tokio::test]
async fn a_cancelled_exclusive_waiter_is_no_longer_counted() {
    let tmp = tempfile::tempdir().unwrap();
    let reader = shared(tmp.path()).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), exclusive(tmp.path()))
            .await
            .is_err()
    );
    assert_eq!(
        observe::counts(tmp.path()),
        observe::GateCounts {
            shared_held: 1,
            exclusive_held: 0,
            exclusive_waiting: 0
        }
    );
    drop(reader);
    assert_eq!(observe::counts(tmp.path()), observe::GateCounts::default());
}
