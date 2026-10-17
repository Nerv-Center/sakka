//! Faults for the non-shipped language-server transport probe.
use std::io::{BufRead, Read, Write};

pub fn run() {
    let mut input = std::io::BufReader::new(std::io::stdin().lock());
    let mut line = String::new();
    input.read_line(&mut line).unwrap();
    let length: usize = line
        .trim()
        .strip_prefix("Content-Length: ")
        .unwrap()
        .parse()
        .unwrap();
    assert!(length <= 4 * 1024 * 1024);
    line.clear();
    input.read_line(&mut line).unwrap();
    assert_eq!(line, "\r\n");
    let mut body = vec![0; length];
    input.read_exact(&mut body).unwrap();
    let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
    match request["params"]["probe"].as_str().unwrap() {
        #[cfg(target_os = "linux")]
        "external-datagram" => {
            let sent = std::os::unix::net::UnixDatagram::pair()
                .and_then(|(sender, _peer)| {
                    sender.send_to(b"external IPC", request["params"]["path"].as_str().unwrap())
                })
                .is_ok();
            let response = serde_json::json!({"sent":sent}).to_string();
            write!(
                std::io::stdout().lock(),
                "Content-Length: {}\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        }
        "wait" => loop {
            std::thread::sleep(std::time::Duration::from_millis(20));
        },
        "cpu" => loop {
            std::hint::black_box(2u64.wrapping_mul(3));
        },
        "memory" => {
            // Keep every allocation alive and touch each page. This must die
            // within the production process limit, without exhausting the host.
            let mut blocks = Vec::new();
            loop {
                let mut block = Vec::new();
                if block.try_reserve_exact(16 * 1024 * 1024).is_err() {
                    std::process::exit(42);
                }
                block.resize(16 * 1024 * 1024, 0u8);
                for page in block.chunks_mut(4096) {
                    page[0] = std::hint::black_box(1);
                }
                blocks.push(block);
                std::hint::black_box(&blocks);
            }
        }
        "stderr" => loop {
            std::io::stderr().write_all(&[b'x'; 8192]).unwrap();
        },
        "header" => {
            std::io::stdout().write_all(&[b'x'; 8193]).unwrap();
        }
        "oversize" => {
            std::io::stdout()
                .write_all(b"Content-Length: 4194305\r\n\r\n")
                .unwrap();
        }
        "truncated" => {
            std::io::stdout()
                .write_all(b"Content-Length: 10\r\n\r\nx")
                .unwrap();
        }
        "flood" => loop {
            std::io::stdout()
                .write_all(b"Content-Length: 2\r\n\r\n{}")
                .unwrap();
        },
        "healthy" => {
            let response = serde_json::json!({"jsonrpc":"2.0","id":request["id"],"result":{"capabilities":{}}}).to_string();
            write!(
                std::io::stdout().lock(),
                "Content-Length: {}\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
            std::io::stdout().flush().unwrap();
            std::io::copy(&mut input, &mut std::io::sink()).unwrap();
        }
        _ => panic!("Unknown LSP probe"),
    }
}
