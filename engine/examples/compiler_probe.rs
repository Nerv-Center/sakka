//! Non-shipped process fixtures for compiler isolation and build hooks.

#![allow(
    clippy::unwrap_used,
    reason = "probe code; a failed setup should abort the probe"
)]

#[path = "compiler_probe/build_hook.rs"]
mod build_hook;
#[path = "compiler_probe/lsp.rs"]
mod compiler_probe_lsp;
#[path = "../src/compiler_process/mod.rs"]
// This non-shipped harness exercises only selected parts of the production module.
#[allow(
    dead_code,
    unused_imports,
    reason = "the probe compiles the whole compiler_process module but uses only part of it"
)]
mod compiler_process;
#[path = "compiler_probe/measure.rs"]
mod measure;
#[cfg(target_os = "linux")]
#[path = "../src/sandbox.rs"]
mod sandbox;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--build-hook") {
        build_hook::run();
        return;
    }
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--outer-worker") {
        let project = std::path::PathBuf::from(std::env::args_os().nth(2).unwrap());
        if std::env::args().nth(3).as_deref() != Some("unconfined") {
            sandbox::apply(&project, 0, &[std::env::current_exe().unwrap()]).unwrap();
        }
        let result = compiler_process::supervisor::shared().compile(
            compiler_process::CompileRequest {
                data: vec![],
                body: "= Sandbox stacking\n\nContent survives both boundaries.".into(),
                modules: vec![],
                spoiler_labels_json: "{}".into(),
                media_base: "/media".into(),
            },
            compiler_process::supervisor::CancelSignal::default(),
        );
        println!(
            "{}",
            serde_json::json!({"html":result.as_ref().ok(), "error":result.as_ref().err().map(ToString::to_string)})
        );
        if result.is_err() {
            std::process::exit(1);
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("lsp") {
        compiler_probe_lsp::run();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--broker") {
        broker();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--fault-worker") {
        fault_worker(&std::env::args().nth(2).unwrap());
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--noop") {
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--probe") {
        probe();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--measure") {
        measure::measure();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--write-request") {
        measure::write_request(&std::env::args().nth(2).unwrap(), &raster_path());
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--confined") {
        measure::confined(&std::env::args().nth(2).unwrap(), &raster_path());
        return;
    }
    if let Some(result) =
        compiler_process::worker::dispatch_worker(&std::env::args_os().collect::<Vec<_>>())
    {
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    eprintln!("Select an explicitly implemented compiler probe operation.");
    std::process::exit(2);
}

fn raster_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::args_os().nth(3).unwrap())
}

fn broker() {
    use std::io::Write;
    let workspace = std::path::PathBuf::from(std::env::args_os().nth(2).unwrap());
    let spec = compiler_process::os::LaunchSpec {
        executable: std::env::current_exe().unwrap(),
        args: vec![compiler_process::worker::WORKER_ARGUMENT.into()],
        policy: compiler_process::ProcessPolicy::Compiler,
        limits: compiler_process::ProcessLimits::COMPILER,
        workspace,
        runtime_reads: vec![],
    };
    // On Windows the third argument names the folder for the recovery record.
    #[cfg(windows)]
    let process = compiler_process::os::windows::spawn_with_journal(
        spec,
        std::path::Path::new(&std::env::args_os().nth(3).unwrap()),
    )
    .unwrap();
    #[cfg(not(windows))]
    let process = compiler_process::os::spawn(spec).unwrap();
    #[cfg(windows)]
    let profile = process.workspace();
    #[cfg(not(windows))]
    let profile = "";
    println!(
        "{}",
        serde_json::json!({"pid":process.id(), "profile":profile})
    );
    std::io::stdout().flush().unwrap();
    // Retain stdin and every process resource until the harness kills us.
    loop {
        std::hint::black_box(&process);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

fn fault_worker(operation: &str) {
    use std::io::Write;
    match operation {
        "wait" => loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        },
        "crash" => std::process::exit(23),
        "panic" => panic!("intentional worker panic"),
        "stdout-flood" => {
            let mut output = std::io::stdout().lock();
            loop {
                output.write_all(&[b'x'; 8192]).unwrap();
            }
        }
        "stderr-flood" => {
            let mut output = std::io::stderr().lock();
            loop {
                output.write_all(&[b'x'; 8192]).unwrap();
            }
        }
        "truncated" => {
            std::io::stdout().write_all(b"SAKKAR01").unwrap();
        }
        "unsafe-html" => {
            compiler_process::protocol::read_request(&mut std::io::stdin().lock()).unwrap();
            compiler_process::protocol::write_response(
                &mut std::io::stdout().lock(),
                &Ok("<p>Safe</p><script>bad()</script><img src='x' onerror='bad()'>".into()),
            )
            .unwrap();
        }
        "expanding-html" => {
            compiler_process::protocol::read_request(&mut std::io::stdin().lock()).unwrap();
            let html = "&".repeat(compiler_process::MAX_HTML_BYTES / 4);
            compiler_process::protocol::write_response(&mut std::io::stdout().lock(), &Ok(html))
                .unwrap();
        }
        "card-not-png" => {
            compiler_process::protocol::read_worker_request(&mut std::io::stdin().lock()).unwrap();
            compiler_process::raster::write_card_outcome(
                &mut std::io::stdout().lock(),
                &compiler_process::raster::CardOutcome::Drawn {
                    png: b"<svg></svg>".to_vec(),
                    warning: None,
                },
            )
            .unwrap();
        }
        #[cfg(feature = "serve")]
        "webp-not-webp" => {
            compiler_process::protocol::read_worker_request(&mut std::io::stdin().lock()).unwrap();
            compiler_process::raster::write_webp_outcome(
                &mut std::io::stdout().lock(),
                &compiler_process::raster::WebpOutcome::Variant(b"<html></html>".to_vec()),
            )
            .unwrap();
        }
        "spin" => loop {
            std::hint::black_box(0u64);
        },
        "stack-overflow" => {
            std::hint::black_box(recurse(0));
        }
        _ => panic!("Unknown fault operation"),
    }
}

// The frame stays live across the call, so this cannot become a loop.
#[allow(
    unconditional_recursion,
    reason = "overflows the stack on purpose for the stack fault probe"
)]
fn recurse(depth: u64) -> u64 {
    let frame = std::hint::black_box([depth; 64]);
    recurse(frame[0] + 1) + std::hint::black_box(frame[63])
}

fn probe() {
    use std::io::Read;
    let mut text = String::new();
    std::io::stdin()
        .take(65536)
        .read_to_string(&mut text)
        .unwrap();
    let input: serde_json::Value = serde_json::from_str(&text).unwrap();
    let result = match input["operation"].as_str().unwrap() {
        "hello" => {
            serde_json::json!({"hello":true,"username":std::env::var_os("USERNAME").is_some(), "appcontainer":appcontainer()})
        }
        #[cfg(target_os = "linux")]
        "socket-pair" => {
            use std::io::Write;
            let result = std::os::unix::net::UnixStream::pair().and_then(|(mut a, mut b)| {
                a.write_all(b"private")?;
                let mut bytes = [0; 7];
                b.read_exact(&mut bytes)?;
                Ok(bytes == *b"private")
            });
            serde_json::json!({"private_pair": result.unwrap_or(false)})
        }
        "file" => {
            let path = input["path"].as_str().unwrap();
            serde_json::json!({"read":std::fs::read(path).is_ok(), "write":std::fs::OpenOptions::new().write(true).open(path).is_ok()})
        }
        "write" => {
            serde_json::json!({"write":std::fs::write(input["path"].as_str().unwrap(), "probe").is_ok()})
        }
        #[cfg(windows)]
        "registry" => serde_json::json!({"write":registry_write(input["key"].as_str().unwrap())}),
        "network" => {
            let initialized = network_init();
            if initialized != 0 {
                println!(
                    "{}",
                    serde_json::json!({"tcp":false,"udp":false,"network_init_error":initialized,"appcontainer":appcontainer()})
                );
                return;
            }
            let tcp_address: std::net::SocketAddr =
                input["tcp_address"].as_str().unwrap().parse().unwrap();
            let udp_address: std::net::SocketAddr =
                input["udp_address"].as_str().unwrap().parse().unwrap();
            let tcp = std::net::TcpStream::connect_timeout(
                &tcp_address,
                // The positive control must tolerate normal TCP retransmission.
                // Denial is checked by OS error code, never by this deadline.
                std::time::Duration::from_secs(5),
            );
            let (udp, udp_socket) = match std::net::UdpSocket::bind("127.0.0.1:0") {
                Ok(socket) => (socket.send_to(b"probe", udp_address), Some(socket)),
                Err(error) => (Err(error), None),
            };
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(udp_socket);
            serde_json::json!({
                "appcontainer": appcontainer(),
                "tcp": tcp.is_ok(), "tcp_error": tcp.as_ref().err().map(ToString::to_string),
                "tcp_error_code": tcp.as_ref().err().and_then(std::io::Error::raw_os_error),
                "udp": udp.is_ok(), "udp_error": udp.as_ref().err().map(ToString::to_string),
                "udp_error_code": udp.as_ref().err().and_then(std::io::Error::raw_os_error),
            })
        }
        "child" => {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--noop")
                .status();
            serde_json::json!({"child":child.is_ok_and(|status| status.success())})
        }
        "memory" => {
            serde_json::json!({"allocated":allocate_memory(input["bytes"].as_u64().unwrap() as usize)})
        }
        "handle" => {
            serde_json::json!({"read":read_inherited_handle(input["handle"].as_u64().unwrap())})
        }
        "other-process" => {
            serde_json::json!({"access":open_other_process(input["pid"].as_u64().unwrap() as u32)})
        }
        #[cfg(target_os = "linux")]
        "unix-socket" => {
            serde_json::json!({"connected":std::os::unix::net::UnixStream::connect(input["path"].as_str().unwrap()).is_ok()})
        }
        "cpu" => {
            let deadline = std::time::Instant::now()
                + std::time::Duration::from_millis(input["milliseconds"].as_u64().unwrap());
            let mut count = 0u64;
            while std::time::Instant::now() < deadline {
                for _ in 0..10000 {
                    count = std::hint::black_box(count.wrapping_add(1));
                }
            }
            serde_json::json!({"iterations":count})
        }
        operation => panic!("Unknown probe: {operation}"),
    };
    println!("{result}");
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "reads an inherited Win32 file handle through windows-sys"
)]
fn read_inherited_handle(handle: u64) -> bool {
    use std::io::{Read, Seek};
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let handle = handle as usize as windows_sys::Win32::Foundation::HANDLE;
    // SAFETY: the handle is used only after it is found open in this
    // single-threaded probe's handle table, and ManuallyDrop keeps the File from
    // closing a handle it does not own.
    unsafe {
        // Under LPAC, querying an invalid handle can raise STATUS_INVALID_HANDLE
        // instead of returning an error. Inspect our own table first, so a
        // successful denial cannot be confused with a crashed test process.
        if !handle_present(handle) {
            return false;
        }
        if GetFileType(handle) != FILE_TYPE_DISK {
            return false;
        }
        let mut file = std::mem::ManuallyDrop::new(std::fs::File::from_raw_handle(handle));
        let mut text = String::new();
        file.rewind().is_ok()
            && (&mut *file).take(128).read_to_string(&mut text).is_ok()
            && text == "inherited canary"
    }
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "walks this process's handle table with the Win32 process snapshot API"
)]
fn handle_present(handle: windows_sys::Win32::Foundation::HANDLE) -> bool {
    use windows_sys::Win32::{
        Foundation::ERROR_NO_MORE_ITEMS,
        System::{Diagnostics::ProcessSnapshotting::*, Threading::GetCurrentProcess},
    };
    // SAFETY: out-parameters are live locals, each walk writes at most
    // size_of_val(&entry) bytes into entry, and the marker and snapshot are each
    // freed once after their last use.
    unsafe {
        let process = GetCurrentProcess();
        let mut snapshot = std::ptr::null_mut();
        assert_eq!(
            PssCaptureSnapshot(process, PSS_CAPTURE_HANDLES, 0, &raw mut snapshot),
            0
        );
        let mut marker = std::ptr::null_mut();
        let status = PssWalkMarkerCreate(std::ptr::null(), &raw mut marker);
        if status != 0 {
            PssFreeSnapshot(process, snapshot);
            panic!("Handle walk setup failed: {status}");
        }
        let mut found = false;
        let mut status = 0;
        for _ in 0..4096 {
            let mut entry = PSS_HANDLE_ENTRY::default();
            status = PssWalkSnapshot(
                snapshot,
                PSS_WALK_HANDLES,
                marker,
                (&raw mut entry).cast(),
                std::mem::size_of_val(&entry) as u32,
            );
            if status != 0 {
                break;
            }
            if entry.Handle == handle {
                found = true;
                break;
            }
        }
        PssWalkMarkerFree(marker);
        PssFreeSnapshot(process, snapshot);
        assert!(
            found || status == ERROR_NO_MORE_ITEMS,
            "Handle enumeration failed or exceeded its bound: {status}"
        );
        found
    }
}
#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "reads an inherited file descriptor with pread(2)"
)]
fn read_inherited_handle(handle: u64) -> bool {
    let mut bytes = [0; 128];
    // SAFETY: the buffer is valid for bytes.len() bytes; an invalid descriptor
    // only makes pread fail with EBADF.
    let count = unsafe { libc::pread(handle as i32, bytes.as_mut_ptr().cast(), bytes.len(), 0) };
    count == 16 && &bytes[..16] == b"inherited canary"
}
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "opens another process with OpenProcess and closes the handle"
)]
fn open_other_process(pid: u32) -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    // SAFETY: OpenProcess takes no pointers, and a non-null handle it returns is
    // owned here and closed exactly once.
    unsafe {
        let handle = OpenProcess(PROCESS_VM_READ | PROCESS_DUP_HANDLE, 0, pid);
        if handle.is_null() {
            false
        } else {
            CloseHandle(handle);
            true
        }
    }
}
#[cfg(target_os = "linux")]
fn open_other_process(pid: u32) -> bool {
    // Reading proc memory requires authority over the target. No ptrace
    // attachment or signal is used, so the positive control cannot stop it.
    std::fs::File::open(format!("/proc/{pid}/mem")).is_ok()
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "queries this process's token with OpenProcessToken and GetTokenInformation"
)]
fn appcontainer() -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle, Security::*, System::Threading::*};
    let mut token = std::ptr::null_mut();
    // SAFETY: this probe inspects its own token and owns the returned token
    // handle, closing it once; TokenIsAppContainer writes one DWORD into the
    // 4-byte value, and the out-parameters are live locals.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) == 0 {
            return false;
        }
        let mut value = 0u32;
        let mut length = 0;
        let result = GetTokenInformation(
            token,
            TokenIsAppContainer,
            (&raw mut value).cast(),
            4,
            &raw mut length,
        );
        CloseHandle(token);
        result != 0 && value != 0
    }
}

#[cfg(not(windows))]
fn appcontainer() -> bool {
    false
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "calls WSAStartup to record a native network denial"
)]
fn network_init() -> i32 {
    use windows_sys::Win32::Networking::WinSock::*;
    let mut data = WSADATA::default();
    // Rust's network initialization panics on WSAStartup failure. Record the
    // native denial instead, without changing the worker's capabilities.
    // SAFETY: data is a live WSADATA for WSAStartup to fill.
    unsafe { WSAStartup(0x0202, &raw mut data) }
}

#[cfg(not(windows))]
fn network_init() -> i32 {
    0
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "commits and releases memory with VirtualAlloc and VirtualFree"
)]
fn allocate_memory(bytes: usize) -> bool {
    use windows_sys::Win32::System::Memory::*;
    // Reserve committed address space without touching a gigabyte of RAM.
    // Windows job limits account committed bytes, not resident pages.
    // SAFETY: the region is never accessed, and MEM_RELEASE with size 0 frees
    // the whole allocation at the base address VirtualAlloc returned.
    unsafe {
        let memory = VirtualAlloc(
            std::ptr::null(),
            bytes,
            MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE,
        );
        if memory.is_null() {
            return false;
        }
        assert_ne!(VirtualFree(memory, 0, MEM_RELEASE), 0);
        true
    }
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "creates and writes a volatile registry key through the Win32 registry API"
)]
fn registry_write(path: &str) -> bool {
    use windows_sys::Win32::System::Registry::*;
    assert!(path.starts_with("Software\\SakkaIsolationTest-"));
    let name: Vec<_> = path.encode_utf16().chain(Some(0)).collect();
    let value: Vec<_> = "Canary".encode_utf16().chain(Some(0)).collect();
    let mut key = std::ptr::null_mut();
    // A volatile, uniquely named test key; the parent owns exact cleanup.
    // SAFETY: name and value are NUL-terminated UTF-16 that outlive the calls,
    // the 4-byte data temporary lives to the end of its statement, optional
    // arguments are null, and the opened key is closed once.
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            std::ptr::null_mut(),
            REG_OPTION_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &raw mut key,
            std::ptr::null_mut(),
        ) != 0
        {
            return false;
        }
        let result = RegSetValueExW(
            key,
            value.as_ptr(),
            0,
            REG_DWORD,
            1u32.to_le_bytes().as_ptr(),
            4,
        );
        RegCloseKey(key);
        result == 0
    }
}

#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "maps and unmaps anonymous memory with mmap(2) and munmap(2)"
)]
fn allocate_memory(bytes: usize) -> bool {
    // SAFETY: a fresh anonymous mapping is never accessed and is unmapped once
    // with the same address and length.
    unsafe {
        let memory = libc::mmap(
            std::ptr::null_mut(),
            bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if memory == libc::MAP_FAILED {
            return false;
        }
        assert_eq!(libc::munmap(memory, bytes), 0);
        true
    }
}
