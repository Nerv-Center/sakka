//! Downloads public HTTPS table data with bounded DNS, HTTP and decoded bytes.
//! It returns UTF-8 bytes only; normalization and candidate storage are separate.

use std::{
    fmt,
    io::{self, Read},
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use ureq::unversioned::{
    resolver::{ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use url::Url;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_HEADERS: usize = 16 * 1024;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(10);
const DNS_TIMEOUT: Duration = Duration::from_secs(3);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_JOBS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableFormat {
    Csv,
    Tsv,
    Json,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FetchError {
    Invalid,
    Limit,
    Transport,
    Unavailable,
}
impl FetchError {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Limit => "limit",
            Self::Transport => "transport",
            Self::Unavailable => "unavailable",
        }
    }
}
impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Source response or destination is invalid",
            Self::Limit => "Source exceeds the download limit",
            Self::Transport => "Source download failed",
            Self::Unavailable => "Source download is unavailable",
        })
    }
}
impl std::error::Error for FetchError {}

pub(crate) trait Dns: Send + Sync {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, FetchError>;
}
pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}
pub(crate) trait Http: Send + Sync {
    /// Return decoded response bytes. Implementations must bound wire reads and
    /// never redirect, use a proxy, or resolve the hostname after pinning.
    fn get(
        &self,
        url: &Url,
        pinned: SocketAddr,
        remaining: Duration,
    ) -> Result<Response, FetchError>;
}
pub(crate) struct Response {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Box<dyn Read + Send>,
}
#[derive(Clone)]
pub(crate) struct FetchContext {
    dns: Arc<dyn Dns>,
    http: Arc<dyn Http>,
    clock: Arc<dyn Clock>,
    requests: Arc<Semaphore>,
    dns_jobs: Arc<Semaphore>,
}
impl Default for FetchContext {
    fn default() -> Self {
        Self::with_dependencies(
            Arc::new(SystemDns),
            Arc::new(UreqHttp),
            Arc::new(MonotonicClock),
        )
    }
}
impl FetchContext {
    /// Contexts share process-wide admission limits, including abandoned jobs.
    pub(crate) fn with_dependencies(
        dns: Arc<dyn Dns>,
        http: Arc<dyn Http>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        static REQUESTS: OnceLock<Arc<Semaphore>> = OnceLock::new();
        static DNS_JOBS: OnceLock<Arc<Semaphore>> = OnceLock::new();
        Self {
            dns,
            http,
            clock,
            requests: REQUESTS
                .get_or_init(|| Arc::new(Semaphore::new(MAX_JOBS)))
                .clone(),
            dns_jobs: DNS_JOBS
                .get_or_init(|| Arc::new(Semaphore::new(MAX_JOBS)))
                .clone(),
        }
    }
}

/// Download one response without mutating a connection, snapshot, or database.
pub(crate) async fn download_table(
    context: &FetchContext,
    endpoint: &str,
    format: TableFormat,
) -> Result<Vec<u8>, FetchError> {
    let start = context.clock.now();
    let url = crate::table_sources::policy::endpoint(endpoint).map_err(|_| FetchError::Invalid)?;
    let request_permit = context
        .requests
        .clone()
        .try_acquire_owned()
        .map_err(|_| FetchError::Unavailable)?;
    let answers = match url.host() {
        Some(url::Host::Ipv4(ip)) => vec![IpAddr::V4(ip)],
        Some(url::Host::Ipv6(ip)) => vec![IpAddr::V6(ip)],
        Some(url::Host::Domain(host)) => {
            let dns_permit = context
                .dns_jobs
                .clone()
                .try_acquire_owned()
                .map_err(|_| FetchError::Unavailable)?;
            let dns = context.dns.clone();
            let host = host.to_owned();
            let job = tokio::task::spawn_blocking(move || {
                // An OS lookup cannot be forcibly cancelled. Its admission permit
                // remains in this job even after the async waiter disappears.
                let _permit = dns_permit;
                dns.resolve(&host)
            });
            tokio::time::timeout(
                DNS_TIMEOUT.min(remaining(context.clock.as_ref(), start)?),
                job,
            )
            .await
            .map_err(|_| FetchError::Transport)?
            .map_err(|_| FetchError::Transport)??
        }
        None => return Err(FetchError::Invalid),
    };
    let pinned = crate::table_sources::policy::destination(&url, &answers)
        .map_err(|_| FetchError::Invalid)?;
    let budget = remaining(context.clock.as_ref(), start)?;
    let clock = context.clock.clone();
    let http = context.http.clone();
    let job = tokio::task::spawn_blocking(move || {
        let _permit = request_permit;
        // ureq logs complete URIs at TRACE. Serving installs the tracing LogTracer;
        // suppress its events on this dedicated thread, including body reads.
        tracing::subscriber::with_default(tracing::subscriber::NoSubscriber::default(), || {
            let mut response = http.get(&url, pinned, remaining(clock.as_ref(), start)?)?;
            validate_response(&response, format)?;
            read_utf8(&mut response.body, clock.as_ref(), start)
        })
    });
    tokio::time::timeout(budget, job)
        .await
        .map_err(|_| FetchError::Transport)?
        .map_err(|_| FetchError::Transport)?
}

fn remaining(clock: &dyn Clock, start: Instant) -> Result<Duration, FetchError> {
    TOTAL_TIMEOUT
        .checked_sub(clock.now().saturating_duration_since(start))
        .filter(|value| !value.is_zero())
        .ok_or(FetchError::Transport)
}
fn header<'a>(response: &'a Response, name: &str) -> Result<Option<&'a str>, FetchError> {
    let mut values = response
        .headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name));
    let value = values.next().map(|(_, value)| value.as_str());
    if values.next().is_some() {
        return Err(FetchError::Invalid);
    }
    Ok(value)
}
fn validate_response(response: &Response, format: TableFormat) -> Result<(), FetchError> {
    if (300..400).contains(&response.status) {
        return Err(FetchError::Invalid);
    }
    if !(200..300).contains(&response.status) {
        return Err(FetchError::Unavailable);
    }
    let mut header_bytes = 0_usize;
    for (name, value) in &response.headers {
        header_bytes = header_bytes
            .checked_add(name.len())
            .and_then(|n| n.checked_add(value.len()))
            .and_then(|n| n.checked_add(4))
            .ok_or(FetchError::Limit)?;
        if header_bytes > MAX_HEADERS {
            return Err(FetchError::Limit);
        }
    }
    let content_type = header(response, "content-type")?.ok_or(FetchError::Invalid)?;
    let mut parts = content_type.split(';');
    let mime = parts.next().unwrap_or_default().trim();
    let expected = match format {
        TableFormat::Csv => "text/csv",
        TableFormat::Tsv => "text/tab-separated-values",
        TableFormat::Json => "application/json",
    };
    if !mime.eq_ignore_ascii_case(expected) {
        return Err(FetchError::Invalid);
    }
    let mut charset_seen = false;
    for parameter in parts {
        let (name, value) = parameter
            .trim()
            .split_once('=')
            .ok_or(FetchError::Invalid)?;
        if !name.trim().eq_ignore_ascii_case("charset") || charset_seen {
            return Err(FetchError::Invalid);
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        if !value.eq_ignore_ascii_case("utf-8") {
            return Err(FetchError::Invalid);
        }
        charset_seen = true;
    }
    if let Some(encoding) = header(response, "content-encoding")? {
        if !encoding.eq_ignore_ascii_case("gzip") && !encoding.eq_ignore_ascii_case("identity") {
            return Err(FetchError::Invalid);
        }
    }
    if let Some(length) = header(response, "content-length")? {
        let length = length.parse::<u64>().map_err(|_| FetchError::Invalid)?;
        if length > MAX_BYTES as u64 {
            return Err(FetchError::Limit);
        }
    }
    Ok(())
}
fn read_utf8(
    reader: &mut dyn Read,
    clock: &dyn Clock,
    start: Instant,
) -> Result<Vec<u8>, FetchError> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        remaining(clock, start)?;
        let count = reader.read(&mut buffer).map_err(read_error)?;
        remaining(clock, start)?;
        if count == 0 {
            break;
        }
        if count > MAX_BYTES - bytes.len() {
            return Err(FetchError::Limit);
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    std::str::from_utf8(&bytes).map_err(|_| FetchError::Invalid)?;
    Ok(bytes)
}
fn read_error(error: io::Error) -> FetchError {
    if error
        .get_ref()
        .and_then(|e| e.downcast_ref::<ureq::Error>())
        .is_some_and(|e| matches!(e, ureq::Error::BodyExceedsLimit(_)))
    {
        FetchError::Limit
    } else {
        FetchError::Transport
    }
}

struct MonotonicClock;
impl Clock for MonotonicClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
struct SystemDns;
impl Dns for SystemDns {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, FetchError> {
        // The extra answer detects overflow before policy validation. Do not use
        // ureq's default resolver: it truncates at 16 and can hide a private IP.
        Ok((host, 443)
            .to_socket_addrs()
            .map_err(|_| FetchError::Transport)?
            .take(17)
            .map(|address| address.ip())
            .collect())
    }
}
struct UreqHttp;
impl Http for UreqHttp {
    fn get(&self, url: &Url, pinned: SocketAddr, budget: Duration) -> Result<Response, FetchError> {
        let uri = url
            .as_str()
            .parse::<ureq::http::Uri>()
            .map_err(|_| FetchError::Invalid)?;
        let resolver = PinnedResolver {
            host: uri.host().ok_or(FetchError::Invalid)?.to_owned(),
            address: pinned,
        };
        let agent =
            ureq::Agent::with_parts(http_config(budget), DefaultConnector::default(), resolver);
        let response = agent.get(url.as_str()).call().map_err(http_error)?;
        into_response(response)
    }
}
fn http_config(budget: Duration) -> ureq::config::Config {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .accept_encoding("gzip")
        .max_response_header_size(MAX_HEADERS)
        // The parser needs one byte beyond the header cap to report a limit.
        .input_buffer_size(MAX_HEADERS + 1)
        .output_buffer_size(8192)
        .max_idle_connections(0)
        .max_idle_connections_per_host(0)
        .timeout_global(Some(budget))
        .timeout_connect(Some(CONNECT_TIMEOUT.min(budget)))
        .build()
}
fn http_error(error: ureq::Error) -> FetchError {
    match error {
        ureq::Error::BodyExceedsLimit(_) | ureq::Error::LargeResponseHeader(_, _) => {
            FetchError::Limit
        }
        _ => FetchError::Transport,
    }
}
fn into_response(response: ureq::http::Response<ureq::Body>) -> Result<Response, FetchError> {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            Ok((
                name.as_str().to_owned(),
                value.to_str().map_err(|_| FetchError::Invalid)?.to_owned(),
            ))
        })
        .collect::<Result<Vec<_>, FetchError>>()?;
    // This limit wraps the compressed entity reader before ureq's decoder.
    // One sentinel byte lets exactly MAX_BYTES bytes reach a clean EOF.
    let body = Box::new(
        response
            .into_body()
            .into_with_config()
            .limit((MAX_BYTES + 1) as u64)
            .lossy_utf8(false)
            .reader(),
    );
    Ok(Response {
        status,
        headers,
        body,
    })
}
#[derive(Debug)]
struct PinnedResolver {
    host: String,
    address: SocketAddr,
}
impl Resolver for PinnedResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _: &ureq::config::Config,
        _: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        if uri.scheme_str() != Some("https")
            || uri.host() != Some(self.host.as_str())
            || uri.port_u16().unwrap_or(443) != 443
        {
            return Err(ureq::Error::HostNotFound);
        }
        let mut addresses = self.empty();
        addresses.push(self.address);
        Ok(addresses)
    }
}

#[cfg(test)]
mod tests;
