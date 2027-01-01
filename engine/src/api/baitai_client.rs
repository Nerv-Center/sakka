//! Sakka's client to the standalone baitai-hub.
//!
//! Sakka mints the capability refs (it owns the bytes + the signing secret),
//! then submits the job to the hub's control plane over HTTP. Uses `ureq` (the
//! engine's existing HTTP client — no new dependency) on a blocking thread, so
//! the async upload/render handlers don't block the runtime.

use std::io::BufRead;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use baitai_types::{BaitaiEvent, HubAdminJob, HubAdminJobsResponse, HubSubmit};
use serde::Deserialize;
use tokio::sync::broadcast;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};

/// Connect timeout for every hub call (requests + the relay's initial connect).
const HUB_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Whole-call timeout for the short request/response hub calls, and how long
/// the relay waits for the event stream's response headers.
const HUB_CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// Shared agent for the short request/response hub calls, with EXPLICIT
/// timeouts. ureq's defaults are unbounded — without these a hanging or slow hub
/// would park the calling `spawn_blocking` thread forever and could exhaust the
/// blocking pool (a server-wide DoS reachable from the untrusted hub). Built
/// once; `Agent` clones cheaply (Arc-backed).
fn request_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::Agent::config_builder()
                .timeout_global(Some(HUB_CALL_TIMEOUT))
                .timeout_connect(Some(HUB_CONNECT_TIMEOUT))
                .build()
                .new_agent()
        })
        .clone()
}

#[derive(Deserialize)]
struct SubmitResp {
    job_id: i64,
}

#[derive(Deserialize)]
struct RetryResp {
    retried: bool,
}

#[derive(Deserialize)]
struct CancelResp {
    canceled: bool,
}

#[derive(Deserialize)]
struct CapabilityHashesResp {
    hashes: Vec<String>,
}

pub(crate) mod log_jobs;
mod status;
pub use status::{HubClaimState, HubJobState, claim_check, job_status};

/// Blocking POST of a job to the hub's `/v1/jobs`. Returns the hub's job id.
fn submit_blocking(hub_url: &str, submit_key: &str, spec: &HubSubmit) -> Result<i64> {
    let url = format!("{}/v1/jobs", hub_url.trim_end_matches('/'));
    let resp: SubmitResp = request_agent()
        .post(&url)
        .header("authorization", &format!("Bearer {submit_key}"))
        .send_json(spec)
        .context("submit to baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub submit response")?;
    Ok(resp.job_id)
}

/// Submit a job to the hub from an async context. Runs the blocking `ureq` call
/// on a blocking thread so the runtime isn't stalled.
pub async fn submit(hub_url: &str, submit_key: &str, spec: HubSubmit) -> Result<i64> {
    let hub_url = hub_url.to_string();
    let submit_key = submit_key.to_string();
    tokio::task::spawn_blocking(move || submit_blocking(&hub_url, &submit_key, &spec))
        .await
        .context("baitai-hub submit task panicked")?
}

// ── Admin plane (Sakka proxies the hub's queue to its own admin UI) ──────────
// An `admin`-role hub key authorizes these; Sakka holds it server-side and never
// exposes the hub to the browser. Sakka enriches the returned rows with its own
// byte-plane data before rendering.

/// Blocking GET of the hub's admin queue (`GET {hub}/admin/jobs`). `limit`
/// covers the whole call.
fn list_jobs_blocking(
    hub_url: &str,
    admin_key: &str,
    limit: Duration,
) -> Result<HubAdminJobsResponse> {
    let url = format!("{}/admin/jobs", hub_url.trim_end_matches('/'));
    let resp: HubAdminJobsResponse = request_agent()
        .get(&url)
        .config()
        .timeout_global(Some(limit))
        .build()
        .header("authorization", &format!("Bearer {admin_key}"))
        .call()
        .context("list jobs from baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub admin jobs response")?;
    Ok(resp)
}

/// Fetch the hub's admin queue from an async context.
pub async fn list_jobs(hub_url: &str, admin_key: &str) -> Result<HubAdminJobsResponse> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || list_jobs_blocking(&hub_url, &admin_key, HUB_CALL_TIMEOUT))
        .await
        .context("baitai-hub list-jobs task panicked")?
}

/// Blocking GET of one hub job by stable id (`GET {hub}/admin/jobs/{id}`).
fn get_job_blocking(hub_url: &str, admin_key: &str, id: i64) -> Result<Option<HubAdminJob>> {
    let url = format!("{}/admin/jobs/{id}", hub_url.trim_end_matches('/'));
    let mut response = match request_agent()
        .get(&url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(error).context("get job from baitai-hub failed"),
    };
    let job = response
        .body_mut()
        .read_json()
        .context("parse baitai-hub admin job response")?;
    Ok(Some(job))
}

/// Fetch one hub job without depending on the bounded recent-jobs listing.
pub async fn get_job(hub_url: &str, admin_key: &str, id: i64) -> Result<Option<HubAdminJob>> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || get_job_blocking(&hub_url, &admin_key, id))
        .await
        .context("baitai-hub get-job task panicked")?
}

fn capability_hashes_blocking(
    hub_url: &str,
    admin_key: &str,
    id: i64,
) -> Result<Option<Vec<String>>> {
    let url = format!(
        "{}/admin/jobs/{id}/capability-hashes",
        hub_url.trim_end_matches('/')
    );
    let mut response = match request_agent()
        .get(&url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(error).context("get capability hashes from baitai-hub failed"),
    };
    let response: CapabilityHashesResp = response
        .body_mut()
        .read_json()
        .context("parse baitai-hub capability hashes")?;
    Ok(Some(response.hashes))
}

pub async fn capability_hashes(
    hub_url: &str,
    admin_key: &str,
    id: i64,
) -> Result<Option<Vec<String>>> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || capability_hashes_blocking(&hub_url, &admin_key, id))
        .await
        .context("baitai-hub capability-hashes task panicked")?
}

/// Blocking POST `{hub}/admin/jobs/{id}/cancel`. Returns the hub's `canceled` flag.
fn cancel_blocking(hub_url: &str, admin_key: &str, id: i64) -> Result<bool> {
    let url = format!("{}/admin/jobs/{}/cancel", hub_url.trim_end_matches('/'), id);
    let resp: CancelResp = request_agent()
        .post(&url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .send_empty()
        .context("cancel on baitai-hub failed")?
        .body_mut()
        .read_json()
        .context("parse baitai-hub cancel response")?;
    Ok(resp.canceled)
}

/// Cancel a hub job from an async context.
pub async fn cancel(hub_url: &str, admin_key: &str, id: i64) -> Result<bool> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || cancel_blocking(&hub_url, &admin_key, id))
        .await
        .context("baitai-hub cancel task panicked")?
}

// ── Admin event relay (hub SSE → Sakka's local event channel) ────────────────
// The hub owns the live job state in cutover mode, so Sakka subscribes to the
// hub's admin SSE and re-broadcasts each event into its OWN `baitai_events`
// channel. Sakka's existing `/admin/baitai/events` handler then streams the
// hub's live state to admins unchanged — the browser never talks to the hub.

/// Reconnect backoff bounds for the relay: doubles on each consecutive failure,
/// capped, with jitter — a permanently-down hub neither spins nor floods logs.
const RELAY_BACKOFF_MIN: Duration = Duration::from_secs(2);
const RELAY_BACKOFF_MAX: Duration = Duration::from_secs(60);
/// A stream that stayed open this long shows the hub works again, so the
/// failures before it stop counting: the next wait starts from
/// `RELAY_BACKOFF_MIN` and the next disconnect is logged even if its error
/// repeats one already logged. A stream that fails sooner counts as one more
/// failure, so a hub that answers and then drops every connection still backs
/// off instead of being reconnected and logged every few seconds.
const RELAY_BACKOFF_RESET_AFTER: Duration = RELAY_BACKOFF_MAX;
/// Max bytes buffered for one SSE line. A hostile hub could otherwise stream a
/// single newline-less multi-GB "line" and OOM this thread; abort past this.
const MAX_SSE_LINE: usize = 64 * 1024;
/// Longest silence the relay accepts on the event stream before it drops the
/// connection and reconnects. The hub sends a keep-alive comment after 15 s
/// without events, so a working stream is never silent for longer than that.
/// 45 s is three keep-alive intervals, so one late or lost keep-alive does not
/// drop a working stream.
const RELAY_IDLE_LIMIT: Duration = Duration::from_secs(45);

/// Connector step that wraps each transport the relay opens in
/// [`IdleLimitTransport`].
#[derive(Debug)]
struct IdleLimit(Duration);

impl<In: Transport> Connector<In> for IdleLimit {
    type Out = IdleLimitTransport<In>;

    fn connect(
        &self,
        _details: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        Ok(chained.map(|inner| IdleLimitTransport {
            inner,
            idle_limit: self.0,
        }))
    }
}

/// Transport that bounds every wait for input by `idle_limit`, on top of the
/// limit ureq passes in. ureq's body timeout covers the whole body, and an event
/// stream's body never ends; this limit applies to each read, so it measures
/// how long the hub has sent nothing.
#[derive(Debug)]
struct IdleLimitTransport<T> {
    inner: T,
    idle_limit: Duration,
}

impl<T: Transport> Transport for IdleLimitTransport<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let idle_limit = ureq::unversioned::transport::time::Duration::Exact(self.idle_limit);
        let timeout = if timeout.after <= idle_limit {
            timeout
        } else {
            // The connect and the response headers have shorter limits of their
            // own, so the wait shortened here is the stream body.
            NextTimeout {
                after: idle_limit,
                reason: ureq::Timeout::RecvBody,
            }
        };
        self.inner.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}

/// Parse one SSE line into a `BaitaiEvent`. Returns `None` for non-`data:` lines
/// (comments `:`, `event:`, blank keep-alive lines) and for `data:` payloads that
/// aren't a valid event — a malformed frame must never crash the relay.
fn parse_sse_data_line(line: &str) -> Option<BaitaiEvent> {
    let data = line.strip_prefix("data:")?;
    serde_json::from_str::<BaitaiEvent>(data.trim()).ok()
}

/// Read one line (through `\n`) into `buf`, but never buffer more than `cap`
/// bytes — a hostile peer must not be able to OOM us with a newline-less stream.
/// Returns bytes read (0 = EOF); errors if `cap` is exceeded before a newline.
fn read_capped_line<R: BufRead>(r: &mut R, buf: &mut Vec<u8>, cap: usize) -> Result<usize> {
    let mut byte = [0u8; 1];
    loop {
        match r.read(&mut byte) {
            Ok(0) => return Ok(buf.len()),
            Ok(_) => {
                buf.push(byte[0]);
                if byte[0] == b'\n' {
                    return Ok(buf.len());
                }
                if buf.len() > cap {
                    anyhow::bail!(
                        "SSE line exceeded {cap} bytes — aborting oversized/hostile stream"
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// Open ONE connection to the hub's admin SSE and return a reader over the
/// stream body. Uses a connect timeout, `response_timeout` for the response
/// headers and `idle_limit` for each wait for data after that (no limit on the
/// whole body: the stream is long-lived), so a hostile or vanished hub can hang
/// neither the connect, the response nor the stream.
fn open_event_stream(
    url: &str,
    admin_key: &str,
    response_timeout: Duration,
    idle_limit: Duration,
) -> Result<impl BufRead> {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(HUB_CONNECT_TIMEOUT))
        .timeout_recv_response(Some(response_timeout))
        .build();
    let connector = DefaultConnector::default().chain(IdleLimit(idle_limit));
    let agent = ureq::Agent::with_parts(config, connector, DefaultResolver::default());
    let resp = agent
        .get(url)
        .header("authorization", &format!("Bearer {admin_key}"))
        .call()
        .context("connect to baitai-hub admin events failed")?;
    Ok(std::io::BufReader::new(resp.into_body().into_reader()))
}

/// Forward every event on `stream` into `tx` until the stream ends or errors.
/// `Ok(())` on a clean stream end. A hard per-line size cap keeps a hostile hub
/// from running this thread out of memory.
fn forward_events(stream: &mut impl BufRead, tx: &broadcast::Sender<BaitaiEvent>) -> Result<()> {
    let mut line = Vec::with_capacity(256);
    loop {
        line.clear();
        if read_capped_line(stream, &mut line, MAX_SSE_LINE)? == 0 {
            return Ok(()); // EOF — clean stream end
        }
        if let Ok(s) = std::str::from_utf8(&line)
            && let Some(ev) = parse_sse_data_line(s.trim_end())
        {
            // No subscribers (no admin watching) is fine — the event is dropped.
            let _ = tx.send(ev);
        }
    }
}

/// The relay's reconnect state: how long to wait before the next connection,
/// and the last error logged, so a hub that keeps failing the same way is
/// logged once.
#[derive(Debug)]
struct Reconnect {
    backoff: Duration,
    last_error: Option<String>,
}

impl Default for Reconnect {
    fn default() -> Self {
        Self {
            backoff: RELAY_BACKOFF_MIN,
            last_error: None,
        }
    }
}

impl Reconnect {
    fn reset(&mut self) {
        self.backoff = RELAY_BACKOFF_MIN;
        self.last_error = None;
    }

    /// The stream ended cleanly (for example a hub restart): start over and
    /// reconnect after the shortest wait.
    fn ended(&mut self) -> Duration {
        self.reset();
        RELAY_BACKOFF_MIN
    }

    /// A connection failed with `error` after its stream had been open for
    /// `open_for` (`None`: the stream never opened). Returns whether to log
    /// `error` and how long to wait before the next connection: the wait
    /// doubles on each failure up to `RELAY_BACKOFF_MAX`, plus up to 1 s of
    /// jitter, and starts over after a stream that stayed open for
    /// `RELAY_BACKOFF_RESET_AFTER`.
    fn failed(&mut self, error: &str, open_for: Option<Duration>) -> (bool, Duration) {
        if open_for.is_some_and(|open_for| open_for >= RELAY_BACKOFF_RESET_AFTER) {
            self.reset();
        }
        let log = self.last_error.as_deref() != Some(error);
        if log {
            self.last_error = Some(error.to_owned());
        }
        let jitter = Duration::from_millis(rand::random::<u64>() % 1000);
        let wait = self.backoff + jitter;
        self.backoff = (self.backoff * 2).min(RELAY_BACKOFF_MAX);
        (log, wait)
    }
}

/// Relay the hub's admin SSE into `tx` forever. After a disconnect it reconnects
/// with exponential, jittered, capped backoff and logs the error unless it
/// repeats the last one logged, so a permanently failing hub neither spins nor
/// floods the logs. [`Reconnect`] says when the wait and the repeat check start
/// over. Runs on a dedicated thread.
fn relay_admin_events(hub_url: &str, admin_key: &str, tx: broadcast::Sender<BaitaiEvent>) {
    let url = format!("{}/admin/events", hub_url.trim_end_matches('/'));
    let mut reconnect = Reconnect::default();
    loop {
        let mut opened = None;
        let result = open_event_stream(&url, admin_key, HUB_CALL_TIMEOUT, RELAY_IDLE_LIMIT)
            .and_then(|mut stream| {
                opened = Some(Instant::now());
                forward_events(&mut stream, &tx)
            });
        let wait = match result {
            Ok(()) => reconnect.ended(),
            Err(e) => {
                let msg = format!("{e:#}");
                let (log, wait) = reconnect.failed(&msg, opened.map(|at| at.elapsed()));
                if log {
                    tracing::warn!("baitai-hub admin SSE relay disconnected: {msg}");
                }
                wait
            }
        };
        std::thread::sleep(wait);
    }
}

/// Spawn the admin-SSE relay on a dedicated OS thread (a forever blocking read
/// loop — not a tokio task, so it never ties up the async runtime's threads).
/// Call once at startup when a hub + admin key are configured; events land in
/// `tx` (Sakka's `baitai_events`), so the existing admin SSE handler streams the
/// hub's live job state to admins with no other change.
pub fn spawn_admin_event_relay(
    hub_url: String,
    admin_key: String,
    tx: broadcast::Sender<BaitaiEvent>,
) {
    std::thread::Builder::new()
        .name("baitai-sse-relay".into())
        .spawn(move || relay_admin_events(&hub_url, &admin_key, tx))
        .expect("spawn baitai-sse-relay thread");
}

/// Retry with newly minted capabilities while the hub preserves the immutable
/// recipe snapshot. The separate endpoint prevents an older hub from silently
/// ignoring fresh refs and reporting a successful but unusable retry.
pub async fn retry_with_refs(
    hub_url: &str,
    admin_key: &str,
    id: i64,
    refs: baitai_types::RetryJobRefs,
) -> Result<bool> {
    let hub_url = hub_url.to_string();
    let admin_key = admin_key.to_string();
    tokio::task::spawn_blocking(move || -> Result<bool> {
        let url = format!(
            "{}/admin/jobs/{id}/retry-with-refs",
            hub_url.trim_end_matches('/')
        );
        let response: RetryResp = request_agent()
            .post(&url)
            .header("authorization", &format!("Bearer {admin_key}"))
            .send_json(&refs)
            .context("retry with refreshed refs failed; the hub must support retry-with-refs")?
            .body_mut()
            .read_json()
            .context("invalid retry response from hub")?;
        Ok(response.retried)
    })
    .await
    .context("hub retry task panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use baitai_types::{JobKind, JobOutput};

    /// Serve a real baitai-hub on an ephemeral port; return
    /// (url, hub pool, raw submit key, raw admin key).
    async fn spawn_hub() -> (String, baitai_hub::db::Pool, String, String) {
        let pool = baitai_hub::db::init_in_memory().await.unwrap();
        let state = baitai_hub::HubState::new(pool.clone());
        let submit_raw = "sub-key".to_string();
        baitai_hub::db::keys::create(
            &pool,
            &baitai_hub::auth::sha256_hex(&submit_raw),
            "submit",
            "sakka",
        )
        .await
        .unwrap();
        let admin_raw = "adm-key".to_string();
        baitai_hub::db::keys::create(
            &pool,
            &baitai_hub::auth::sha256_hex(&admin_raw),
            "admin",
            "sakka",
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(state))
                .await
                .unwrap();
        });
        (format!("http://{addr}"), pool, submit_raw, admin_raw)
    }

    fn spec() -> HubSubmit {
        HubSubmit {
            kind: JobKind::Avif,
            media_filename: "blog/cat.png".into(),
            space: Some("blog".into()),
            backend: "local".into(),
            quality: 80,
            params: None,
            download_url: "https://sakka.example/media-cap/READ".into(),
            outputs: vec![JobOutput {
                format: "avif".into(),
                url: "https://sakka.example/media-cap/WRITE".into(),
            }],
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn submit_reaches_the_hub_and_stores_absolute_refs() {
        let (hub_url, pool, key, _admin) = spawn_hub().await;
        let job_id = submit(&hub_url, &key, spec()).await.unwrap();

        // The job landed in the HUB's DB with the absolute caps stored verbatim.
        let row = baitai_hub::db::jobs::get(&pool, job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.media_filename, "blog/cat.png");
        assert_eq!(row.kind, "avif");
        assert_eq!(
            row.download_url.as_deref(),
            Some("https://sakka.example/media-cap/READ")
        );
        assert!(
            row.outputs_json
                .as_deref()
                .unwrap()
                .contains("media-cap/WRITE")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn submit_with_a_bad_key_errors() {
        let (hub_url, _pool, _key, _admin) = spawn_hub().await;
        let err = submit(&hub_url, "WRONG-KEY", spec()).await;
        assert!(err.is_err(), "the hub must reject an invalid submit key");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn list_jobs_reads_the_hub_queue() {
        let (hub_url, _pool, submit_key, admin_key) = spawn_hub().await;
        // Submit two jobs so the admin queue has something to list.
        submit(&hub_url, &submit_key, spec()).await.unwrap();
        submit(&hub_url, &submit_key, spec()).await.unwrap();

        let resp = list_jobs(&hub_url, &admin_key).await.unwrap();
        assert_eq!(resp.jobs.len(), 2, "both submitted jobs must be listed");
        assert_eq!(resp.jobs[0].media_filename, "blog/cat.png");
        assert_eq!(resp.jobs[0].kind, "avif");
        // No worker has polled → encoder offline.
        assert!(!resp.encoder_online);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn list_jobs_with_a_bad_admin_key_errors() {
        let (hub_url, _pool, _submit, _admin) = spawn_hub().await;
        assert!(
            list_jobs(&hub_url, "WRONG-ADMIN-KEY").await.is_err(),
            "the hub must reject an invalid admin key"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn get_job_reads_one_hub_job() {
        let (hub_url, _pool, submit_key, admin_key) = spawn_hub().await;
        let id = submit(&hub_url, &submit_key, spec()).await.unwrap();

        let job = get_job(&hub_url, &admin_key, id).await.unwrap().unwrap();
        assert_eq!(job.id, id);
        assert_eq!(job.media_filename, "blog/cat.png");
        assert_eq!(job.kind, "avif");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_then_retry_round_trips_through_the_hub() {
        let (hub_url, pool, submit_key, admin_key) = spawn_hub().await;
        let job_id = submit(&hub_url, &submit_key, spec()).await.unwrap();

        // Cancel the pending job → true, and the hub row is canceled.
        assert!(cancel(&hub_url, &admin_key, job_id).await.unwrap());
        assert_eq!(
            baitai_hub::db::jobs::get(&pool, job_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "canceled"
        );
        // A second cancel is a no-op → false.
        assert!(!cancel(&hub_url, &admin_key, job_id).await.unwrap());

        // Retry only resurrects terminal `failed` jobs, never `canceled` → false.
        let submitted = spec();
        let refs = baitai_types::RetryJobRefs {
            download_url: submitted.download_url,
            outputs: submitted.outputs,
        };
        assert!(
            !retry_with_refs(&hub_url, &admin_key, job_id, refs)
                .await
                .unwrap()
        );
    }

    #[test]
    fn parse_sse_data_line_extracts_events_and_ignores_noise() {
        // A well-formed data line yields the event.
        let ev = parse_sse_data_line(r#"data: {"job_id":7,"status":"processing","progress":33}"#)
            .expect("a data line must parse");
        assert_eq!(ev.job_id, 7);
        assert_eq!(ev.status, "processing");
        assert_eq!(ev.progress, 33);
        // No space after the colon still parses.
        assert!(
            parse_sse_data_line(r#"data:{"job_id":1,"status":"done","progress":100}"#).is_some()
        );
        // Non-data lines (comment/keep-alive, event:, blank) are ignored.
        assert!(parse_sse_data_line(":keep-alive").is_none());
        assert!(parse_sse_data_line("event: message").is_none());
        assert!(parse_sse_data_line("").is_none());
        // A data line that isn't a valid event must not crash the relay.
        assert!(parse_sse_data_line("data: not-json").is_none());
    }

    #[test]
    fn relay_gives_up_on_a_hub_that_never_answers() {
        // The kernel completes the connection, and nothing ever reads the
        // request or writes a response.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/admin/events", listener.local_addr().unwrap());
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = open_event_stream(
                &url,
                "admin-key",
                Duration::from_millis(200),
                RELAY_IDLE_LIMIT,
            );
            let _ = done.send(result.is_err());
        });
        // Only for a call that never returns; the call gives up after 200 ms.
        let hang_limit = sakka_db::test_support::HANG_LIMIT;
        let failed = finished
            .recv_timeout(hang_limit)
            .unwrap_or_else(|_| panic!("the relay did not return within {hang_limit:?}"));
        assert!(failed, "a hub that never answers opened a stream");
        drop(listener);
    }

    #[test]
    fn relay_gives_up_on_a_stream_that_goes_silent() {
        use std::io::{Read, Write};
        // The hub answers, sends one event, then keeps the connection open and
        // sends nothing more: no keep-alive, no close.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/admin/events", listener.local_addr().unwrap());
        let (release, released) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && socket.read(&mut byte).unwrap() == 1 {
                request.push(byte[0]);
            }
            let event = "data: {\"job_id\":7,\"status\":\"processing\",\"progress\":33}\n\n";
            let head = "HTTP/1.1 200 OK\r\n\
                        content-type: text/event-stream\r\n\
                        transfer-encoding: chunked\r\n\r\n";
            let chunk = format!("{:x}\r\n{event}\r\n", event.len());
            socket.write_all(head.as_bytes()).unwrap();
            socket.write_all(chunk.as_bytes()).unwrap();
            // Hold the socket open until the test ends.
            let _ = released.recv();
        });
        let (tx, mut rx) = broadcast::channel::<BaitaiEvent>(4);
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = open_event_stream(
                &url,
                "admin-key",
                HUB_CALL_TIMEOUT,
                Duration::from_millis(300),
            )
            .and_then(|mut stream| forward_events(&mut stream, &tx));
            let _ = done.send(result.map_err(|error| format!("{error:#}")));
        });
        // Only for a call that never returns; the call gives up after 300 ms of
        // silence.
        let hang_limit = sakka_db::test_support::HANG_LIMIT;
        let result = finished
            .recv_timeout(hang_limit)
            .unwrap_or_else(|_| panic!("the relay did not return within {hang_limit:?}"));
        let error = result.expect_err("a silent stream ended as if the hub had closed it");
        assert!(
            error.contains("timeout"),
            "expected a timeout, got: {error}"
        );
        let event = rx
            .try_recv()
            .expect("the event sent before the silence was not relayed");
        assert_eq!(event.job_id, 7);
        drop(release);
    }

    #[test]
    fn relay_backoff_starts_over_after_a_stream_that_stayed_open() {
        let mut reconnect = Reconnect::default();
        let error = "timeout: receive body";
        let (logged, _) = reconnect.failed(error, None);
        assert!(logged, "the first failure was not logged");
        // An outage long enough to push the wait to its cap.
        for _ in 0..5 {
            let (logged, _) = reconnect.failed(error, None);
            assert!(!logged, "a repeated failure was logged again");
        }
        // The hub comes back, streams for two hours, then goes silent.
        let (logged, wait) = reconnect.failed(error, Some(Duration::from_secs(2 * 60 * 60)));
        assert!(
            logged,
            "a disconnect after a stream that stayed open was not logged"
        );
        assert!(
            wait < RELAY_BACKOFF_MIN + Duration::from_secs(1),
            "waited {wait:?} after a stream that stayed open"
        );
    }

    #[test]
    fn relay_keeps_backing_off_when_each_stream_drops_soon_after_opening() {
        let mut reconnect = Reconnect::default();
        let error = "timeout: receive body";
        let (logged, _) = reconnect.failed(error, Some(Duration::from_secs(1)));
        assert!(logged, "the first failure was not logged");
        let mut wait = Duration::ZERO;
        for _ in 0..5 {
            let (logged, next) = reconnect.failed(error, Some(Duration::from_secs(1)));
            assert!(!logged, "a repeated failure was logged again");
            wait = next;
        }
        assert!(
            wait >= RELAY_BACKOFF_MAX,
            "waited only {wait:?} after six streams that each dropped within a second"
        );
    }

    #[test]
    fn read_capped_line_rejects_oversized_lines() {
        use std::io::Cursor;
        // A normal newline-terminated line reads fine.
        let mut r = Cursor::new(b"data: hello\n".to_vec());
        let mut buf = Vec::new();
        assert_eq!(read_capped_line(&mut r, &mut buf, 1024).unwrap(), 12);
        assert_eq!(&buf, b"data: hello\n");
        // A newline-less stream past the cap errors instead of buffering it all.
        let mut r = Cursor::new(vec![b'x'; 10_000]);
        let mut buf = Vec::new();
        assert!(
            read_capped_line(&mut r, &mut buf, 1024).is_err(),
            "an oversized newline-less line must be rejected, not buffered"
        );
        assert!(
            buf.len() <= 1025,
            "must not buffer far past the cap, got {}",
            buf.len()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn admin_event_relay_forwards_hub_events() {
        // A hub with an admin key; keep the state handle so we can emit on it.
        let pool = baitai_hub::db::init_in_memory().await.unwrap();
        let hub_state = baitai_hub::HubState::new(pool.clone());
        let admin_raw = "adm-relay".to_string();
        baitai_hub::db::keys::create(
            &pool,
            &baitai_hub::auth::sha256_hex(&admin_raw),
            "admin",
            "s",
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = hub_state.clone();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(served))
                .await
                .unwrap();
        });
        let hub_url = format!("http://{addr}");

        // Sakka's local channel; subscribe BEFORE the relay starts so no event is missed.
        let (tx, mut rx) = broadcast::channel::<BaitaiEvent>(256);
        spawn_admin_event_relay(hub_url, admin_raw, tx);

        // Emit on the hub until the relay (once its HTTP stream is live) forwards
        // one into our channel. Polling absorbs the connection-setup latency.
        let mut got = None;
        for _ in 0..100 {
            hub_state.emit(7, "processing", 33);
            if let Ok(ev) = rx.try_recv() {
                got = Some(ev);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let ev = got.expect("relay must forward a hub event within the poll window");
        assert_eq!(ev.job_id, 7);
        assert_eq!(ev.progress, 33);
    }
}
