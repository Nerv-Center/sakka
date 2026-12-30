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

    let _writer = source_within(dir.path(), Duration::from_secs(10))
        .expect("waiting writer acquires the lock after release");

    assert!(started.elapsed() >= Duration::from_millis(250));
    releaser.join().unwrap();
}

#[test]
fn the_source_lock_gives_up_after_its_wait_with_todays_message() {
    let dir = tempfile::tempdir().unwrap();
    let held = open(dir.path()).unwrap();
    fs2::FileExt::lock_exclusive(&held).unwrap();
    let started = Instant::now();

    let Err(error) = source_within(dir.path(), Duration::from_millis(200)) else {
        panic!("writer acquired a lock that was still held");
    };

    assert_eq!(
        error.to_string(),
        "A project write or recovery is active. Retry when it finishes."
    );
    assert!(started.elapsed() >= Duration::from_millis(200));
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// The competing call does not wait, so it reports the held lock at once.
#[cfg(target_os = "linux")]
#[test]
fn source_releases_lock_with_inherited_descriptor_open() {
    let project = tempfile::tempdir().unwrap();
    let writer = source(project.path()).unwrap();
    let inherited = writer.try_clone_file().unwrap();

    let Err(competing_writer) = source_within(project.path(), Duration::ZERO) else {
        panic!("writer holds lock");
    };
    assert_eq!(
        competing_writer
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .kind(),
        std::io::ErrorKind::WouldBlock
    );

    drop(writer);
    let _next_writer = source(project.path()).expect("dropped writer released lock");
    drop(inherited);
}
