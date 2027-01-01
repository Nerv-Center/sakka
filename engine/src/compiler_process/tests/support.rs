//! Real-process fixtures shared by platform and supervisor regressions.
#![allow(
    unsafe_code,
    reason = "fixtures check processes and handles with libc and Win32 calls"
)]

use crate::compiler_process::{
    ProcessLimits, ProcessPolicy,
    os::{LaunchSpec, spawn},
    process::OwnedProcess,
    supervisor::{CompilePermit, CompilerService},
};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Wall-clock cap for a test that waits for a worker to reach a CPU limit.
///
/// Worker CPU limits count CPU time. On a loaded machine a worker can need
/// many times its limit in wall-clock time to reach it, so tests wait for the
/// limit itself and use this cap only to stop a worker that never reaches it.
pub(crate) const CPU_LIMIT_WAIT: Duration = Duration::from_secs(180);

/// Wall-clock cap for a test that expects a fault worker's own failure.
///
/// A fault worker fails on its own, normally within milliseconds. On a loaded
/// machine starting a confined worker can take seconds, so tests that expect
/// the worker's own failure use this cap, which only stops a worker that never
/// fails.
pub(crate) const WORKER_FAILURE_WAIT: Duration = Duration::from_secs(60);

/// Wall-clock cap for [`answer_from_full_pool`].
///
/// A full pool's Busy answer only takes the admission lock. A call that waits
/// for a permit waits until one is free, so it is still waiting when this cap
/// runs out. The cap only stops such a call; it does not measure how fast
/// Busy comes back.
const BUSY_ANSWER_WAIT: Duration = Duration::from_secs(10);

/// How long a test keeps a pool full while a build's call waits for a permit.
///
/// A build can wait behind other builds' workers, each allowed 30 s, so its
/// wait can outlast one worker's whole time limit. Tests hold the permits
/// longer than that limit.
pub(crate) const LONG_PERMIT_WAIT: Duration = Duration::from_secs(31);

/// Wall-clock cap for a test thread that waits for a permit to finish once
/// it can: to be served after a permit is released, or to stop after a
/// cancellation or shutdown.
///
/// On a loaded machine starting a confined worker can take seconds. The cap
/// only stops a wait that never ends, so the test fails instead of hanging.
pub(crate) const PERMIT_WAITER_WAIT: Duration = Duration::from_secs(60);

/// The result of `thread` once it ends; panics with `stuck` if it has not
/// ended within [`PERMIT_WAITER_WAIT`].
#[track_caller]
pub(crate) fn join_within<T>(thread: std::thread::JoinHandle<T>, stuck: &str) -> T {
    let deadline = Instant::now() + PERMIT_WAITER_WAIT;
    while !thread.is_finished() {
        assert!(Instant::now() < deadline, "{stuck}");
        std::thread::sleep(Duration::from_millis(1));
    }
    thread.join().unwrap()
}

/// Runs `call` on its own thread while `permits` fill its pool, and returns
/// its answer. The permits are held until the answer arrives, so a call that
/// waits for a permit gives none and this panics after [`BUSY_ANSWER_WAIT`].
/// The permits are released before that panic, so a waiting call can finish.
#[track_caller]
pub(crate) fn answer_from_full_pool<T: Send + 'static>(
    permits: Vec<CompilePermit>,
    call: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, answer) = std::sync::mpsc::channel();
    let caller = std::thread::spawn(move || {
        let _ = sender.send(call());
    });
    let result = answer.recv_timeout(BUSY_ANSWER_WAIT);
    drop(permits);
    let Ok(result) = result else {
        panic!("no answer within {BUSY_ANSWER_WAIT:?} from a full pool");
    };
    caller.join().unwrap();
    result
}

#[cfg(windows)]
pub(crate) fn process_exists(pid: u32) -> bool {
    use windows_sys::Win32::{Foundation::*, System::Threading::*};
    // SAFETY: OpenProcess takes no pointers, and a non-null handle it returns is
    // owned here, waited on while open and closed exactly once.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let alive = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
        CloseHandle(handle);
        alive
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn process_exists(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists; no pointers.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

pub(crate) fn assert_child_gone(service: &CompilerService) {
    let pid = service.last_pid();
    assert!(pid != 0);
    assert!(!process_exists(pid), "worker {pid} survived cleanup");
}

#[cfg(windows)]
pub(crate) fn handle_count() -> usize {
    use windows_sys::Win32::System::Threading::*;
    let mut count = 0;
    assert_ne!(
        // SAFETY: the current-process pseudo handle needs no closing and count
        // is a live out-parameter.
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &raw mut count) },
        0
    );
    count as usize
}
#[cfg(target_os = "linux")]
pub(crate) fn handle_count() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

/// This process's peak memory in bytes: the high-water resident set on Linux,
/// the peak committed private memory on Windows.
#[cfg(windows)]
pub(crate) fn peak_memory_bytes() -> u64 {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    assert_ne!(
        // SAFETY: the current-process pseudo handle needs no closing, and
        // counters is a live out-parameter whose size is passed with it.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, counters.cb) },
        0
    );
    counters.PeakPagefileUsage as u64
}
#[cfg(target_os = "linux")]
pub(crate) fn peak_memory_bytes() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .expect("VmHWM in /proc/self/status");
    let kib: u64 = line.trim().trim_end_matches("kB").trim().parse().unwrap();
    kib * 1024
}

/// How long this thread has run on a processor. Unlike a clock, it does not
/// count the time the thread waited for a core.
#[cfg(all(windows, feature = "serve"))]
pub(crate) fn thread_cpu_time() -> std::time::Duration {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::*};
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    assert_ne!(
        // SAFETY: the current-thread pseudo handle needs no closing, and the
        // four times are live out-parameters.
        unsafe { GetThreadTimes(GetCurrentThread(), created, exited, kernel, user) },
        0
    );
    let ticks =
        |time: &FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    // The system counts in steps of 100 ns.
    std::time::Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}
#[cfg(all(target_os = "linux", feature = "serve"))]
pub(crate) fn thread_cpu_time() -> std::time::Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        // SAFETY: time is a live out-parameter.
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) },
        0
    );
    std::time::Duration::new(
        time.tv_sec.try_into().unwrap(),
        time.tv_nsec.try_into().unwrap(),
    )
}

pub(crate) fn inherited_canary() -> (tempfile::TempDir, std::fs::File, u64) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("canary");
    std::fs::write(&path, "inherited canary").unwrap();
    let file = std::fs::File::open(path).unwrap();
    #[cfg(windows)]
    let handle = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::*;
        assert_ne!(
            // SAFETY: file owns the handle and stays open for the call; only the
            // inherit flag changes.
            unsafe {
                SetHandleInformation(
                    file.as_raw_handle(),
                    HANDLE_FLAG_INHERIT,
                    HANDLE_FLAG_INHERIT,
                )
            },
            0
        );
        file.as_raw_handle() as usize as u64
    };
    #[cfg(target_os = "linux")]
    let handle = {
        use std::os::fd::AsRawFd;
        assert_eq!(
            // SAFETY: file owns the descriptor and stays open for the call;
            // F_SETFD with 0 only clears FD_CLOEXEC.
            unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) },
            0
        );
        file.as_raw_fd() as u64
    };
    (directory, file, handle)
}

/// Starts compiler_probe's broker, which launches a confined worker and
/// prints its pid, then kills the broker abruptly and checks that the worker
/// dies with it. `arguments` follow the broker's workspace argument.
pub(crate) fn kill_broker(arguments: &[&std::ffi::OsStr]) -> serde_json::Value {
    let workspace = tempfile::tempdir().unwrap();
    let mut broker = Command::new(probe_path())
        .arg("--broker")
        .arg(workspace.path())
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = broker.stdout.take().unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        use std::io::BufRead;
        let mut line = String::new();
        let result = std::io::BufReader::new(stdout.take(8192))
            .read_line(&mut line)
            .map(|_| line);
        let _ = send.send(result);
    });
    let line = receive.recv_timeout(Duration::from_secs(10));
    broker.kill().unwrap();
    broker.wait().unwrap();
    reader.join().unwrap();
    let output: serde_json::Value = serde_json::from_str(&line.unwrap().unwrap()).unwrap();
    let pid = output["pid"].as_u64().unwrap() as u32;
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_exists(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !process_exists(pid),
        "orphan worker {pid} survived parent death"
    );
    output
}

/// Names the built compiler_probe example. scripts/_tests.py builds the example
/// and takes its path from Cargo's build messages: Cargo chooses where examples
/// go, and since Cargo 1.100 test executables are no longer next to them.
const PROBE_VARIABLE: &str = "SAKKA_TEST_COMPILER_PROBE";

/// The compiler_probe example named by [`PROBE_VARIABLE`], or an empty path
/// when it is unset. Unlike [`probe_path`], this does not require the example
/// to exist yet.
pub(crate) fn probe_location() -> PathBuf {
    std::env::var_os(PROBE_VARIABLE)
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub(crate) fn probe_path() -> PathBuf {
    let path = probe_location();
    assert!(
        path.is_file(),
        "{PROBE_VARIABLE} must name the built compiler_probe example; \
         `python scripts/_tests.py engine` sets it"
    );
    path
}

pub(crate) fn input_probe() -> serde_json::Value {
    serde_json::json!({"operation":"hello"})
}

/// How long an unconfined probe may run before it is killed.
pub(crate) const UNCONFINED_LIMIT: Duration = Duration::from_secs(10);

pub(crate) fn unconfined(input: &serde_json::Value) -> serde_json::Value {
    try_unconfined(input).unwrap_or_else(|| panic!("Positive control timed out"))
}

/// Runs the probe unconfined. None if it had not exited within
/// [`UNCONFINED_LIMIT`]; it is then killed.
#[allow(
    clippy::unwrap_in_result,
    reason = "None is the one expected failure; a probe that cannot be started or read means broken test setup"
)]
pub(crate) fn try_unconfined(input: &serde_json::Value) -> Option<serde_json::Value> {
    let mut child = Command::new(probe_path())
        .arg("--probe")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let deadline = Instant::now() + UNCONFINED_LIMIT;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "Positive control must run successfully"
    );
    Some(serde_json::from_slice(&output.stdout).unwrap())
}

pub(crate) fn confined(input: &serde_json::Value) -> serde_json::Value {
    let workspace = tempfile::tempdir().unwrap();
    let mut process = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec!["--probe".into()],
        policy: ProcessPolicy::Probe,
        limits: ProcessLimits::COMPILER,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![],
    })
    .expect("Supported host must establish isolation");
    finish_probe(&mut process, input)
}

pub(crate) fn finish_probe(
    process: &mut OwnedProcess,
    input: &serde_json::Value,
) -> serde_json::Value {
    process
        .take_stdin()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let mut stdout = process.take_stdout().unwrap();
    let output = std::thread::spawn(move || {
        let mut text = String::new();
        stdout.read_to_string(&mut text).unwrap();
        text
    });
    let mut stderr = process.take_stderr().unwrap();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        stderr.read_to_string(&mut text).unwrap();
        text
    });
    let deadline = Instant::now() + Duration::from_secs(15);
    let observation = loop {
        let observed = process.poll().unwrap();
        if observed.exited {
            break observed;
        }
        if Instant::now() > deadline {
            process.terminate_and_reap().unwrap();
            panic!("Probe did not exit");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    process.terminate_and_reap().unwrap();
    let output = output.join().unwrap();
    assert_eq!(
        observation.exit_code,
        Some(0),
        "Probe stderr: {}",
        errors.join().unwrap()
    );
    serde_json::from_str(&output).unwrap()
}

/// An opaque RGBA PNG of the given size: a gradient with fine noise, which
/// PNG stores poorly and lossy WebP well, so a WebP variant comes out smaller.
pub(crate) fn test_png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let mut state = 0x9e37_79b9_u32;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            for base in [
                x * 192 / width,
                y * 192 / height,
                (x + y) * 96 / (width + height),
            ] {
                // xorshift32: deterministic noise without a random number crate.
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                pixels.push((base + (state & 0x3f)) as u8);
            }
            pixels.push(255);
        }
    }
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

/// An opaque black RGBA PNG of the given size, quick to write and read at
/// sizes where [`test_png`] would be slow.
pub(crate) fn blank_png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fastest);
    let mut writer = encoder.write_header().unwrap();
    let pixels = [0, 0, 0, 255].repeat(width as usize * height as usize);
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

/// A PNG signature, an RGBA IHDR declaring the given size, one IDAT chunk of
/// eight bytes that are not valid compressed data, and the IEND the writer
/// adds when dropped. The decoder reads the header and reserves the whole
/// image buffer before it inflates any data, so this reaches the allocation
/// limit without carrying the pixels.
pub(crate) fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_chunk(png::chunk::IDAT, &[0; 8]).unwrap();
    drop(writer);
    bytes
}

/// The width and height a PNG's IHDR declares.
pub(crate) fn png_size(png: &[u8]) -> (u32, u32) {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
    assert_eq!(&png[12..16], b"IHDR");
    (
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
    )
}
