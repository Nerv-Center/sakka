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

/// How long a request whose write cannot finish yet must stay unfinished.
#[cfg(target_os = "linux")]
const PENDING_WRITE: Duration = Duration::from_secs(1);

/// Replace `path` with a FIFO whose pipe is already full and drive `request`,
/// which writes to it. Its write cannot finish until the pipe drains, and the
/// pipe drains only after the request has stayed unfinished for a second, so
/// a request that returns while its write is still pending panics. Returns
/// the output and the bytes the request wrote.
#[cfg(target_os = "linux")]
pub(crate) async fn assert_write_finishes<T: Send + 'static>(
    path: &Path,
    request: impl Future<Output = T> + Send + 'static,
) -> (T, Vec<u8>) {
    use std::os::unix::fs::OpenOptionsExt;
    replace_with_fifo(path);
    // One descriptor holds both ends: opening never waits, the request's own
    // open finds a reader, and dropping it on a failure ends a pending write.
    let mut fifo = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .unwrap();
    let mut filled = 0;
    loop {
        match fifo.write(&[0; 4096]) {
            Ok(written) => filled += written,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => panic!("filling {}: {e}", path.display()),
        }
    }
    let request = tokio::spawn(request);
    let deadline = tokio::time::Instant::now() + PENDING_WRITE;
    while tokio::time::Instant::now() < deadline {
        assert!(
            !request.is_finished(),
            "the request finished before its write to {} did",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let done = Arc::new(AtomicBool::new(false));
    let drain = std::thread::spawn({
        let mut fifo = fifo.try_clone().unwrap();
        let done = done.clone();
        move || {
            let (mut read, mut buf) = (Vec::new(), [0; 4096]);
            loop {
                match fifo.read(&mut buf) {
                    Ok(n) => read.extend_from_slice(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if done.load(Ordering::SeqCst) {
                            return read;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("draining: {e}"),
                }
            }
        }
    });
    let output = request.await.unwrap();
    done.store(true, Ordering::SeqCst);
    let mut read = drain.join().unwrap();
    (output, read.split_off(filled))
}

/// Replace `path` with a FIFO that has no writer and drive `request`, which
/// opens `path` for reading, possibly several times. Each open waits for a
/// writer, and only another task on the same runtime supplies one, at once
/// closed, so the reader sees an empty file. A request that opens `path` on
/// the runtime thread holds that only thread until the watchdog supplies the
/// writer, and this panics. Nothing is renamed over `path`, so a request may
/// replace it, as libgit2 does when it writes a repository's config.
#[cfg(target_os = "linux")]
pub(crate) async fn assert_opens_off_runtime<T: Send + 'static>(
    path: &Path,
    request: impl Future<Output = T> + Send + 'static,
) -> T {
    replace_with_fifo(path);
    // A second name for the FIFO still reaches readers once `path` is replaced.
    let name = path.file_name().unwrap().to_string_lossy();
    let link = path.with_file_name(format!(".{name}.fifo-link"));
    std::fs::hard_link(path, &link).unwrap();
    let finished = Arc::new(AtomicBool::new(false));
    let watchdog = std::thread::spawn({
        let (link, finished) = (link.clone(), finished.clone());
        move || {
            let deadline = std::time::Instant::now() + WATCHDOG;
            let mut fired = false;
            while !finished.load(Ordering::SeqCst) {
                if std::time::Instant::now() >= deadline {
                    fired |= let_reader_through(&link);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            fired
        }
    });
    let request = tokio::spawn(request);
    let mut opened = false;
    while !request.is_finished() {
        opened |= let_reader_through(&link);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    finished.store(true, Ordering::SeqCst);
    let fired = watchdog.join().unwrap();
    std::fs::remove_file(&link).unwrap();
    assert!(
        !fired,
        "the request held the runtime thread while it opened {}",
        path.display()
    );
    assert!(
        opened,
        "the request finished without opening {}",
        path.display()
    );
    request.await.unwrap()
}

/// Open the FIFO's write end if a reader is waiting, and close it at once.
#[cfg(target_os = "linux")]
fn let_reader_through(fifo: &Path) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(fifo);
    match opened {
        Ok(_) => true,
        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => false,
        Err(e) => panic!("opening {} for writing: {e}", fifo.display()),
    }
}

/// Take a write lease on the regular file at `path` and drive `request`,
/// which opens it. Linux makes that open wait until the lease goes, and only
/// another task on the same runtime removes it once an open waits, so a
/// request that opens `path` on the runtime thread holds that only thread
/// until the watchdog removes the lease, and this panics. Unlike a FIFO, the
/// file stays a regular file with its contents.
#[cfg(target_os = "linux")]
#[allow(unsafe_code, reason = "takes a write lease on the file with fcntl(2)")]
pub(crate) async fn assert_opens_file_off_runtime<T: Send + 'static>(
    path: &Path,
    request: impl Future<Output = T> + Send + 'static,
) -> T {
    use std::os::fd::AsRawFd;
    /// fcntl(2) F_SETSIG on Linux, which the libc crate does not export.
    const F_SETSIG: libc::c_int = 10;
    assert_eq!(
        tokio::runtime::Handle::current().runtime_flavor(),
        tokio::runtime::RuntimeFlavor::CurrentThread,
        "a multi-thread runtime keeps running while one worker blocks"
    );
    let lease = std::fs::File::open(path).unwrap();
    let fd = lease.as_raw_fd();
    // SAFETY: fcntl on a descriptor `lease` owns until the watchdog is joined.
    // Breaking a lease signals its holder; SIGWINCH is ignored by default.
    unsafe {
        assert_eq!(libc::fcntl(fd, F_SETSIG, libc::SIGWINCH), 0);
        assert_eq!(
            libc::fcntl(fd, libc::F_SETLEASE, libc::F_WRLCK),
            0,
            "lease on {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        );
    }
    let released = Arc::new(AtomicBool::new(false));
    let watchdog = std::thread::spawn({
        let released = released.clone();
        move || {
            let deadline = std::time::Instant::now() + WATCHDOG;
            while std::time::Instant::now() < deadline {
                if released.load(Ordering::SeqCst) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            if released.swap(true, Ordering::SeqCst) {
                return false;
            }
            // SAFETY: as above.
            unsafe { libc::fcntl(fd, libc::F_SETLEASE, libc::F_UNLCK) };
            true
        }
    });
    let request = tokio::spawn(request);
    loop {
        // SAFETY: as above. A waiting open shows as the lease type it allows.
        if unsafe { libc::fcntl(fd, libc::F_GETLEASE) } != libc::F_WRLCK {
            if !released.swap(true, Ordering::SeqCst) {
                // SAFETY: as above.
                unsafe { libc::fcntl(fd, libc::F_SETLEASE, libc::F_UNLCK) };
            }
            break;
        }
        assert!(
            !request.is_finished(),
            "the request finished without opening {}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let output = request.await.unwrap();
    assert!(
        !watchdog.join().unwrap(),
        "the request held the runtime thread while it opened {}",
        path.display()
    );
    drop(lease);
    output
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
