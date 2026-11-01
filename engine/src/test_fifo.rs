//! Prove that a request waits for a file without holding its runtime thread.
//!
//! A handler that calls blocking std::fs on a runtime worker stalls every
//! task queued on that worker for as long as the file takes, including the
//! task that returns its released database connection to the pool.

use std::future::Future;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// How long the FIFO writer waits for the runtime before it releases the read itself.
const WATCHDOG: Duration = Duration::from_secs(5);

/// Replace `path` with a FIFO and drive `request` while the FIFO yields
/// `contents` only after another task on the same runtime has run.
///
/// The caller runs on a current-thread runtime. A request that reads `path`
/// with blocking std::fs holds that only thread, so the watchdog has to
/// release the read and this panics. Only the first open is held: once it is
/// open, `path` becomes a regular file with the same contents for later reads.
pub(crate) async fn assert_reads_off_runtime<T: Send + 'static>(
    path: &Path,
    contents: &[u8],
    request: impl Future<Output = T> + Send + 'static,
) -> T {
    replace_with_fifo(path);
    let opened = Arc::new(AtomicBool::new(false));
    let (release, released) = mpsc::channel::<()>();
    let writer = std::thread::spawn({
        let path = path.to_path_buf();
        let contents = contents.to_vec();
        let opened = opened.clone();
        move || {
            let mut fifo = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            // The held reader keeps the FIFO; any later open finds a regular file.
            let name = path.file_name().unwrap().to_string_lossy();
            let copy = path.with_file_name(format!(".{name}.fifo-copy"));
            std::fs::write(&copy, &contents).unwrap();
            std::fs::rename(&copy, &path).unwrap();
            opened.store(true, Ordering::SeqCst);
            let watchdog = released.recv_timeout(WATCHDOG).is_err();
            fifo.write_all(&contents).unwrap();
            watchdog
        }
    });
    let request = tokio::spawn(request);
    let deadline = tokio::time::Instant::now() + WATCHDOG * 2;
    while !opened.load(Ordering::SeqCst) {
        assert!(
            !request.is_finished() && tokio::time::Instant::now() < deadline,
            "the request finished or timed out without opening {}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let _ = release.send(());
    let output = request.await.unwrap();
    assert!(
        !writer.join().unwrap(),
        "the request held the runtime thread while it read {}",
        path.display()
    );
    output
}

/// Replace `path` with a FIFO and drive `request`, which writes more than a
/// pipe holds (64 KiB on Linux) to it. The reader drains the FIFO only after
/// another task on the same runtime has run, so a request that writes with
/// blocking std::fs holds the only thread until the watchdog drains it, and
/// this panics. Returns the output and the bytes written; the request must
/// not read `path` again.
pub(crate) async fn assert_writes_off_runtime<T: Send + 'static>(
    path: &Path,
    request: impl Future<Output = T> + Send + 'static,
) -> (T, Vec<u8>) {
    replace_with_fifo(path);
    let opened = Arc::new(AtomicBool::new(false));
    let (release, released) = mpsc::channel::<()>();
    let reader = std::thread::spawn({
        let path = path.to_path_buf();
        let opened = opened.clone();
        move || {
            // Opening the read end lets the writer's open return; the drain waits.
            let mut fifo = std::fs::File::open(&path).unwrap();
            opened.store(true, Ordering::SeqCst);
            let watchdog = released.recv_timeout(WATCHDOG).is_err();
            let mut written = Vec::new();
            fifo.read_to_end(&mut written).unwrap();
            (watchdog, written)
        }
    });
    let request = tokio::spawn(request);
    let deadline = tokio::time::Instant::now() + WATCHDOG * 2;
    while !opened.load(Ordering::SeqCst) {
        assert!(
            !request.is_finished() && tokio::time::Instant::now() < deadline,
            "the request finished or timed out without opening {}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let _ = release.send(());
    let output = request.await.unwrap();
    let (watchdog, written) = reader.join().unwrap();
    assert!(
        !watchdog,
        "the request held the runtime thread while it wrote {}",
        path.display()
    );
    (output, written)
}

fn replace_with_fifo(path: &Path) {
    assert_eq!(
        tokio::runtime::Handle::current().runtime_flavor(),
        tokio::runtime::RuntimeFlavor::CurrentThread,
        "a multi-thread runtime keeps running while one worker blocks"
    );
    if path.exists() {
        std::fs::remove_file(path).unwrap();
    }
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}
