#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use super::*;
use std::{
    collections::VecDeque,
    io::{self, Cursor},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

struct FixedDns {
    answers: Vec<IpAddr>,
    calls: AtomicUsize,
}
impl Dns for FixedDns {
    fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, FetchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.answers.clone())
    }
}
struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
struct FixtureHttp {
    responses: Mutex<VecDeque<Response>>,
    pins: Mutex<Vec<SocketAddr>>,
}
impl Http for FixtureHttp {
    fn get(&self, _: &Url, pinned: SocketAddr, _: Duration) -> Result<Response, FetchError> {
        self.pins.lock().unwrap().push(pinned);
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or(FetchError::Transport)
    }
}
fn response(status: u16, content_type: &str, body: impl Read + Send + 'static) -> Response {
    Response {
        status,
        headers: vec![("content-type".into(), content_type.into())],
        body: Box::new(body),
    }
}
fn fixture(
    answers: &[&str],
    responses: Vec<Response>,
) -> (FetchContext, Arc<FixedDns>, Arc<FixtureHttp>) {
    let dns = Arc::new(FixedDns {
        answers: answers.iter().map(|s| s.parse().unwrap()).collect(),
        calls: AtomicUsize::new(0),
    });
    let http = Arc::new(FixtureHttp {
        responses: Mutex::new(responses.into()),
        pins: Mutex::new(vec![]),
    });
    (
        FetchContext {
            dns: dns.clone(),
            http: http.clone(),
            clock: Arc::new(SystemClock),
            requests: Arc::new(Semaphore::new(1)),
            dns_jobs: Arc::new(Semaphore::new(1)),
        },
        dns,
        http,
    )
}
#[tokio::test]
async fn valid_strings_are_unchanged_and_dns_is_used_once() {
    let bytes = "0012,=SUM(A1),2026-01-01,9007199254740993,é\r\n"
        .as_bytes()
        .to_vec();
    let (context, dns, http) = fixture(
        &["8.8.8.8"],
        vec![response(
            200,
            "text/csv; charset=UTF-8",
            Cursor::new(bytes.clone()),
        )],
    );
    assert_eq!(
        download_table(
            &context,
            "https://example.com/secret?token=private",
            TableFormat::Csv
        )
        .await
        .unwrap(),
        bytes
    );
    assert_eq!(dns.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *http.pins.lock().unwrap(),
        vec!["8.8.8.8:443".parse().unwrap()]
    );
}
#[tokio::test]
async fn private_mixed_mapped_and_excess_dns_answers_never_reach_http() {
    for answers in [
        vec!["10.1.2.3"],
        vec!["169.254.169.254"],
        vec!["::ffff:8.8.8.8"],
        vec!["8.8.8.8", "127.0.0.1"],
        vec!["8.8.8.8"; 17],
    ] {
        let (context, _, http) = fixture(&answers, vec![]);
        assert_eq!(
            download_table(&context, "https://example.com/secret", TableFormat::Csv)
                .await
                .unwrap_err(),
            FetchError::Invalid
        );
        assert!(http.pins.lock().unwrap().is_empty());
    }
}
#[tokio::test]
async fn redirects_are_rejected_without_a_second_request() {
    let (context, _, http) = fixture(
        &["8.8.8.8"],
        vec![
            response(302, "text/csv", Cursor::new(vec![])),
            response(200, "text/csv", Cursor::new(b"secret")),
        ],
    );
    assert_eq!(
        download_table(&context, "https://example.com/secret", TableFormat::Csv)
            .await
            .unwrap_err(),
        FetchError::Invalid
    );
    assert_eq!(http.pins.lock().unwrap().len(), 1);
}
#[tokio::test]
async fn decoded_stream_limit_does_not_trust_content_length() {
    let mut data = response(
        200,
        "text/csv",
        io::repeat(b'x').take((MAX_BYTES + 1) as u64),
    );
    data.headers.push(("content-length".into(), "1".into()));
    let (context, _, _) = fixture(&["8.8.8.8"], vec![data]);
    assert_eq!(
        download_table(&context, "https://example.com/data", TableFormat::Csv)
            .await
            .unwrap_err(),
        FetchError::Limit
    );
}
#[tokio::test]
async fn invalid_utf8_mime_and_charset_fail_without_leaking_endpoint() {
    for (mime, bytes, format) in [
        ("text/csv", vec![0xff], TableFormat::Csv),
        ("text/html", b"secret".to_vec(), TableFormat::Csv),
        ("application/json", b"[]".to_vec(), TableFormat::Csv),
        ("text/csv; charset=latin1", vec![b'x'], TableFormat::Csv),
        (
            "text/csv; charset=utf-8; charset=latin1",
            vec![b'x'],
            TableFormat::Csv,
        ),
    ] {
        let (context, _, _) = fixture(&["8.8.8.8"], vec![response(200, mime, Cursor::new(bytes))]);
        let error = download_table(
            &context,
            "https://example.com/password?token=secret",
            format,
        )
        .await
        .unwrap_err();
        assert_eq!(error, FetchError::Invalid);
        assert!(!error.to_string().contains("secret"));
        assert!(!format!("{error:?}").contains("password"));
    }
}

struct Gate {
    entered: tokio::sync::Notify,
    open: (Mutex<bool>, std::sync::Condvar),
}
impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: tokio::sync::Notify::new(),
            open: (Mutex::new(false), std::sync::Condvar::new()),
        })
    }
    fn wait(&self) {
        self.entered.notify_one();
        let (lock, condition) = &self.open;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = condition.wait(open).unwrap();
        }
    }
    fn release(&self) {
        *self.open.0.lock().unwrap() = true;
        self.open.1.notify_all();
    }
}
struct BlockedBody(Arc<Gate>);
impl Read for BlockedBody {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        self.0.wait();
        Ok(0)
    }
}
#[tokio::test]
async fn cancelled_wait_keeps_http_capacity_until_blocking_job_exits() {
    let gate = Gate::new();
    let (context, _, _) = fixture(
        &["8.8.8.8"],
        vec![response(200, "text/csv", BlockedBody(gate.clone()))],
    );
    let worker_context = context.clone();
    let worker = tokio::spawn(async move {
        download_table(
            &worker_context,
            "https://example.com/data",
            TableFormat::Csv,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, gate.entered.notified())
        .await
        .unwrap();
    worker.abort();
    let _ = worker.await;
    let available = context.requests.available_permits();
    let result = download_table(&context, "https://example.com/data", TableFormat::Csv).await;
    gate.release();
    assert_eq!(available, 0);
    assert_eq!(result.unwrap_err(), FetchError::Unavailable);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while context.requests.available_permits() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}
struct BlockedDns(Arc<Gate>);
impl Dns for BlockedDns {
    fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, FetchError> {
        self.0.wait();
        Ok(vec!["8.8.8.8".parse().unwrap()])
    }
}
#[tokio::test]
async fn cancelled_dns_wait_keeps_dns_capacity_until_os_job_exits() {
    let gate = Gate::new();
    let (mut context, _, _) = fixture(&["8.8.8.8"], vec![]);
    context.dns = Arc::new(BlockedDns(gate.clone()));
    let worker_context = context.clone();
    let worker = tokio::spawn(async move {
        download_table(
            &worker_context,
            "https://example.com/data",
            TableFormat::Csv,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, gate.entered.notified())
        .await
        .unwrap();
    worker.abort();
    let _ = worker.await;
    let available = context.dns_jobs.available_permits();
    let result = download_table(&context, "https://example.com/data", TableFormat::Csv).await;
    gate.release();
    assert_eq!(available, 0);
    assert_eq!(result.unwrap_err(), FetchError::Unavailable);
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while context.dns_jobs.available_permits() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn supported_formats_and_exact_decoded_limit_succeed() {
    for (format, mime) in [
        (TableFormat::Csv, "text/csv"),
        (TableFormat::Tsv, "text/tab-separated-values"),
        (TableFormat::Json, "application/json"),
    ] {
        let (context, _, _) = fixture(
            &["8.8.8.8"],
            vec![response(200, mime, Cursor::new(vec![b'a'; MAX_BYTES]))],
        );
        assert_eq!(
            download_table(&context, "https://example.com/data", format)
                .await
                .unwrap()
                .len(),
            MAX_BYTES
        );
    }
}
#[tokio::test]
async fn header_and_wire_budgets_reject_before_payload_is_read() {
    let mut oversized = response(200, "text/csv", Cursor::new(b"x"));
    oversized
        .headers
        .push(("x-padding".into(), "x".repeat(MAX_HEADERS)));
    let mut too_long = response(200, "text/csv", Cursor::new(b"x"));
    too_long
        .headers
        .push(("content-length".into(), (MAX_BYTES + 1).to_string()));
    for data in [oversized, too_long] {
        let (context, _, _) = fixture(&["8.8.8.8"], vec![data]);
        assert_eq!(
            download_table(&context, "https://example.com/data", TableFormat::Csv)
                .await
                .unwrap_err(),
            FetchError::Limit
        );
    }
}

struct StepClock {
    base: Instant,
    seconds: AtomicUsize,
}
impl Clock for StepClock {
    fn now(&self) -> Instant {
        self.base + Duration::from_secs(self.seconds.fetch_add(2, Ordering::SeqCst) as u64)
    }
}
#[tokio::test]
async fn total_deadline_includes_dns_and_stream_processing() {
    let (mut context, _, _) = fixture(
        &["8.8.8.8"],
        vec![response(200, "text/csv", io::repeat(b'x').take(100000))],
    );
    context.clock = Arc::new(StepClock {
        base: Instant::now(),
        seconds: AtomicUsize::new(0),
    });
    assert_eq!(
        download_table(&context, "https://example.com/data", TableFormat::Csv)
            .await
            .unwrap_err(),
        FetchError::Transport
    );
}
#[tokio::test]
async fn literals_skip_dns_and_mismatched_formats_are_rejected() {
    let (context, dns, http) = fixture(
        &["127.0.0.1"],
        vec![response(200, "application/json", Cursor::new(b"[]"))],
    );
    assert_eq!(
        download_table(&context, "https://8.8.8.8/data", TableFormat::Json)
            .await
            .unwrap(),
        b"[]"
    );
    assert_eq!(dns.calls.load(Ordering::SeqCst), 0);
    assert_eq!(http.pins.lock().unwrap()[0], "8.8.8.8:443".parse().unwrap());
}

#[test]
fn production_contexts_share_limits_and_errors_have_stable_codes() {
    let first = FetchContext::default();
    let second = FetchContext::default();
    assert!(Arc::ptr_eq(&first.requests, &second.requests));
    assert!(Arc::ptr_eq(&first.dns_jobs, &second.dns_jobs));
    assert_eq!(first.requests.available_permits(), MAX_JOBS);
    for (error, code) in [
        (FetchError::Invalid, "invalid"),
        (FetchError::Limit, "limit"),
        (FetchError::Transport, "transport"),
        (FetchError::Unavailable, "unavailable"),
    ] {
        assert_eq!(error.code(), code);
    }
    let config = http_config(TOTAL_TIMEOUT);
    assert!(config.https_only());
    assert!(config.proxy().is_none());
    assert_eq!(config.max_redirects(), 0);
    assert_eq!(config.max_response_header_size(), MAX_HEADERS);
}

use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, LazyBuffers, Transport};
#[derive(Debug)]
struct WireConnector {
    wire: Arc<Vec<u8>>,
    requests: Arc<AtomicUsize>,
}
impl Connector for WireConnector {
    type Out = WireTransport;
    fn connect(
        &self,
        details: &ConnectionDetails,
        _: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        assert_eq!(
            &details.addrs[..],
            &["8.8.8.8:443".parse::<SocketAddr>().unwrap()]
        );
        assert_eq!(details.uri.host(), Some("example.com"));
        assert!(details.config.proxy().is_none());
        self.requests.fetch_add(1, Ordering::SeqCst);
        Ok(Some(WireTransport {
            wire: Cursor::new(self.wire.as_ref().clone()),
            buffers: LazyBuffers::new(
                details.config.input_buffer_size(),
                details.config.output_buffer_size(),
            ),
        }))
    }
}
#[derive(Debug)]
struct WireTransport {
    wire: Cursor<Vec<u8>>,
    buffers: LazyBuffers,
}
impl Transport for WireTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }
    fn transmit_output(&mut self, amount: usize, _: NextTimeout) -> Result<(), ureq::Error> {
        let request = std::str::from_utf8(&self.buffers.output()[..amount])
            .unwrap()
            .to_ascii_lowercase();
        assert!(request.starts_with("get /data http/1.1\r\n"));
        assert!(request.contains("\r\nhost: example.com\r\n"));
        assert!(!request.contains("\r\nauthorization:"));
        assert!(!request.contains("\r\ncookie:"));
        Ok(())
    }
    fn await_input(&mut self, _: NextTimeout) -> Result<bool, ureq::Error> {
        let count = self.wire.read(self.buffers.input_append_buf()).unwrap();
        self.buffers.input_appended(count);
        Ok(count != 0)
    }
    fn is_open(&mut self) -> bool {
        true
    }
    fn is_tls(&self) -> bool {
        true
    }
}
struct WireHttp {
    wire: Arc<Vec<u8>>,
    requests: Arc<AtomicUsize>,
}
impl Http for WireHttp {
    fn get(&self, url: &Url, pinned: SocketAddr, budget: Duration) -> Result<Response, FetchError> {
        let connector = WireConnector {
            wire: self.wire.clone(),
            requests: self.requests.clone(),
        };
        let resolver = PinnedResolver {
            host: "example.com".into(),
            address: pinned,
        };
        let agent = ureq::Agent::with_parts(http_config(budget), connector, resolver);
        into_response(agent.get(url.as_str()).call().map_err(http_error)?)
    }
}
fn wire_fixture(bytes: Vec<u8>) -> (FetchContext, Arc<AtomicUsize>) {
    let (mut context, _, _) = fixture(&["8.8.8.8"], vec![]);
    let requests = Arc::new(AtomicUsize::new(0));
    context.http = Arc::new(WireHttp {
        wire: Arc::new(bytes),
        requests: requests.clone(),
    });
    (context, requests)
}
#[tokio::test]
async fn actual_client_decodes_gzip_and_bounds_expansion() {
    use std::io::Write;
    for size in [16, MAX_BYTES + 1] {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&vec![b'x'; size]).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut wire=format!("HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",compressed.len()).into_bytes();
        wire.extend_from_slice(&compressed);
        let (context, _) = wire_fixture(wire);
        let result = download_table(&context, "https://example.com/data", TableFormat::Csv).await;
        if size > MAX_BYTES {
            assert_eq!(result.unwrap_err(), FetchError::Limit);
        } else {
            assert_eq!(result.unwrap(), vec![b'x'; size]);
        }
    }
}
#[tokio::test]
async fn actual_client_rejects_redirect_without_following() {
    let (context,requests)=wire_fixture(b"HTTP/1.1 302 Found\r\nLocation: https://127.0.0.1/private\r\nContent-Type: text/csv\r\nContent-Length: 0\r\n\r\n".to_vec());
    assert_eq!(
        download_table(&context, "https://example.com/data", TableFormat::Csv)
            .await
            .unwrap_err(),
        FetchError::Invalid
    );
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn actual_client_bounds_chunked_wire_and_large_headers() {
    let mut chunked =
        b"HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    chunked.extend_from_slice(format!("{:x}\r\n", MAX_BYTES + 2).as_bytes());
    chunked.extend_from_slice(&vec![b'x'; MAX_BYTES + 2]);
    chunked.extend_from_slice(b"\r\n0\r\n\r\n");
    let large_header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nX-Padding: {}\r\n\r\nx",
        "x".repeat(MAX_HEADERS)
    )
    .into_bytes();
    for wire in [chunked, large_header] {
        let (context, _) = wire_fixture(wire);
        assert_eq!(
            download_table(&context, "https://example.com/data", TableFormat::Csv)
                .await
                .unwrap_err(),
            FetchError::Limit
        );
    }
}
#[test]
fn pinned_resolver_never_accepts_a_changed_authority() {
    let resolver = PinnedResolver {
        host: "example.com".into(),
        address: "8.8.8.8:443".parse().unwrap(),
    };
    let config = http_config(TOTAL_TIMEOUT);
    let timeout = || NextTimeout {
        after: ureq::unversioned::transport::time::Duration::from_secs(1),
        reason: ureq::Timeout::Resolve,
    };
    for uri in [
        "https://other.example/data",
        "https://example.com:444/data",
        "http://example.com/data",
    ] {
        assert!(
            resolver
                .resolve(&uri.parse().unwrap(), &config, timeout())
                .is_err()
        );
    }
    let addresses = resolver
        .resolve(
            &"https://example.com/data".parse().unwrap(),
            &config,
            timeout(),
        )
        .unwrap();
    assert_eq!(&addresses[..], &[resolver.address]);
}

#[tokio::test]
async fn dns_timeout_retains_capacity_until_the_lookup_really_exits() {
    let gate = Gate::new();
    let (mut context, _, _) = fixture(&["8.8.8.8"], vec![]);
    context.dns = Arc::new(BlockedDns(gate.clone()));
    let worker_context = context.clone();
    let worker = tokio::spawn(async move {
        download_table(
            &worker_context,
            "https://example.com/data",
            TableFormat::Csv,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, gate.entered.notified())
        .await
        .unwrap();
    let result = worker.await.unwrap();
    let available = context.dns_jobs.available_permits();
    gate.release();
    assert_eq!(result.unwrap_err(), FetchError::Transport);
    assert_eq!(available, 0);
}
#[tokio::test]
async fn http_timeout_retains_capacity_until_the_reader_really_exits() {
    let gate = Gate::new();
    let (context, _, _) = fixture(
        &["8.8.8.8"],
        vec![response(200, "text/csv", BlockedBody(gate.clone()))],
    );
    let worker_context = context.clone();
    let worker = tokio::spawn(async move {
        download_table(
            &worker_context,
            "https://example.com/data",
            TableFormat::Csv,
        )
        .await
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, gate.entered.notified())
        .await
        .unwrap();
    let result = worker.await.unwrap();
    let available = context.requests.available_permits();
    gate.release();
    assert_eq!(result.unwrap_err(), FetchError::Transport);
    assert_eq!(available, 0);
}
struct LoggingHttp;
impl Http for LoggingHttp {
    fn get(&self, url: &Url, _: SocketAddr, _: Duration) -> Result<Response, FetchError> {
        assert!(tracing::dispatcher::get_default(|dispatch| {
            dispatch.is::<tracing::subscriber::NoSubscriber>()
        }));
        tracing::error!(
            endpoint = url.as_str(),
            "fixture deliberately includes a secret URL"
        );
        Ok(response(200, "text/csv", Cursor::new(b"0012")))
    }
}
#[tokio::test]
async fn download_job_suppresses_upstream_url_logging() {
    let (mut context, _, _) = fixture(&["8.8.8.8"], vec![]);
    context.http = Arc::new(LoggingHttp);
    assert_eq!(
        download_table(
            &context,
            "https://example.com/private?secret=token",
            TableFormat::Csv
        )
        .await
        .unwrap(),
        b"0012"
    );
}

#[tokio::test]
async fn actual_client_preserves_valid_utf8_and_rejects_invalid_utf8() {
    for body in [vec![b'x'; MAX_BYTES], vec![0xff]] {
        let mut wire=format!("HTTP/1.1 200 OK\r\nContent-Type: text/csv; charset=UTF-8\r\nContent-Length: {}\r\n\r\n",body.len()).into_bytes();
        wire.extend_from_slice(&body);
        let (context, _) = wire_fixture(wire);
        let result = download_table(&context, "https://example.com/data", TableFormat::Csv).await;
        if body[0] == 0xff {
            assert_eq!(result.unwrap_err(), FetchError::Invalid);
        } else {
            assert_eq!(result.unwrap(), body);
        }
    }
}
#[tokio::test]
async fn gzip_wire_budget_is_enforced_before_any_decoded_output() {
    // Concatenated empty gzip members with valid bounded comments consume wire
    // bytes without producing decoded payload. This isolates the encoded cap.
    let encoder = flate2::GzBuilder::new()
        .comment(vec![b'x'; 60 * 1024])
        .write(Vec::new(), flate2::Compression::default());
    let member = encoder.finish().unwrap();
    let mut wire=b"HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Encoding: gzip\r\nConnection: close\r\n\r\n".to_vec();
    for _ in 0..20 {
        wire.extend_from_slice(&member);
    }
    let (context, _) = wire_fixture(wire);
    assert_eq!(
        download_table(&context, "https://example.com/data", TableFormat::Csv)
            .await
            .unwrap_err(),
        FetchError::Limit
    );
}
