use super::*;
use crate::api::RealClientIp;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tower_governor::governor::GovernorConfigBuilder;

#[tokio::test(flavor = "current_thread")]
async fn maintenance_does_not_block_async_executor() {
    let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let release_rx = std::sync::Mutex::new(release_rx);
    let timed_out = Arc::new(AtomicBool::new(false));
    let timeout_flag = timed_out.clone();
    let task = tokio::spawn(run_eviction(Duration::from_secs(600), move || {
        started_tx.send(()).unwrap();
        // Bound the baseline failure so an inline maintenance call cannot hang the test.
        if release_rx
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(2))
            .is_err()
        {
            timeout_flag.store(true, Ordering::SeqCst);
        }
    }));

    tokio::time::timeout(Duration::from_secs(3), started_rx.recv())
        .await
        .unwrap()
        .unwrap();
    release_tx.send(()).unwrap();
    task.abort();
    assert!(
        !timed_out.load(Ordering::SeqCst),
        "the async executor could not release maintenance before its blocking timeout"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn maintenance_runs_periodically_without_overlapping() {
    let (calls_tx, mut calls_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let release_rx = std::sync::Mutex::new(release_rx);
    let calls = Arc::new(AtomicUsize::new(0));
    let maintenance_calls = calls.clone();
    let task = tokio::spawn(run_eviction(Duration::from_millis(20), move || {
        let invocation = maintenance_calls.fetch_add(1, Ordering::SeqCst);
        calls_tx.send(()).unwrap();
        if invocation == 0 {
            release_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .unwrap();
        }
    }));

    tokio::time::timeout(Duration::from_secs(1), calls_rx.recv())
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    let calls_while_blocked = calls.load(Ordering::SeqCst);
    release_tx.send(()).unwrap();
    for _ in 0..2 {
        tokio::time::timeout(Duration::from_secs(1), calls_rx.recv())
            .await
            .unwrap()
            .unwrap();
    }
    task.abort();
    assert_eq!(
        calls_while_blocked, 1,
        "maintenance must finish before the next invocation"
    );
}

#[test]
fn eviction_preserves_exhausted_active_budgets() {
    let config = GovernorConfigBuilder::default()
        .key_extractor(RealClientIp::default())
        .per_second(60)
        .burst_size(1)
        .finish()
        .unwrap();
    let ip = "192.0.2.1".parse().unwrap();
    assert!(config.limiter().check_key(&ip).is_ok());
    assert!(config.limiter().check_key(&ip).is_err());
    evict_limiter(&config);
    assert_eq!(config.limiter().len(), 1);
    assert!(
        config.limiter().check_key(&ip).is_err(),
        "maintenance reset an active budget"
    );
}

#[tokio::test]
async fn periodic_eviction_prunes_stale_keys() {
    let config = Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(RealClientIp::default())
            .per_millisecond(1)
            .burst_size(1)
            .finish()
            .unwrap(),
    );
    for i in 0..50u8 {
        let ip = std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, i));
        assert!(config.limiter().check_key(&ip).is_ok());
    }
    assert_eq!(config.limiter().len(), 50);
    let maintenance_config = config.clone();
    let task = tokio::spawn(run_eviction(Duration::from_millis(20), move || {
        evict_limiter(&maintenance_config);
    }));
    tokio::time::timeout(Duration::from_secs(1), async {
        while !config.limiter().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("periodic maintenance must remove fully replenished buckets");
    task.abort();
}
