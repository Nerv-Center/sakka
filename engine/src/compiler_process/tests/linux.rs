use super::*;

#[test]
fn linux_worker_survives_the_real_server_sandbox() {
    let project = tempfile::tempdir().unwrap();
    for mode in ["unconfined", "confined"] {
        let output = std::process::Command::new(probe_path())
            .args(["--outer-worker"])
            .arg(project.path())
            .arg(mode)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(
            result["html"]
                .as_str()
                .unwrap()
                .contains("Content survives both boundaries")
        );
    }
}

#[test]
fn linux_closes_inherited_descriptors_and_denies_unix_sockets() {
    let pair = serde_json::json!({"operation":"socket-pair"});
    assert_eq!(unconfined(&pair)["private_pair"], true);
    assert_eq!(
        confined(&pair)["private_pair"],
        false,
        "Compiler workers do not need private sockets"
    );
    let (_directory, _file, handle) = inherited_canary();
    let input = serde_json::json!({"operation":"handle", "handle":handle});
    assert_eq!(unconfined(&input)["read"], true);
    assert_eq!(confined(&input)["read"], false);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("socket");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let input = serde_json::json!({"operation":"unix-socket", "path":path});
    assert_eq!(unconfined(&input)["connected"], true);
    listener.accept().unwrap();
    assert_eq!(confined(&input)["connected"], false);
    assert!(
        matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn linux_parent_death_kills_the_worker() {
    crate::compiler_process::tests::support::kill_broker(&[]);
}

#[test]
fn linux_sets_the_kernel_cpu_limit_one_second_past_the_pool_limit() {
    let workspace = tempfile::tempdir().unwrap();
    let limits = ProcessLimits::SVG_VALIDATOR;
    let mut child = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec!["--fault-worker".into(), "wait".into()],
        policy: ProcessPolicy::Probe,
        limits,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![],
    })
    .unwrap();
    let pid = child.id();
    let table = std::fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
    let line = table
        .lines()
        .find_map(|line| line.strip_prefix("Max cpu time"))
        .unwrap();
    let backstop = (limits.cpu_seconds + 1).to_string();
    let fields: Vec<_> = line.split_whitespace().collect();
    assert_eq!(fields, [&*backstop, &*backstop, "seconds"]);
    child.terminate_and_reap().unwrap();
    assert!(!process_exists(pid));
}

#[test]
fn linux_enforces_the_production_cpu_limit_and_recovers() {
    let workspace = tempfile::tempdir().unwrap();
    let limits = ProcessLimits::COMPILER;
    let mut child = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec!["--probe".into()],
        policy: ProcessPolicy::Probe,
        limits,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![],
    })
    .unwrap();
    // The probe spins until a wall-clock deadline. It must spin longer
    // than this test waits, or a probe given little CPU exits by itself
    // before it reaches the limit.
    let spin_milliseconds = CPU_LIMIT_WAIT.as_secs() * 2000;
    let input = serde_json::json!({"operation":"cpu", "milliseconds":spin_milliseconds});
    let mut stdin = child.take_stdin().unwrap();
    stdin.write_all(input.to_string().as_bytes()).unwrap();
    drop(stdin);
    // Both limits count CPU time: poll() stops the worker at cpu_seconds
    // and the kernel one second later. A worker still running past both,
    // or when the wall-clock cap ends, was not stopped by either.
    let escaped = Duration::from_secs(limits.cpu_seconds + 2);
    let cap = Instant::now() + CPU_LIMIT_WAIT;
    let observation = loop {
        let observation = child.poll().unwrap();
        if observation.exited {
            break observation;
        }
        if observation.cpu_time >= escaped || Instant::now() >= cap {
            child.terminate_and_reap().unwrap();
            panic!("CPU limit did not terminate worker: {observation:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_ne!(observation.exit_code, Some(0));
    assert!(
        observation.cpu_time >= Duration::from_secs(19),
        "{observation:?}"
    );
    assert!(
        observation.cpu_time < Duration::from_secs(22),
        "{observation:?}"
    );
    drop(child);
    assert_eq!(confined(&input_probe())["hello"], true);
}
use crate::compiler_process::tests::support::*;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

#[test]
fn linux_lsp_cannot_send_from_a_pair_to_an_external_datagram_socket() {
    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("receiver");
    let receiver = std::os::unix::net::UnixDatagram::bind(&socket).unwrap();
    receiver
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let body =
        serde_json::json!({"params":{"probe":"external-datagram","path":socket}}).to_string();
    let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
    let mut control = std::process::Command::new(probe_path())
        .arg("lsp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    control
        .stdin
        .take()
        .unwrap()
        .write_all(frame.as_bytes())
        .unwrap();
    assert!(control.wait_with_output().unwrap().status.success());
    let mut bytes = [0; 32];
    let received = receiver.recv(&mut bytes).unwrap();
    assert_eq!(&bytes[..received], b"external IPC");
    receiver.set_nonblocking(true).unwrap();

    let workspace = tempfile::tempdir().unwrap();
    let mut child = spawn(LaunchSpec {
        executable: probe_path(),
        args: vec!["lsp".into()],
        policy: ProcessPolicy::LanguageServer,
        limits: ProcessLimits::LANGUAGE_SERVER,
        workspace: workspace.path().to_owned(),
        runtime_reads: vec![],
    })
    .unwrap();
    child
        .take_stdin()
        .unwrap()
        .write_all(frame.as_bytes())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !child.poll().unwrap().exited && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    child.terminate_and_reap().unwrap();
    let mut output = String::new();
    child
        .take_stdout()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    assert!(output.contains("\"sent\":false"), "{output}");
    assert!(
        matches!(receiver.recv(&mut bytes), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn linux_starts_valid_code_and_denies_protected_files() {
    assert_eq!(unconfined(&input_probe())["hello"], true);
    assert_eq!(confined(&input_probe())["hello"], true);
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("private.txt");
    std::fs::write(&path, "private data").unwrap();
    let input = serde_json::json!({"operation":"file", "path":path});
    assert_eq!(unconfined(&input)["read"], true);
    assert_eq!(unconfined(&input)["write"], true);
    assert_eq!(confined(&input)["read"], false);
    assert_eq!(confined(&input)["write"], false);
    let input = serde_json::json!({"operation":"write", "path":fixture.path().join("new.txt")});
    assert_eq!(unconfined(&input)["write"], true);
    assert_eq!(confined(&input)["write"], false);
}

#[test]
fn linux_denies_network_and_child_processes() {
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    // TCP and UDP have independent port allocations and reservations.
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let input = serde_json::json!({
        "operation": "network",
        "tcp_address": tcp.local_addr().unwrap().to_string(),
        "udp_address": udp.local_addr().unwrap().to_string(),
    });
    let control = unconfined(&input);
    assert_eq!(control["tcp"], true, "{control}");
    assert_eq!(control["udp"], true, "{control}");
    tcp.accept().unwrap();
    tcp.set_nonblocking(true).unwrap();
    udp.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    udp.recv_from(&mut [0; 16]).unwrap();
    udp.set_nonblocking(true).unwrap();
    let negative = confined(&input);
    assert_eq!(negative["tcp"], false);
    assert_eq!(negative["udp"], false);
    assert_eq!(negative["tcp_error_code"], libc::EPERM, "{negative}");
    assert_eq!(negative["udp_error_code"], libc::EPERM, "{negative}");
    assert!(matches!(tcp.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
    assert!(
        matches!(udp.recv_from(&mut [0; 16]), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
    drop((tcp, udp));
    let input = serde_json::json!({"operation":"child"});
    assert_eq!(unconfined(&input)["child"], true);
    assert_eq!(confined(&input)["child"], false);
}

#[test]
fn linux_enforces_the_production_address_space_limit() {
    let input = serde_json::json!({"operation":"memory", "bytes":ProcessLimits::COMPILER.memory_bytes + 64 * 1024 * 1024});
    assert_eq!(unconfined(&input)["allocated"], true);
    assert_eq!(confined(&input)["allocated"], false);
    assert_eq!(
        confined(&serde_json::json!({"operation":"memory", "bytes":32 * 1024 * 1024}))["allocated"],
        true
    );
}

#[test]
fn linux_compiles_real_typst_with_yaml_and_helpers() {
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
    let output =
        std::thread::spawn(move || crate::compiler_process::protocol::read_response(&mut stdout));
    let mut stderr = process.take_stderr().unwrap();
    let errors = std::thread::spawn(move || {
        let mut output = String::new();
        stderr.read_to_string(&mut output).unwrap();
        output
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    while !process.poll().unwrap().exited && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    process.terminate_and_reap().unwrap();
    let errors = errors.join().unwrap();
    let html = output
        .join()
        .unwrap()
        .unwrap_or_else(|error| panic!("{error}: {errors}"))
        .unwrap();
    assert!(html.contains("Reimu"));
    assert!(html.contains("桜"));
    assert!(html.contains("<table"));
}
