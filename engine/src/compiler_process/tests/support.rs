//! Real-process fixtures shared by platform and supervisor regressions.
#![allow(
    unsafe_code,
    reason = "fixtures check processes and handles with libc and Win32 calls"
)]

use crate::compiler_process::{
    ProcessLimits, ProcessPolicy,
    os::{LaunchSpec, spawn},
    process::OwnedProcess,
    supervisor::CompilerService,
};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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

pub(crate) fn kill_broker() -> serde_json::Value {
    let workspace = tempfile::tempdir().unwrap();
    let mut broker = Command::new(probe_path())
        .arg("--broker")
        .arg(workspace.path())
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

/// Where the test build puts the compiler_probe example. Unlike [`probe_path`],
/// this does not require it to be built yet.
pub(crate) fn probe_location() -> PathBuf {
    let binary = std::env::current_exe().unwrap();
    let directory = binary.parent().unwrap();
    let name = format!("compiler_probe{}", std::env::consts::EXE_SUFFIX);
    if directory.file_name().unwrap() == "examples" {
        directory.join(name)
    } else {
        directory.parent().unwrap().join("examples").join(name)
    }
}

pub(crate) fn probe_path() -> PathBuf {
    let path = probe_location();
    assert!(
        path.is_file(),
        "Build compiler_probe before running isolation tests"
    );
    path
}

pub(crate) fn input_probe() -> serde_json::Value {
    serde_json::json!({"operation":"hello"})
}

pub(crate) fn unconfined(input: &serde_json::Value) -> serde_json::Value {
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
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("Positive control timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "Positive control must run successfully"
    );
    serde_json::from_slice(&output.stdout).unwrap()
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
