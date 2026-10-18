//! Bounded file handshake for publication tests using a real build hook.

pub(super) fn run() {
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    let mut args = std::env::args_os().skip(2);
    let started = PathBuf::from(args.next().expect("started marker"));
    let released = PathBuf::from(args.next().expect("release marker"));
    let calls = args.next();
    if !started.exists() {
        std::fs::write(&started, "started").unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !released.exists() {
            assert!(Instant::now() < deadline, "Build hook was not released");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    if let Some(calls) = calls {
        writeln!(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(calls)
                .unwrap(),
            "done"
        )
        .unwrap();
    }
}
