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

#[test]
fn the_error_names_a_lock_that_cannot_be_opened() {
    let project = tempfile::tempdir().unwrap();
    let path = project.path().join("missing").join("lock");

    let error = lock_file(&path).unwrap_err();

    let expected = format!("Failed to open {}", path.display());
    assert_eq!(error.to_string(), expected);
    let cause = error.downcast_ref::<std::io::Error>().unwrap();
    assert_eq!(cause.kind(), std::io::ErrorKind::NotFound);
}

/// Whoever can write to the site can put a link to any place on the system where
/// Sakka is about to make a lock.
#[cfg(unix)]
#[test]
fn no_lock_is_made_or_opened_through_a_link() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let system = tempfile::tempdir().unwrap();
    let existing = system.path().join("existing");
    fs::write(&existing, b"system").unwrap();
    for target in [existing.clone(), system.path().join("missing")] {
        let site = tempfile::tempdir().unwrap();
        let store = site.path().join(STORE);
        symlink(&target, &store).unwrap();
        assert!(source(site.path()).is_err(), "{STORE} to {target:?}");

        fs::remove_file(&store).unwrap();
        fs::create_dir(&store).unwrap();
        fs::set_permissions(&store, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&target, store.join(WRITER_LOCK)).unwrap();
        assert!(source(site.path()).is_err(), "{WRITER_LOCK} to {target:?}");

        #[cfg(feature = "serve")]
        {
            let site = tempfile::tempdir().unwrap();
            symlink(&target, site.path().join(".sakka-maintenance.lock")).unwrap();
            let lease = crate::maintenance::exclusive(site.path());
            assert!(lease.is_err(), "maintenance lock to {target:?}");
        }
    }
    assert_eq!(fs::read_dir(system.path()).unwrap().count(), 1);
    assert_eq!(fs::read(&existing).unwrap(), b"system");
}
