use super::*;
use std::time::{Duration, Instant};

#[test]
fn waiting_for_the_source_lock_gets_it_once_a_write_ends() {
    let dir = tempfile::tempdir().unwrap();
    let held = open(dir.path()).unwrap();
    fs2::FileExt::lock_exclusive(&held).unwrap();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    let started = Instant::now();

    let result = source_within(dir.path(), Duration::from_secs(10));

    assert!(result.is_ok(), "{result:?}");
    assert!(started.elapsed() >= Duration::from_millis(250));
    releaser.join().unwrap();
}

#[test]
fn the_source_lock_gives_up_after_its_wait_with_todays_message() {
    let dir = tempfile::tempdir().unwrap();
    let held = open(dir.path()).unwrap();
    fs2::FileExt::lock_exclusive(&held).unwrap();
    let started = Instant::now();

    let error = source_within(dir.path(), Duration::from_millis(200)).unwrap_err();

    assert_eq!(
        error.to_string(),
        "A project write or recovery is active. Retry when it finishes."
    );
    assert!(started.elapsed() >= Duration::from_millis(200));
    assert!(started.elapsed() < Duration::from_secs(2));
}
