use super::*;

#[test]
#[allow(
    unsafe_code,
    reason = "deletes and reopens the test's registry key through the Win32 registry API"
)]
fn windows_denies_registry_writes_with_a_real_positive_control() {
    use windows_sys::Win32::System::Registry::*;
    let unique = tempfile::tempdir().unwrap();
    let key = format!(
        "Software\\SakkaIsolationTest-{}",
        unique.path().file_name().unwrap().to_string_lossy()
    );
    struct Cleanup(Vec<u16>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            // This exact volatile key was created by this test's positive control.
            // SAFETY: `self.0` is a NUL-terminated UTF-16 subkey name that lives
            // through the call; HKEY_CURRENT_USER is a predefined key.
            unsafe {
                RegDeleteTreeW(HKEY_CURRENT_USER, self.0.as_ptr());
            }
        }
    }
    let cleanup = Cleanup(key.encode_utf16().chain(Some(0)).collect());
    let input = serde_json::json!({"operation":"registry", "key":key});
    assert_eq!(unconfined(&input)["write"], true);
    assert_eq!(confined(&input)["write"], false);
    let name = cleanup.0.clone();
    drop(cleanup);
    let mut handle = std::ptr::null_mut();
    // SAFETY: `name` is a NUL-terminated UTF-16 string alive for the call and
    // `handle` is a valid out-pointer that RegOpenKeyExW writes on success.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            KEY_READ,
            &raw mut handle,
        )
    };
    if status == 0 {
        // SAFETY: status 0 means RegOpenKeyExW opened `handle`; it is closed once here.
        unsafe {
            RegCloseKey(handle);
        }
    }
    assert_eq!(
        status,
        windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND,
        "Registry canary cleanup failed"
    );
}

#[test]
fn windows_closes_unlisted_inheritable_handles_and_denies_parent_access() {
    let (_directory, _file, handle) = crate::compiler_process::tests::support::inherited_canary();
    let input = serde_json::json!({"operation":"handle", "handle":handle});
    assert_eq!(unconfined(&input)["read"], true);
    assert_eq!(confined(&input)["read"], false);
    let input = serde_json::json!({"operation":"other-process", "pid":std::process::id()});
    assert_eq!(unconfined(&input)["access"], true);
    assert_eq!(confined(&input)["access"], false);
}

#[test]
fn abrupt_parent_death_kills_the_job_and_recovers_profile_grants() {
    // A launch reclaims every abandoned record in its journal folder, and
    // launches elsewhere on this machine use the shared default folder. The
    // broker keeps its record in a folder only this test launches with.
    let journal = TestJournal(tempfile::tempdir().unwrap());
    let result = kill_broker(&[journal.0.path().as_os_str()]);
    let profile = std::path::PathBuf::from(result["profile"].as_str().unwrap());
    // A launch with the shared default folder, as other tests and Sakka
    // processes make, must leave this test's record alone.
    assert_eq!(confined(&input_probe())["hello"], true);
    assert!(profile.exists(), "crashed owner leaves a recovery record");
    let workspace = tempfile::tempdir().unwrap();
    let mut process = windows::spawn_with_journal(
        LaunchSpec {
            executable: probe_path(),
            args: vec!["--probe".into()],
            policy: ProcessPolicy::Probe,
            limits: ProcessLimits::COMPILER,
            workspace: workspace.path().to_owned(),
            runtime_reads: vec![],
        },
        journal.0.path(),
    )
    .unwrap();
    assert_eq!(finish_probe(&mut process, &input_probe())["hello"], true);
    drop(process);
    assert!(
        !profile.exists(),
        "next launch must reclaim exactly the abandoned profile"
    );
}

/// A journal folder of a test's own. Dropping it reclaims the records a
/// failed test left there, which no launch with the default folder would.
struct TestJournal(tempfile::TempDir);
impl Drop for TestJournal {
    fn drop(&mut self) {
        if let Err(error) = windows_journal::Journal::recover(self.0.path()) {
            eprintln!("Cannot reclaim the test's worker records: {error}");
        }
    }
}
use crate::compiler_process::tests::support::*;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

#[test]
fn windows_starts_valid_code_without_ambient_environment() {
    assert_eq!(unconfined(&input_probe())["hello"], true);
    let output = confined(&input_probe());
    assert_eq!(output["hello"], true);
    assert_eq!(output["appcontainer"], true);
    assert_eq!(output["username"], false);
}

#[test]
fn windows_denies_real_protected_file_access() {
    let fixture = tempfile::tempdir().unwrap();
    let secret = fixture.path().join("private.txt");
    std::fs::write(&secret, "private canary").unwrap();
    let input = serde_json::json!({"operation":"file", "path":secret});
    assert_eq!(unconfined(&input)["read"], true);
    assert_eq!(unconfined(&input)["write"], true);
    let output = confined(&input);
    assert_eq!(output["read"], false);
    assert_eq!(output["write"], false);
}

#[test]
fn windows_denies_profile_writes_with_a_real_positive_control() {
    let workspace = tempfile::tempdir().unwrap();
    let mut process = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec!["--probe".into()],
        policy: ProcessPolicy::Probe,
        limits: ProcessLimits::COMPILER,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![],
    })
    .unwrap();
    let profile = process.workspace().to_owned();
    let input = serde_json::json!({"operation":"write", "path":profile.join("canary.txt")});
    assert_eq!(unconfined(&input)["write"], true);
    assert_eq!(finish_probe(&mut process, &input)["write"], false);
    drop(process);
    assert!(!profile.exists(), "Temporary profile must be removed");
}

/// A loopback TCP listener and UDP socket, and the probe input naming them.
struct LoopbackTarget {
    tcp: std::net::TcpListener,
    udp: std::net::UdpSocket,
    input: serde_json::Value,
}

impl LoopbackTarget {
    fn bind() -> Self {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // TCP and UDP have independent port allocations and reservations.
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        udp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        tcp.set_nonblocking(true).unwrap();
        let input = serde_json::json!({
            "operation": "network",
            "tcp_address": tcp.local_addr().unwrap().to_string(),
            "udp_address": udp.local_addr().unwrap().to_string(),
        });
        Self { tcp, udp, input }
    }

    /// Runs the unconfined probe against this target. The error says what
    /// did not arrive.
    fn reached_by_unconfined_probe(&self) -> Result<(), String> {
        let positive = try_unconfined(&self.input)
            .ok_or_else(|| format!("probe did not exit within {UNCONFINED_LIMIT:?}"))?;
        assert_eq!(positive["appcontainer"], false, "{positive}");
        if positive["tcp"] != true || positive["udp"] != true {
            return Err(positive.to_string());
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let accepted = loop {
            match self.tcp.accept() {
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                result => break result,
            }
        };
        if let Err(error) = accepted {
            return Err(format!("{positive}; listener accepted nothing: {error}"));
        }
        match self.udp.recv(&mut [0; 32]) {
            Ok(_) => Ok(()),
            Err(error) => Err(format!("{positive}; no datagram arrived: {error}")),
        }
    }
}

#[test]
fn windows_denies_loopback_tcp_udp_and_children() {
    // The unconfined control shows that loopback works on this host, so the
    // confined denial below comes from the sandbox. A firewall on the host can
    // refuse an unconfined process for a while: when Portmaster's profile
    // lookup for a process times out under load, it blocks or drops that
    // process's loopback traffic, seen as WSAEACCES on connect, a connect
    // timeout, or a datagram that never arrives. While it stalls, it holds new
    // connections and the probe does not exit. On a developer machine under a
    // loaded test loop it gave no verdicts for 52 s and then for 81 s, so the
    // control is repeated on new sockets for up to 120 s. The confined probe
    // runs once, against the sockets the control reached.
    const RETRY_FOR: Duration = Duration::from_secs(120);
    const PAUSE: Duration = Duration::from_secs(2);
    let retry_until = Instant::now() + RETRY_FOR;
    let mut failures = Vec::new();
    // The sockets of failed attempts stay bound until the test ends, so no
    // later socket gets a port that a held packet of theirs can still reach.
    let mut failed_targets = Vec::new();
    let LoopbackTarget { tcp, udp, input } = loop {
        let target = LoopbackTarget::bind();
        match target.reached_by_unconfined_probe() {
            Ok(()) => break target,
            Err(failure) => {
                eprintln!("Unconfined loopback control failed: {failure}");
                failures.push(failure);
                failed_targets.push(target);
                assert!(
                    Instant::now() < retry_until,
                    "Unconfined loopback control failed {} times in {RETRY_FOR:?}: {failures:#?}",
                    failures.len()
                );
                std::thread::sleep(PAUSE);
            }
        }
    };
    udp.set_nonblocking(true).unwrap();
    let negative = confined(&input);
    assert_eq!(negative["appcontainer"], true, "{negative}");
    assert_eq!(negative["tcp"], false);
    assert_eq!(negative["udp"], false);
    use windows_sys::Win32::Networking::WinSock::{WSAEACCES, WSASYSCALLFAILURE};
    if let Some(initialization_error) = negative.get("network_init_error") {
        // LPAC can prevent Winsock initialization before any socket operation.
        // The identical unconfined probe above must still deliver both packets.
        assert_eq!(*initialization_error, WSASYSCALLFAILURE, "{negative}");
    } else {
        assert_eq!(negative["tcp_error_code"], WSAEACCES, "{negative}");
        assert_eq!(negative["udp_error_code"], WSAEACCES, "{negative}");
    }
    assert_eq!(
        tcp.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        udp.recv(&mut [0; 32]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let child = serde_json::json!({"operation":"child"});
    assert_eq!(unconfined(&child)["child"], true);
    assert_eq!(confined(&child)["child"], false);
}

#[test]
fn windows_compiles_real_typst_with_yaml_and_virtual_helpers() {
    let workspace = tempfile::tempdir().unwrap();
    let mut process = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec![crate::compiler_process::worker::WORKER_ARGUMENT.into()],
        policy: ProcessPolicy::Compiler,
        limits: ProcessLimits::COMPILER,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![],
    })
    .unwrap();
    let request = crate::compiler_process::CompileRequest {
        data: vec![],
        body: include_str!("../../../benches/fixtures/compiler/small.typ").into(),
        modules: vec![(
            "helpers.typ".into(),
            "#let greet(name) = [Hello, #name!]".into(),
        )],
        spoiler_labels_json: "{}".into(),
        media_base: "/media".into(),
    };
    let mut stdin = process.take_stdin().unwrap();
    crate::compiler_process::protocol::write_request(&mut stdin, &request).unwrap();
    drop(stdin);
    let mut stdout = process.take_stdout().unwrap();
    let reader =
        std::thread::spawn(move || crate::compiler_process::protocol::read_response(&mut stdout));
    let mut stderr = process.take_stderr().unwrap();
    let diagnostics = std::thread::spawn(move || {
        let mut text = String::new();
        stderr.read_to_string(&mut text).unwrap();
        text
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    while !process.poll().unwrap().exited && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    process.terminate_and_reap().unwrap();
    let diagnostics = diagnostics.join().unwrap();
    let html = reader
        .join()
        .unwrap()
        .unwrap_or_else(|error| panic!("{error}: {diagnostics}"))
        .unwrap();
    assert!(html.contains("Reimu"));
    assert!(html.contains("桜"));
    assert!(html.contains("<table"));
}

#[test]
fn windows_pins_granted_files_until_the_child_is_reaped() {
    let workspace = tempfile::tempdir().unwrap();
    let runtime = workspace.path().join("runtime.txt");
    std::fs::write(&runtime, "trusted runtime data").unwrap();
    assert!(
        std::fs::OpenOptions::new()
            .write(true)
            .open(&runtime)
            .is_ok()
    );
    let mut process = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec!["--probe".into()],
        policy: ProcessPolicy::Probe,
        limits: ProcessLimits::COMPILER,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![runtime.clone()],
    })
    .unwrap();
    let writable = std::fs::OpenOptions::new()
        .write(true)
        .open(&runtime)
        .is_ok();
    let moved = std::fs::rename(&runtime, workspace.path().join("replaced.txt")).is_ok();
    process.terminate_and_reap().unwrap();
    drop(process);
    assert!(
        !writable,
        "A granted file must remain immutable while the child can read it"
    );
    assert!(!moved, "A granted file must not be replaceable");
    assert!(
        std::fs::OpenOptions::new()
            .write(true)
            .open(&runtime)
            .is_ok()
    );
}

#[test]
fn windows_partial_launch_failure_and_concurrent_grants_clean_up() {
    let workspace = tempfile::tempdir().unwrap();
    // Launches elsewhere on the machine add records to the shared default folder.
    let journal = tempfile::tempdir().unwrap();
    let count = || std::fs::read_dir(journal.path()).unwrap().count();
    for (args, reads) in [
        (vec!["invalid\0argument".into()], vec![]),
        (
            vec!["--probe".into()],
            vec![workspace.path().join("missing-runtime")],
        ),
    ] {
        assert!(
            windows::spawn_with_journal(
                LaunchSpec {
                    executable: probe_path(),
                    args,
                    policy: ProcessPolicy::Probe,
                    limits: ProcessLimits::COMPILER,
                    workspace: workspace.path().to_owned(),
                    runtime_reads: reads
                },
                journal.path()
            )
            .is_err()
        );
        assert_eq!(count(), 0, "Failed launch must remove its grant journal");
    }
    let launch = || {
        windows::spawn_with_journal(
            LaunchSpec {
                executable: probe_path(),
                args: vec!["--probe".into()],
                policy: ProcessPolicy::Probe,
                limits: ProcessLimits::COMPILER,
                workspace: workspace.path().to_owned(),
                runtime_reads: vec![],
            },
            journal.path(),
        )
        .unwrap()
    };
    let mut first = launch();
    let mut second = launch();
    assert_eq!(count(), 2, "Each live launch must keep its grant journal");
    let profiles = [first.workspace().to_owned(), second.workspace().to_owned()];
    assert_eq!(finish_probe(&mut first, &input_probe())["hello"], true);
    drop(first);
    assert_eq!(finish_probe(&mut second, &input_probe())["hello"], true);
    drop(second);
    assert_eq!(count(), 0);
    assert!(profiles.iter().all(|path| !path.exists()));
}

#[test]
fn windows_enforces_the_production_committed_memory_limit() {
    let input = serde_json::json!({"operation":"memory", "bytes":ProcessLimits::COMPILER.memory_bytes + 64 * 1024 * 1024});
    assert_eq!(unconfined(&input)["allocated"], true);
    assert_eq!(confined(&input)["allocated"], false);
    let small = serde_json::json!({"operation":"memory", "bytes":32 * 1024 * 1024});
    assert_eq!(confined(&small)["allocated"], true);
}

#[test]
fn windows_enforces_cpu_limits_and_recovers_after_termination() {
    assert!(
        unconfined(&serde_json::json!({"operation":"cpu", "milliseconds":50}))["iterations"]
            .as_u64()
            .unwrap()
            > 0
    );
    for seconds in [1, ProcessLimits::COMPILER.cpu_seconds] {
        let workspace = tempfile::tempdir().unwrap();
        let mut process = spawn(LaunchSpec {
            executable: probe_path(),
            args: vec!["--probe".into()],
            policy: ProcessPolicy::Probe,
            limits: ProcessLimits {
                cpu_seconds: seconds,
                ..ProcessLimits::COMPILER
            },
            workspace: workspace.path().to_owned(),
            runtime_reads: vec![],
        })
        .unwrap();
        // The probe spins until a wall-clock deadline. It must spin longer
        // than this test waits, or a probe given little CPU exits by itself
        // before it reaches the limit.
        let spin_milliseconds = CPU_LIMIT_WAIT.as_secs() * 2000;
        let input = serde_json::json!({"operation":"cpu", "milliseconds":spin_milliseconds});
        process
            .take_stdin()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        // Both limits count CPU time: poll() stops the child at the limit
        // and the job's user-time limit is the kernel backstop. A child
        // still running past seconds + 3, the bound asserted below, or
        // when the wall-clock cap ends, was not stopped by either.
        let escaped = Duration::from_secs(seconds + 3);
        let cap = Instant::now() + CPU_LIMIT_WAIT;
        let outcome = loop {
            let outcome = process.poll().unwrap();
            if outcome.exited {
                break outcome;
            }
            if outcome.cpu_time >= escaped || Instant::now() >= cap {
                process.terminate_and_reap().unwrap();
                panic!("CPU limit did not terminate the child: {outcome:?}; limit: {seconds}s");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_ne!(outcome.exit_code, Some(0));
        assert!(outcome.cpu_time >= Duration::from_secs(seconds.saturating_sub(1)));
        assert!(
            outcome.cpu_time < Duration::from_secs(seconds + 3),
            "CPU observed: {:?}; job user-time limit: {seconds}s",
            outcome.cpu_time
        );
        process.terminate_and_reap().unwrap();
    }
    assert_eq!(confined(&input_probe())["hello"], true);
}

#[test]
#[allow(
    unsafe_code,
    reason = "grants ALL APPLICATION PACKAGES access to a file through the Win32 security API"
)]
fn windows_lpac_rejects_an_all_application_packages_grant() {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{Authorization::*, *},
        Storage::FileSystem::*,
    };
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("all-packages.txt");
    std::fs::write(&path, "visible to ordinary AppContainers").unwrap();
    let path = path.canonicalize().unwrap();
    let mut sid = [0u32; 17];
    let mut sid_size = std::mem::size_of_val(&sid) as u32;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `sid` is 68 bytes (SECURITY_MAX_SID_SIZE) and `sid_size` says so;
    // `name` is NUL-terminated; out-pointers are valid locals; `dacl` points into
    // `descriptor`, which is freed only after SetEntriesInAclW has read it.
    unsafe {
        assert_ne!(
            CreateWellKnownSid(
                WinBuiltinAnyPackageSid,
                std::ptr::null_mut(),
                sid.as_mut_ptr().cast(),
                &raw mut sid_size
            ),
            0
        );
        let mut descriptor = std::ptr::null_mut();
        let mut dacl = std::ptr::null_mut();
        assert_eq!(
            GetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut dacl,
                std::ptr::null_mut(),
                &raw mut descriptor
            ),
            0
        );
        let grant = EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_GENERIC_READ,
            grfAccessMode: GRANT_ACCESS,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: sid.as_mut_ptr().cast(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut updated = std::ptr::null_mut();
        assert_eq!(
            SetEntriesInAclW(1, &raw const grant, dacl, &raw mut updated),
            0
        );
        assert_eq!(
            SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                updated,
                std::ptr::null()
            ),
            0
        );
        LocalFree(descriptor.cast());
        LocalFree(updated.cast());
    }
    let input = serde_json::json!({"operation":"file", "path":path});
    for (policy, readable) in [
        (ProcessPolicy::AppContainerProbe, true),
        (ProcessPolicy::Probe, false),
    ] {
        let mut process = spawn(LaunchSpec {
            executable: probe_path(),
            args: vec!["--probe".into()],
            policy,
            limits: ProcessLimits::COMPILER,
            workspace: fixture.path().to_owned(),
            runtime_reads: vec![],
        })
        .unwrap();
        assert_eq!(finish_probe(&mut process, &input)["read"], readable);
    }
}
