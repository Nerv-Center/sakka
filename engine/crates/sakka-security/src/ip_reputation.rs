//! IP reputation checking via external providers (AbuseIPDB, CrowdSec)
//! and built-in blocklists (Tor exit nodes).
//!
//! Three independent protection layers:
//! - **Reputation providers** (AbuseIPDB, CrowdSec) — abuse confidence scoring
//! - **Tor exit node blocking** — fetches official Tor exit list hourly
//! - **VPN detection** — via provider APIs (future: ipapi.is, vpnapi.io)
//!
//! Each layer has its own toggle — admin can block Tor but allow VPNs, or vice versa.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

// ── Shared HTTP agent ───────────────────────────────────────────────────────

/// Shared `ureq` agent for every outbound call this module makes: the three
/// reputation providers (AbuseIPDB, CrowdSec, GetIPIntel) and the two
/// blocklist fetches (Tor exit list, X4BNet VPN list). Built once, lazily,
/// on first use, and reused after that — `ureq::Agent` is cheap to clone
/// internally (`Arc`-backed), so there's no benefit to per-call agents.
///
/// Both the connect timeout and the overall per-call timeout are 5 seconds.
/// `timeout_connect` bounds just the TCP/TLS handshake, so a connection
/// attempt to an unreachable or firewalled host fails fast instead of idling
/// silently. `timeout_global` bounds the entire call end-to-end — DNS,
/// connect, send, and reading the full response body — so 5s is a hard
/// ceiling on this call regardless of which phase actually stalls; that is
/// what matters here, since every caller either runs on the firewall's
/// per-request hot path (`IpReputationChecker::query`, on a cache miss) or
/// inside a periodic background refresh, and neither may block its caller
/// indefinitely on a hung or slow endpoint. 5s is generous enough for a
/// normal round trip to any of these services while still bounding the
/// worst case tightly enough that a stuck provider can't tie up a caller for
/// more than a handful of seconds.
///
/// `ureq` 3.x configures timeouts on the `Agent`'s `Config` (built via
/// `Agent::config_builder()`), not on a per-request builder — see
/// `Config::timeouts()` for the full set this crate leaves at their
/// defaults (`None`, meaning unbounded) versus the two set here.
///
/// The 5s global ceiling is calibrated for a *provider lookup*, which is
/// one small JSON response on a request's hot path. The two blocklist
/// downloads are neither — see `list_fetch_request`, which raises it for
/// those requests only.
fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(5)))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// End-to-end timeout for the two periodic blocklist downloads.
///
/// The agent's 5s global ceiling is sized for a provider lookup on the
/// request path. These downloads are a different job: hundreds of
/// kilobytes (the Tor exit list runs to ~480 KB, the X4BNet VPN list to
/// tens of thousands of CIDR ranges) fetched by a background refresh that
/// nothing is waiting on. Under 5s a merely slow link doesn't produce a
/// slow list, it produces *no* list — the fetch is cut off mid-body, the
/// layer keeps enforcing nothing, and the only trace is a warning every
/// refresh interval. That is the same shape as the dead-URL failure the
/// `apply_fetch_result` comments describe, arrived at from the other side.
///
/// 30s leaves room for ~480 KB down to roughly 16 KB/s — far below any
/// link that could serve the site anyway — while still bounding the
/// background task rather than letting it hang.
const LIST_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// A GET for one of the periodic blocklist downloads: the shared agent,
/// with its global timeout raised to `LIST_FETCH_TIMEOUT` for this request
/// only. `timeout_connect` is left inherited, so an unreachable or
/// firewalled host still fails fast at 5s — the extra headroom is for
/// transferring a large body, not for waiting on a host that isn't there.
fn list_fetch_request(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    http_agent()
        .get(url)
        .config()
        .timeout_global(Some(LIST_FETCH_TIMEOUT))
        .build()
}

/// A GET to a reputation provider, with HTTP error statuses delivered as a
/// normal response instead of an `Err`.
///
/// `ureq`'s default (`http_status_as_error: true`) collapses a 429 into
/// `Error::StatusCode(429)` and drops the response with it — including the
/// `Retry-After` header, which is precisely the information that tells a
/// throttle apart from an outage and says how long to wait. Providers
/// therefore opt out for their own requests and classify the status
/// themselves via `classify_status`.
///
/// This override is per-request, so the two blocklist fetches are
/// unaffected: `TorExitList`/`VpnList::apply_fetch_result` still rely on an
/// error status arriving as `Err`, and still get it.
fn provider_request(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    http_agent()
        .get(url)
        .config()
        .http_status_as_error(false)
        .build()
}

/// Read a `Retry-After` header in its delta-seconds form.
///
/// The RFC also allows an HTTP-date, which this deliberately does not
/// parse: the providers here send delta-seconds, and a date form would
/// bring clock-skew handling along for no gain. An unparseable or absent
/// header simply yields `None`, and the caller falls back to its default
/// cooldown — a missing hint costs precision, never correctness.
fn parse_retry_after(headers: &http::HeaderMap) -> Option<Duration> {
    let raw = headers.get("retry-after")?.to_str().ok()?;
    raw.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// Classify a provider's HTTP status. `None` means the status was a success
/// and the body should be read normally.
///
/// 429 is the explicit "you are over your limit" signal. 503 joins it
/// because it means the same thing operationally — come back later, the
/// service is deliberately not serving you right now — and treating it as a
/// hard failure would burn the failure budget on a provider that told us
/// when to return.
fn classify_status(status: u16, headers: &http::HeaderMap) -> Option<ProviderErrorKind> {
    match status {
        200..=299 => None,
        429 | 503 => Some(ProviderErrorKind::RateLimited {
            retry_after: parse_retry_after(headers),
        }),
        _ => Some(ProviderErrorKind::Unavailable),
    }
}

// ── Types ───────────────────────────────────────────────────────────────────

/// Why a provider call produced no score.
///
/// The distinction is load-bearing rather than cosmetic: it decides how the
/// circuit breaker reacts. Flattening every failure into one string — as
/// this did before — forced the breaker to treat "you are asking too fast,
/// wait 40 minutes" and "the host is unreachable" as the same event, so a
/// routine throttle was answered with a guessed cooldown and two further
/// calls against a quota that was already spent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderError {
    kind: ProviderErrorKind,
    /// Human-readable context for the log line. Never parsed.
    detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderErrorKind {
    /// The provider refused because the caller is over its rate or quota.
    /// `retry_after` carries the provider's own hint, when it sent one.
    RateLimited { retry_after: Option<Duration> },
    /// The provider could not be reached, or failed on its own side.
    Unavailable,
    /// The provider answered, but not in a shape this code understands —
    /// so someone needs to update the parser. Logged distinctly for that
    /// reason, but treated like `Unavailable` by the breaker: backing off
    /// from a provider whose answers are unusable is still correct.
    Malformed,
}

impl ProviderError {
    /// Test-only: in production a throttle is never constructed by hand,
    /// it is always classified from a real response status by
    /// `classify_status` and built through `from_kind`. Tests need to
    /// produce one without a network round trip.
    #[cfg(test)]
    fn rate_limited(retry_after: Option<Duration>, detail: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::RateLimited { retry_after },
            detail: detail.into(),
        }
    }
    fn unavailable(detail: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Unavailable,
            detail: detail.into(),
        }
    }
    fn malformed(detail: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Malformed,
            detail: detail.into(),
        }
    }
    /// Build from a classified status, attaching the caller's context.
    fn from_kind(kind: ProviderErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

/// Why an IP was blocked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum BlockReason {
    /// Abuse confidence score exceeded threshold.
    Reputation { score: u8, provider: &'static str },
    /// IP is a known Tor exit node.
    TorExit,
    /// IP is a known VPN endpoint.
    Vpn,
    /// IP is from a blocked country.
    Geo { country: String },
}

/// Result of an IP reputation check.
#[derive(Debug, Clone, Serialize)]
pub struct ReputationResult {
    /// Abuse confidence score (0–100). Higher = more likely malicious.
    pub score: u8,
    /// Which provider returned this result.
    pub provider: &'static str,
    /// Whether this IP should be blocked based on the configured threshold.
    pub blocked: bool,
}

/// Configuration for IP reputation checking.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct IpReputationConfig {
    /// Enable IP reputation checking. Default false.
    pub enabled: bool,
    /// Abuse confidence score threshold (0–100). IPs at or above this score
    /// are blocked. Default 80.
    pub block_threshold: u8,
    /// Cache TTL in seconds. Default 3600 (1 hour).
    pub cache_ttl_secs: u64,
    /// AbuseIPDB API key. If set, enables AbuseIPDB lookups.
    pub abuseipdb_key: Option<String>,
    /// CrowdSec Local API URL (e.g. "http://localhost:8080").
    /// If set, enables CrowdSec lookups.
    pub crowdsec_url: Option<String>,
    /// CrowdSec API key (bouncer key).
    pub crowdsec_key: Option<String>,
    /// GetIPIntel contact email. If set, enables free ML-based proxy/VPN detection.
    /// See https://getipintel.net/ — 15 req/min free tier.
    pub getipintel_email: Option<String>,
    /// AbuseIPDB checks allowed per day. `None` or `0` uses the free
    /// tier's `ABUSEIPDB_DEFAULT_DAILY_QUOTA`; raise it to match a paid
    /// plan. Set from the provider's own published figure — the point is
    /// to stay inside the allowance rather than discover it via a 429.
    pub abuseipdb_daily_quota: Option<u32>,
    /// GetIPIntel checks allowed per minute. `None` or `0` uses the free
    /// tier's `GETIPINTEL_DEFAULT_MINUTE_QUOTA`.
    pub getipintel_minute_quota: Option<u32>,
    /// Skip reputation checks for loopback/private IPs. Default true.
    pub skip_private: bool,
    /// Block known Tor exit nodes. Independent of reputation providers.
    pub block_tor: bool,
    /// Block known VPN IPs (requires a provider that supports VPN detection).
    pub block_vpn: bool,
    /// Path to a GeoIP MMDB file (e.g. DB-IP Lite). If set, enables country filtering.
    pub geoip_path: Option<String>,
    /// Country codes to block (ISO 3166-1 alpha-2).
    pub geoip_blocked_countries: Vec<String>,
    /// Country codes to allow (if non-empty, only these are allowed).
    pub geoip_allowed_countries: Vec<String>,
}

impl IpReputationConfig {
    pub fn has_any_provider(&self) -> bool {
        self.enabled
            && (self.abuseipdb_key.is_some()
                || (self.crowdsec_url.is_some() && self.crowdsec_key.is_some())
                || self.getipintel_email.is_some())
    }

    /// Whether any protection is active (providers, tor, vpn, or geoip).
    pub fn has_any_protection(&self) -> bool {
        self.enabled
            && (self.has_any_provider()
                || self.block_tor
                || self.block_vpn
                || self.geoip_path.is_some())
    }
}

// ── Provider trait ──────────────────────────────────────────────────────────

/// A provider that can check an IP's reputation.
trait ReputationProvider: Send + Sync {
    /// Provider name for logging/diagnostics.
    fn name(&self) -> &'static str;
    /// Check an IP address. Returns a score 0–100.
    /// Called on a blocking thread — may do synchronous HTTP.
    ///
    /// The error's `kind` decides how the circuit breaker reacts, so
    /// implementations must classify honestly: a refusal for being over
    /// quota is `RateLimited`, not `Unavailable`.
    fn check(&self, ip: IpAddr) -> Result<u8, ProviderError>;
}

// ── Circuit breaker ─────────────────────────────────────────────────────────

/// Consecutive failures from one provider before its breaker opens.
const BREAKER_FAILURE_THRESHOLD: u32 = 3;

/// How long a provider stays skipped once its breaker opens. Long enough
/// that a real outage costs a handful of calls per minute rather than one
/// per uncached IP; short enough that recovery is noticed promptly.
const BREAKER_COOLDOWN: Duration = Duration::from_secs(60);

/// How long a half-open probe may stay outstanding before another caller is
/// allowed to take it over. Comfortably longer than `http_agent`'s 5s global
/// timeout, so a probe that is merely slow is never displaced by a second
/// one; short enough that a probe lost some other way (a caller that never
/// reports back) can't leave the provider skipped forever — which would be
/// the same silent-disarm failure the list-fetch paths guard against.
const BREAKER_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Bounds applied to a provider-supplied `Retry-After` before it becomes a
/// cooldown. A daily quota legitimately resets up to a day out, so the
/// ceiling has to be generous; the floor stops a `Retry-After: 0` from
/// turning the breaker into a no-op and putting us straight back into the
/// hammering this exists to prevent. A value outside the range is clamped
/// rather than discarded — the provider is still telling us something
/// useful, just imprecisely.
///
/// A long cooldown is not a trap: any settings change rebuilds the checker,
/// which starts every breaker closed again, so an admin who fixes the cause
/// (raises their plan, corrects a key) is never left waiting it out.
const RETRY_AFTER_MIN: Duration = Duration::from_secs(1);
const RETRY_AFTER_MAX: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BreakerPhase {
    /// Calls go through.
    Closed,
    /// Calls are skipped outright until `until`.
    Open { until: Instant },
    /// One caller is trying the provider again after a cooldown; every
    /// other caller skips until it reports back. Without this phase, a
    /// cooldown expiry would release the whole waiting population at the
    /// provider at once and park every one of them for the full timeout.
    Probing { since: Instant },
}

struct BreakerState {
    phase: BreakerPhase,
    consecutive_failures: u32,
}

/// Per-provider circuit breaker.
///
/// A reputation-provider outage is provider-wide, not IP-specific: with no
/// breaker, *every* uncached IP gets its own doomed request, each parking a
/// blocking-pool thread — shared with argon2id login hashing — for the full
/// HTTP timeout. Caching failures per IP would not help, because the IPs are
/// all different; what has to be remembered is that the *provider* is down.
///
/// So: `BREAKER_FAILURE_THRESHOLD` consecutive failures open the breaker,
/// and while it's open `allow_attempt` returns false and the provider is
/// skipped with no network call at all. After `cooldown`, exactly one caller
/// is handed a probe; if it succeeds the breaker closes, if it fails the
/// cooldown restarts.
///
/// State lives on the checker, so a settings-triggered rebuild starts every
/// provider closed again. That is the wanted behaviour: a rebuild usually
/// means an admin changed something (possibly the very credential that was
/// failing), and the cost of being wrong is one probe.
struct CircuitBreaker {
    state: Mutex<BreakerState>,
    failure_threshold: u32,
    cooldown: Duration,
    probe_timeout: Duration,
}

impl CircuitBreaker {
    fn new(failure_threshold: u32, cooldown: Duration, probe_timeout: Duration) -> Self {
        Self {
            state: Mutex::new(BreakerState {
                phase: BreakerPhase::Closed,
                consecutive_failures: 0,
            }),
            failure_threshold,
            cooldown,
            probe_timeout,
        }
    }

    /// Whether the breaker is currently holding this provider out of
    /// rotation, WITHOUT claiming a probe or advancing any phase.
    ///
    /// Deliberately separate from `allow_attempt`, which is not a pure
    /// query — it transitions a finished cooldown into `Probing` so exactly
    /// one caller takes the probe. A status endpoint calling that would
    /// silently consume the probe that a real request should have had.
    fn is_paused(&self, now: Instant) -> bool {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match s.phase {
            BreakerPhase::Closed => false,
            BreakerPhase::Open { until } => now < until,
            // Someone is mid-probe; the provider is not being called by
            // anyone else, so from the outside it is still paused.
            BreakerPhase::Probing { since } => {
                now.saturating_duration_since(since) < self.probe_timeout
            }
        }
    }

    /// Whether this provider should be called right now. Takes `now` rather
    /// than reading the clock itself so the phase transitions are testable
    /// without waiting out a real cooldown.
    ///
    /// Not a pure query — the transition out of a finished cooldown happens
    /// here, under the lock, so that exactly one caller claims the probe.
    fn allow_attempt(&self, now: Instant) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match s.phase {
            BreakerPhase::Closed => true,
            BreakerPhase::Open { until } if now < until => false,
            // Cooldown finished — this caller takes the probe.
            BreakerPhase::Open { .. } => {
                s.phase = BreakerPhase::Probing { since: now };
                true
            }
            // Someone else is already probing; skip rather than pile on.
            BreakerPhase::Probing { since }
                if now.saturating_duration_since(since) < self.probe_timeout =>
            {
                false
            }
            // The outstanding probe aged out without reporting back — take it over.
            BreakerPhase::Probing { .. } => {
                s.phase = BreakerPhase::Probing { since: now };
                true
            }
        }
    }

    /// The provider answered. Close the breaker and forget the failure run.
    fn record_success(&self, provider: &'static str) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let was_degraded = s.phase != BreakerPhase::Closed || s.consecutive_failures > 0;
        s.phase = BreakerPhase::Closed;
        s.consecutive_failures = 0;
        if was_degraded {
            tracing::info!(provider, "reputation provider recovered — resuming checks");
        }
    }

    /// The provider failed. Open the breaker once the run of consecutive
    /// failures reaches the threshold.
    fn record_failure(&self, provider: &'static str, kind: ProviderErrorKind, now: Instant) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.consecutive_failures = s.consecutive_failures.saturating_add(1);

        // A `RateLimited` refusal opens the breaker on the FIRST one, for
        // as long as the provider asked. It is not a symptom needing
        // confirmation by two more identical refusals: the provider said
        // explicitly that we are over the line, and those two extra calls
        // would land against the very quota that is already spent.
        // Anything else could be a blip, so it still has to establish a
        // run of `failure_threshold` consecutive failures first.
        let cooldown = match kind {
            ProviderErrorKind::RateLimited { retry_after } => Some(
                retry_after
                    .unwrap_or(self.cooldown)
                    .clamp(RETRY_AFTER_MIN, RETRY_AFTER_MAX),
            ),
            _ if s.consecutive_failures >= self.failure_threshold => Some(self.cooldown),
            _ => None,
        };

        if let Some(cooldown) = cooldown {
            let reopening = matches!(s.phase, BreakerPhase::Open { .. });
            // `checked_add` rather than `+`: an `Instant` overflow would
            // panic on the request path. Falling back to `now` just means
            // the cooldown is already spent, so the next caller probes.
            let until = now.checked_add(cooldown).unwrap_or(now);
            s.phase = BreakerPhase::Open { until };
            if !reopening {
                let cooldown_secs = cooldown.as_secs();
                match kind {
                    ProviderErrorKind::RateLimited { retry_after } => tracing::warn!(
                        provider,
                        cooldown_secs,
                        hinted = retry_after.is_some(),
                        "reputation provider rate-limited this instance — pausing it until the limit clears"
                    ),
                    _ => tracing::warn!(
                        provider,
                        failures = s.consecutive_failures,
                        cooldown_secs,
                        "reputation provider failing repeatedly — skipping it until the cooldown expires"
                    ),
                }
            }
        } else {
            // Still under the threshold, so the provider stays usable. Only
            // reachable from `Closed` in practice — a probe is handed out
            // only after the threshold has already been passed — but if a
            // lower threshold ever made it reachable from `Probing`,
            // releasing the probe is right: holding it would lock other
            // callers out of a provider this code just judged healthy.
            s.phase = BreakerPhase::Closed;
        }
    }
}

// ── Provider status (for the admin dashboard) ───────────────────────────────

/// Whether a configured provider is actually being consulted right now.
///
/// A provider can be fully configured and still contributing nothing —
/// paused by its circuit breaker, or held back because this instance is at
/// the provider's published call allowance. Both used to be invisible: the
/// dashboard counted configured providers, so the reputation layer read
/// the same whether all of them were answering or none were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderState {
    /// Being called normally.
    Active,
    /// This instance is at the provider's call allowance, so calls are
    /// being withheld on purpose. Not a fault — the budget working.
    QuotaSpent,
    /// The circuit breaker is holding it out of rotation: it was failing,
    /// or it refused us for asking too fast.
    Paused,
}

/// One configured provider's live state, for the admin dashboard.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct ProviderStatus {
    /// The provider's stable identifier ("abuseipdb", "crowdsec", "getipintel").
    pub name: String,
    pub state: ProviderState,
}

// ── Call budget ─────────────────────────────────────────────────────────────

/// A provider's published call allowance: `calls` per `per`.
///
/// These limits are declared rather than discovered because their *shape*
/// differs per provider and a daily allowance cannot be learned safely —
/// spend it exploring in the morning and you are refused until midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallQuota {
    pub calls: u32,
    pub per: Duration,
}

/// AbuseIPDB's free tier. Paid plans are larger; see
/// `IpReputationConfig::abuseipdb_daily_quota` for the override.
const ABUSEIPDB_DEFAULT_DAILY_QUOTA: u32 = 1_000;

/// GetIPIntel's free tier with a contact email, as its own docs state and
/// as the `GetIpIntel` comment above records: 15 requests/minute.
const GETIPINTEL_DEFAULT_MINUTE_QUOTA: u32 = 15;

impl CallQuota {
    fn per_day(calls: u32) -> Self {
        Self {
            calls,
            per: Duration::from_secs(24 * 3600),
        }
    }
    fn per_minute(calls: u32) -> Self {
        Self {
            calls,
            per: Duration::from_secs(60),
        }
    }

    /// Sustained refill rate, in calls per second.
    fn refill_per_sec(&self) -> f64 {
        let secs = self.per.as_secs_f64();
        if secs <= 0.0 {
            return 0.0;
        }
        f64::from(self.calls) / secs
    }

    /// How many calls may land back to back: one minute's worth of the
    /// sustained rate, floored at 1 and capped at the whole allowance.
    ///
    /// For a per-minute allowance this is the provider's own window, so a
    /// flurry of first-time visitors is served exactly as the provider
    /// intends. For a per-DAY allowance it comes out at 1, and that is the
    /// point: a bucket able to burst a full day's quota would let us spend
    /// 1,000 calls at once and then another 1,000 as it refilled — up to
    /// 2,000 inside the provider's own fixed 24-hour accounting window,
    /// which is the refusal this whole mechanism exists to avoid.
    fn burst_capacity(&self) -> u32 {
        let per_minute = self.refill_per_sec() * 60.0;
        (per_minute.floor() as u32).clamp(1, self.calls.max(1))
    }
}

/// Keeps a provider's call rate inside the allowance it publishes, so the
/// limit is something this instance observes rather than something it
/// discovers by being refused.
///
/// Backed by the crate's existing `TokenBucket` (single-keyed): a burst up
/// to `burst_capacity`, then the sustained rate. Being over budget is a
/// designed, reportable state — see `is_exhausted`, which the firewall
/// status surfaces — not a failure, so it never touches the circuit
/// breaker.
struct CallBudget {
    quota: CallQuota,
    bucket: crate::rate_limit::token::TokenBucket<()>,
    /// Whether the most recent decision was a refusal. Only there so the
    /// log fires on the transition into and out of being over budget,
    /// instead of once per skipped request.
    exhausted: std::sync::atomic::AtomicBool,
}

impl CallBudget {
    fn new(quota: CallQuota) -> Self {
        Self {
            bucket: crate::rate_limit::token::TokenBucket::new(
                quota.burst_capacity(),
                quota.refill_per_sec(),
            ),
            quota,
            exhausted: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Spend one call if the budget allows. Takes `now` so the refill maths
    /// is testable without waiting out a real window.
    fn allow_at(&self, provider: &'static str, now: Instant) -> bool {
        use std::sync::atomic::Ordering;
        let allowed = self.bucket.check_at((), now);
        // `swap` rather than load-then-store: two threads arriving at the
        // same edge must produce one log line, not two.
        if self.exhausted.swap(!allowed, Ordering::AcqRel) != !allowed {
            if allowed {
                tracing::info!(provider, "reputation provider back inside its call budget");
            } else {
                tracing::warn!(
                    provider,
                    calls = self.quota.calls,
                    per_secs = self.quota.per.as_secs(),
                    "reputation provider call budget spent — skipping it rather than being refused"
                );
            }
        }
        allowed
    }

    /// Whether the budget is currently spent. Read by the firewall status
    /// so an admin sees "quota spent" as a state instead of inferring it
    /// from a quiet layer.
    fn is_exhausted(&self) -> bool {
        self.exhausted.load(std::sync::atomic::Ordering::Acquire)
    }
}

/// A reputation provider together with the breaker that decides whether
/// calling it right now is worth a blocking thread, and the budget that
/// keeps this instance inside the provider's published allowance.
struct ProviderSlot {
    provider: Box<dyn ReputationProvider>,
    breaker: CircuitBreaker,
    /// `None` for a provider with nothing to ration — CrowdSec is
    /// self-hosted, so its only limit is the operator's own hardware.
    budget: Option<CallBudget>,
}

impl ProviderSlot {
    fn new(provider: Box<dyn ReputationProvider>, quota: Option<CallQuota>) -> Self {
        Self {
            provider,
            breaker: CircuitBreaker::new(
                BREAKER_FAILURE_THRESHOLD,
                BREAKER_COOLDOWN,
                BREAKER_PROBE_TIMEOUT,
            ),
            budget: quota.map(CallBudget::new),
        }
    }
}

// ── AbuseIPDB provider ─────────────────────────────────────────────────────

struct AbuseIpDb {
    api_key: zeroize::Zeroizing<String>,
}

impl AbuseIpDb {
    fn new(api_key: String) -> Self {
        Self {
            api_key: zeroize::Zeroizing::new(api_key),
        }
    }
}

#[derive(Deserialize)]
struct AbuseIpDbResponse {
    data: AbuseIpDbData,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AbuseIpDbData {
    abuse_confidence_score: u8,
}

impl ReputationProvider for AbuseIpDb {
    fn name(&self) -> &'static str {
        "abuseipdb"
    }

    fn check(&self, ip: IpAddr) -> Result<u8, ProviderError> {
        let resp = provider_request("https://api.abuseipdb.com/api/v2/check")
            .query("ipAddress", ip.to_string())
            .query("maxAgeInDays", "90")
            .header("Key", self.api_key.as_str())
            .header("Accept", "application/json")
            .call()
            .map_err(|e| ProviderError::unavailable(format!("abuseipdb request failed: {e}")))?;

        // A daily quota is what AbuseIPDB's free tier bounds, so this is
        // the branch a busy site meets first — and the one whose
        // `Retry-After` is worth honouring, since it points at the quota
        // reset rather than at a guess.
        let status = resp.status().as_u16();
        if let Some(kind) = classify_status(status, resp.headers()) {
            return Err(ProviderError::from_kind(
                kind,
                format!("abuseipdb returned HTTP {status}"),
            ));
        }

        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| ProviderError::unavailable(format!("abuseipdb read failed: {e}")))?;

        let body: AbuseIpDbResponse = serde_json::from_str(&text)
            .map_err(|e| ProviderError::malformed(format!("abuseipdb parse failed: {e}")))?;

        Ok(body.data.abuse_confidence_score)
    }
}

// ── CrowdSec provider ──────────────────────────────────────────────────────

struct CrowdSec {
    base_url: String,
    api_key: zeroize::Zeroizing<String>,
}

impl CrowdSec {
    fn new(base_url: String, api_key: String) -> Self {
        let base_url = base_url.trim_end_matches('/').to_string();
        Self {
            base_url,
            api_key: zeroize::Zeroizing::new(api_key),
        }
    }
}

#[derive(Deserialize)]
struct CrowdSecDecision {
    #[serde(rename = "type")]
    decision_type: String, // "ban", "captcha", etc.
}

impl ReputationProvider for CrowdSec {
    fn name(&self) -> &'static str {
        "crowdsec"
    }

    fn check(&self, ip: IpAddr) -> Result<u8, ProviderError> {
        let url = format!("{}/v1/decisions", self.base_url);
        let resp = provider_request(&url)
            .query("ip", ip.to_string())
            .header("X-Api-Key", self.api_key.as_str())
            .header("Accept", "application/json")
            .call()
            .map_err(|e| ProviderError::unavailable(format!("crowdsec request failed: {e}")))?;

        // CrowdSec is self-hosted, so it has no quota to exceed and this
        // classification will realistically only ever produce
        // `Unavailable`. Classifying anyway costs nothing and keeps every
        // provider reading the same way — and a CrowdSec behind someone
        // else's reverse proxy can still be handed a 503.
        let status = resp.status().as_u16();
        if let Some(kind) = classify_status(status, resp.headers()) {
            return Err(ProviderError::from_kind(
                kind,
                format!("crowdsec returned HTTP {status}"),
            ));
        }

        // CrowdSec returns null/empty array if no decisions, or an array of decisions
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| ProviderError::unavailable(format!("crowdsec read failed: {e}")))?;

        if text.trim() == "null" || text.trim() == "[]" || text.is_empty() {
            return Ok(0); // Clean IP
        }

        let decisions: Vec<CrowdSecDecision> = serde_json::from_str(&text)
            .map_err(|e| ProviderError::malformed(format!("crowdsec parse failed: {e}")))?;

        if decisions.iter().any(|d| d.decision_type == "ban") {
            Ok(100) // Banned = max score
        } else if !decisions.is_empty() {
            Ok(75) // Has decisions but not banned (e.g. captcha)
        } else {
            Ok(0)
        }
    }
}

// ── GetIPIntel provider ───────────────────────────────────────────────────

/// Free ML-based VPN/proxy detection via getipintel.net.
/// Returns a probability 0.0–1.0 that an IP is a proxy/VPN.
/// No API key needed, but a contact email is required for rate limiting.
/// Free tier: 15 requests/minute (500/day without contact email).
struct GetIpIntel {
    contact_email: String,
}

impl GetIpIntel {
    fn new(contact_email: String) -> Self {
        Self { contact_email }
    }
}

impl ReputationProvider for GetIpIntel {
    fn name(&self) -> &'static str {
        "getipintel"
    }

    fn check(&self, ip: IpAddr) -> Result<u8, ProviderError> {
        let url = format!(
            "https://check.getipintel.net/check.php?ip={}&contact={}&format=json",
            ip, self.contact_email
        );
        // Error messages must NOT include the full URL — it contains the
        // admin's contact email as a query parameter.
        let resp = provider_request(&url).call().map_err(|_| {
            ProviderError::unavailable(format!("getipintel request failed for {ip}"))
        })?;

        // The 15 requests/minute free tier is low enough that ordinary
        // traffic reaches it — sixteen first-time visitors inside one
        // minute is a shared link, not an attack — so this is the branch
        // that actually fires in production, not a corner case.
        let status = resp.status().as_u16();
        if let Some(kind) = classify_status(status, resp.headers()) {
            return Err(ProviderError::from_kind(
                kind,
                format!("getipintel returned HTTP {status}"),
            ));
        }

        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| ProviderError::unavailable(format!("getipintel read failed: {e}")))?;

        #[derive(Deserialize)]
        struct GetIpIntelResponse {
            result: String,
            status: String,
        }

        let body: GetIpIntelResponse = serde_json::from_str(&text)
            .map_err(|e| ProviderError::malformed(format!("getipintel parse failed: {e}")))?;

        // getipintel also signals failures in-band, in a 200 body. Which
        // of its documented negative result codes mean "throttled" is not
        // pinned down here — treating them all as `Unavailable` keeps this
        // honest rather than guessing a classification, and the HTTP 429
        // above already covers the rate-limit path the free tier actually
        // takes.
        if body.status != "success" {
            return Err(ProviderError::unavailable(format!(
                "getipintel error: status={}",
                body.status
            )));
        }

        // result is a probability 0.0–1.0, convert to 0–100 score
        let probability: f64 = body
            .result
            .parse()
            .map_err(|e| ProviderError::malformed(format!("getipintel score parse failed: {e}")))?;

        if probability < 0.0 {
            return Err(ProviderError::unavailable(format!(
                "getipintel returned negative: {probability}"
            )));
        }

        Ok((probability.min(1.0) * 100.0) as u8)
    }
}

// ── Tor exit node list ──────────────────────────────────────────────────────

const TOR_EXIT_LIST_URL: &str = "https://check.torproject.org/exit-addresses";

/// In-memory set of known Tor exit node IPs, refreshed periodically.
pub struct TorExitList {
    ips: Mutex<HashSet<IpAddr>>,
    last_fetch: Mutex<Option<Instant>>,
}

impl Default for TorExitList {
    fn default() -> Self {
        Self::new()
    }
}

impl TorExitList {
    pub fn new() -> Self {
        Self {
            ips: Mutex::new(HashSet::new()),
            last_fetch: Mutex::new(None),
        }
    }

    /// Check if an IP is a known Tor exit node.
    pub fn contains(&self, ip: &IpAddr) -> bool {
        let set = self.ips.lock().unwrap_or_else(|e| e.into_inner());
        set.contains(ip)
    }

    /// Number of exit node IPs currently loaded. `0` both immediately
    /// after construction (before the first fetch completes) and if every
    /// fetch since then has come back empty and been rejected by
    /// `apply_fetch_result` — callers that need to tell "never loaded" or
    /// "stuck empty" apart from "this layer isn't active" should check
    /// `IpReputationChecker::tor_list_len` instead, which wraps this in an
    /// `Option`.
    pub fn count(&self) -> usize {
        self.ips.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Fetch the latest exit node list from the Tor Project.
    /// Safe to call frequently — internally rate-limited to once per hour.
    pub fn refresh(&self) {
        // Rate-limit fetches to once per hour
        {
            let last = self.last_fetch.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ts) = *last
                && ts.elapsed() < Duration::from_secs(3600)
            {
                return;
            }
        }

        self.apply_fetch_result(Self::fetch_list());
    }

    /// Apply the outcome of a list fetch: install a non-empty result, but
    /// keep whatever is already loaded on a zero-entry result. A 4xx/5xx
    /// status is not what this guards against: `ureq` is left on its
    /// default `http_status_as_error: true`, so an error status already
    /// surfaces as `Err` and takes the arm below, never this one. What a
    /// zero-entry `Ok` actually means is a *200* response whose body isn't
    /// the expected `ExitAddress <ip> <date> <time>` format — e.g. the Tor
    /// Project changes the export layout — which genuinely does parse to
    /// zero entries and would look like a normal, successful refresh.
    /// Installing that over a good list would silently disarm the layer.
    /// Either way the rate-limit clock still resets: a broken URL is
    /// retried on the normal hourly cadence, not hammered every tick.
    ///
    /// Split out from `refresh` so this decision is unit-testable without
    /// a real network fetch.
    fn apply_fetch_result(&self, result: Result<HashSet<IpAddr>, String>) {
        match result {
            Ok(ips) if ips.is_empty() => {
                *self.last_fetch.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                tracing::warn!(
                    url = TOR_EXIT_LIST_URL,
                    "tor exit list fetch returned zero entries — keeping the previous list, not overwriting it"
                );
            }
            Ok(ips) => {
                let count = ips.len();
                *self.ips.lock().unwrap_or_else(|e| e.into_inner()) = ips;
                *self.last_fetch.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                tracing::info!(count, "tor exit list loaded");
            }
            Err(e) => {
                tracing::warn!(url = TOR_EXIT_LIST_URL, error = %e, "tor exit list fetch failed");
            }
        }
    }

    /// Parse the Tor exit list format. Lines look like:
    /// `ExitAddress 185.220.101.34 2026-03-22 10:15:00`
    fn fetch_list() -> Result<HashSet<IpAddr>, String> {
        let resp = list_fetch_request(TOR_EXIT_LIST_URL)
            .call()
            .map_err(|e| format!("tor list fetch failed: {e}"))?;

        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| format!("tor list read failed: {e}"))?;

        Ok(parse_tor_exit_list(&text))
    }
}

/// Parse Tor exit list text into a set of IPs.
/// Public for testing.
pub fn parse_tor_exit_list(text: &str) -> HashSet<IpAddr> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with("ExitAddress ") {
                // Format: "ExitAddress <IP> <date> <time>"
                line.split_whitespace().nth(1)?.parse::<IpAddr>().ok()
            } else {
                None
            }
        })
        .collect()
}

// ── Block log (recent blocks for the admin dashboard) ───────────────────────

/// Which protection layer produced a block — a closed set, not free text.
/// Serializes to the flat wire strings this dashboard has always sent:
/// "reputation"/"tor"/"vpn"/"geo".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum BlockEventReason {
    Reputation,
    Tor,
    Vpn,
    Geo,
}

impl BlockEventReason {
    /// The same flat string this variant serializes to — for the one place
    /// that needs a borrowed `&str` instead of the enum (the persistent
    /// connection-log write, which stores a plain TEXT column).
    pub fn as_str(&self) -> &'static str {
        match self {
            BlockEventReason::Reputation => "reputation",
            BlockEventReason::Tor => "tor",
            BlockEventReason::Vpn => "vpn",
            BlockEventReason::Geo => "geo",
        }
    }
}

/// A recorded block event for the admin dashboard.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct BlockEvent {
    pub ip: String,
    pub reason: BlockEventReason,
    pub score: Option<u8>,
    pub provider: &'static str,
    pub timestamp: i64, // unix seconds
    pub hits: u32,
    /// ISO 3166-1 alpha-2 country code (from GeoIP lookup, if available)
    pub country: Option<String>,
}

/// A pending occurrence delta for one (ip, reason) pair, queued by
/// `record_block_at` and drained by the flush loop into a single DB
/// UPSERT instead of one row-write per occurrence. Internal to the flush
/// pipeline — never serialized to the API, so no schema derives.
#[derive(Debug, Clone)]
pub struct PendingBlockFlush {
    pub ip: String,
    pub reason: BlockEventReason,
    pub score: Option<u8>,
    pub provider: &'static str,
    pub country: Option<String>,
    pub occurrences: u32,
}

/// In-memory log of recent blocks + counters.
pub struct BlockLog {
    events: Mutex<Vec<BlockEvent>>,
    /// Counters: reputation_blocks, tor_blocks, geo_blocks, allowed
    counters: Mutex<BlockCounters>,
    max_events: usize,
    /// The single most recent block occurrence, refreshed on every call to
    /// `record_block_at` — including dedup hits on an IP that's already logged.
    last: Mutex<Option<BlockEvent>>,
    /// Block occurrences bucketed by the hour they happened in, oldest first,
    /// capped at the most recent 24 hours.
    hourly: Mutex<std::collections::VecDeque<HourlyBucket>>,
    /// Occurrence deltas queued for the next DB flush, keyed by (ip, reason).
    /// Drained (swapped out, not cloned) by `drain_pending`. Bounded at
    /// `MAX_PENDING_PAIRS` distinct pairs — see `record_block_at`.
    pending: Mutex<HashMap<(String, BlockEventReason), PendingBlockFlush>>,
}

#[derive(Debug, Clone, Default, Serialize, schemars::JsonSchema)]
pub struct BlockCounters {
    pub reputation: u64,
    pub tor: u64,
    pub geo: u64,
    pub vpn: u64,
    pub allowed: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
}

/// Block counts for a single hour, keyed by the hour's start (unix seconds,
/// truncated to the hour). Powers the admin dashboard's activity-over-time
/// chart.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct HourlyBucket {
    pub hour_start: i64,
    pub reputation: u64,
    pub tor: u64,
    pub vpn: u64,
    pub geo: u64,
}

impl BlockLog {
    /// Hard cap on distinct (ip, reason) pairs the pending-flush map may
    /// hold between drains. Bounds worst-case memory under a sustained
    /// attack spraying many distinct source IPs; once the cap is hit,
    /// `record_block_at` drops brand-new pairs (existing pairs keep
    /// accumulating normally) until the next `drain_pending` frees space.
    const MAX_PENDING_PAIRS: usize = 10_000;

    pub fn new(max_events: usize) -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            counters: Mutex::new(BlockCounters::default()),
            max_events,
            last: Mutex::new(None),
            hourly: Mutex::new(std::collections::VecDeque::new()),
            pending: Mutex::new(HashMap::new()),
        }
    }

    /// Record a block event. Deduplicates by IP — if already blocked,
    /// increments the hit count instead of adding a new entry.
    pub fn record_block(&self, ip: IpAddr, reason: BlockReason) {
        self.record_block_with_country(ip, reason, None);
    }

    /// Record a block event with an optional country code, timestamped now.
    pub fn record_block_with_country(
        &self,
        ip: IpAddr,
        reason: BlockReason,
        country: Option<String>,
    ) {
        let ts = chrono::Utc::now().timestamp();
        self.record_block_at(ip, reason, country, ts);
    }

    /// Record a block event at an explicit unix-seconds timestamp — the
    /// deterministic-time entry point (used directly by tests, and by
    /// `record_block_with_country` which supplies `Utc::now()`).
    ///
    /// Deduplicates by IP: if the IP is already in the event log, this
    /// increments its hit count instead of adding a new row. The last-block
    /// record and hourly ring are refreshed on *every* call regardless of
    /// dedup — they track occurrences, not unique IPs.
    ///
    /// Assumes `ts` is non-decreasing across successive calls (production
    /// callers only ever pass `Utc::now()`). The hourly ring only compares
    /// the new bucket against `ring.back()`, so a `ts` that goes backward
    /// can open a duplicate `hour_start` bucket instead of folding into the
    /// existing one, breaking the oldest-first ordering `hourly_blocks()`
    /// promises.
    pub fn record_block_at(
        &self,
        ip: IpAddr,
        reason: BlockReason,
        country: Option<String>,
        ts: i64,
    ) {
        let ip_str = ip.to_string();

        // Update counters
        {
            let mut c = self.counters.lock().unwrap_or_else(|e| e.into_inner());
            match &reason {
                BlockReason::Reputation { .. } => c.reputation += 1,
                BlockReason::TorExit => c.tor += 1,
                BlockReason::Vpn => c.vpn += 1,
                BlockReason::Geo { .. } => c.geo += 1,
            }
        }

        // This occurrence's event fields — reused for the fresh event row
        // (new IPs only), the last-block snapshot (every occurrence), and
        // the pending-flush queue below.
        let (event_reason, score, provider, block_country) = match &reason {
            BlockReason::Reputation { score, provider } => (
                BlockEventReason::Reputation,
                Some(*score),
                *provider,
                country.clone(),
            ),
            BlockReason::TorExit => (BlockEventReason::Tor, None, "tor-list", country.clone()),
            BlockReason::Vpn => (BlockEventReason::Vpn, None, "vpn-list", country.clone()),
            BlockReason::Geo { country: c } => {
                (BlockEventReason::Geo, None, "geoip", Some(c.clone()))
            }
        };

        // Queue this occurrence for the next DB flush. Keyed by (ip, reason)
        // so N occurrences between flush ticks collapse into one UPSERT
        // carrying an occurrence delta, instead of N row-writes. Repeat
        // occurrences of the same pair overwrite score/provider/country with
        // this occurrence's values (latest wins) and bump the count. Once
        // `MAX_PENDING_PAIRS` distinct pairs are queued, a brand-new pair is
        // dropped rather than growing the map without bound — this only
        // delays that pair's DB flush until the next drain frees capacity;
        // the in-memory dashboard log (events/last/hourly/counters) below is
        // completely unaffected.
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            let key = (ip_str.clone(), event_reason);
            if let Some(entry) = pending.get_mut(&key) {
                // Saturating, not wrapping: sustained attack traffic can
                // push the same (ip, reason) pair's count to u32::MAX
                // between flush ticks (independently of `requeue`'s own
                // saturating merge below) — a plain `+=` would silently
                // wrap in release or panic in debug, the latter on the
                // request path itself.
                entry.occurrences = entry.occurrences.saturating_add(1);
                entry.score = score;
                entry.provider = provider;
                entry.country = block_country.clone();
            } else if pending.len() < Self::MAX_PENDING_PAIRS {
                pending.insert(
                    key,
                    PendingBlockFlush {
                        ip: ip_str.clone(),
                        reason: event_reason,
                        score,
                        provider,
                        country: block_country.clone(),
                        occurrences: 1,
                    },
                );
            }
        }

        let hits = {
            let mut events = self.events.lock().unwrap_or_else(|e| e.into_inner());

            // Deduplicate: if same IP already in log, increment hits
            if let Some(existing) = events.iter_mut().find(|e| e.ip == ip_str) {
                existing.hits += 1;
                existing.timestamp = ts;
                // Update country if we have it now and didn't before
                if existing.country.is_none() && country.is_some() {
                    existing.country = country;
                }
                existing.hits
            } else {
                events.push(BlockEvent {
                    ip: ip_str.clone(),
                    reason: event_reason,
                    score,
                    provider,
                    timestamp: ts,
                    hits: 1,
                    country: block_country.clone(),
                });

                // Cap size
                if events.len() > self.max_events {
                    events.remove(0);
                }

                1
            }
        };

        // last-block record: always a fresh clone with the current ts + updated hits
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(BlockEvent {
            ip: ip_str,
            reason: event_reason,
            score,
            provider,
            timestamp: ts,
            hits,
            country: block_country,
        });

        // hourly ring
        let hour = ts - ts.rem_euclid(3600);
        let mut ring = self.hourly.lock().unwrap_or_else(|e| e.into_inner());
        if ring.back().map(|b| b.hour_start) != Some(hour) {
            ring.push_back(HourlyBucket {
                hour_start: hour,
                reputation: 0,
                tor: 0,
                vpn: 0,
                geo: 0,
            });
            if ring.len() > 24 {
                ring.pop_front();
            }
        }
        let b = ring.back_mut().unwrap();
        match &reason {
            BlockReason::Reputation { .. } => b.reputation += 1,
            BlockReason::TorExit => b.tor += 1,
            BlockReason::Vpn => b.vpn += 1,
            BlockReason::Geo { .. } => b.geo += 1,
        }
    }

    pub fn record_allowed(&self) {
        let mut c = self.counters.lock().unwrap_or_else(|e| e.into_inner());
        c.allowed += 1;
    }

    pub fn record_cache_hit(&self) {
        let mut c = self.counters.lock().unwrap_or_else(|e| e.into_inner());
        c.cache_hits += 1;
    }

    pub fn record_cache_miss(&self) {
        let mut c = self.counters.lock().unwrap_or_else(|e| e.into_inner());
        c.cache_misses += 1;
    }

    /// Drain all occurrence deltas queued since the last drain, handing
    /// ownership to the caller to persist. Swaps the pending map out for an
    /// empty one under a single lock acquisition — not a clone — so
    /// occurrences recorded after this call belong to the next drain, and a
    /// repeated call with no intervening `record_block_at` returns empty.
    ///
    /// This method only guarantees each occurrence is *drained* exactly
    /// once — it says nothing about persistence. If the caller fails to
    /// write one or more drained entries (e.g. a DB error), it must call
    /// `requeue` with those entries so they retry on the next flush instead
    /// of silently disappearing.
    ///
    /// The pending map is bounded to `MAX_PENDING_PAIRS` distinct (ip,
    /// reason) pairs between drains; see `record_block_at` for the drop
    /// policy once that cap is hit. This does not touch the in-memory
    /// dashboard log (events/last/hourly/counters), which is unbounded by
    /// this cap and keeps its own independent size limits.
    pub fn drain_pending(&self) -> Vec<PendingBlockFlush> {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *pending).into_values().collect()
    }

    /// Put previously drained entries back into the pending map — call this
    /// when the caller fails to persist one or more entries returned by
    /// `drain_pending` (e.g. a DB write error), so a failed flush retries on
    /// the next tick instead of silently losing those occurrences.
    ///
    /// For a pair already back in the map (`record_block_at` queued a fresh
    /// occurrence for it since the drain), the re-queued occurrence count is
    /// ADDED to the existing entry's count, but the existing entry's
    /// score/provider/country are left alone — the map's value is fresher
    /// than the re-queued one, so it wins. For a pair not currently in the
    /// map, the re-queued entry is inserted as-is, subject to the same
    /// `MAX_PENDING_PAIRS` cap as `record_block_at`: a brand-new pair beyond
    /// the cap is dropped. That cap is also the backstop against unbounded
    /// growth while the DB is down — a sustained outage re-queues every
    /// tick's failures, and without the cap that queue would grow without
    /// limit for the duration of the outage.
    pub fn requeue(&self, entries: Vec<PendingBlockFlush>) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for entry in entries {
            let key = (entry.ip.clone(), entry.reason);
            if let Some(existing) = pending.get_mut(&key) {
                // Saturating, not wrapping: a sustained multi-day DB outage
                // can requeue the same pair on every flush tick, and a plain
                // `+=` would silently wrap in release or panic in debug —
                // the latter permanently kills the spawned flush task.
                existing.occurrences = existing.occurrences.saturating_add(entry.occurrences);
            } else if pending.len() < Self::MAX_PENDING_PAIRS {
                pending.insert(key, entry);
            }
            // else: dropped — map is at capacity and this is a brand-new
            // pair; see the cap discussion above.
        }
    }

    /// Get recent block events, sorted by severity (high score first, then Tor, then geo).
    pub fn recent_blocks(&self) -> Vec<BlockEvent> {
        let events = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let mut sorted = events.clone();
        sorted.sort_by(|a, b| {
            // Sort by score descending (None = 0), then by timestamp descending
            let sa = a.score.unwrap_or(0);
            let sb = b.score.unwrap_or(0);
            sb.cmp(&sa).then(b.timestamp.cmp(&a.timestamp))
        });
        sorted
    }

    pub fn counters(&self) -> BlockCounters {
        self.counters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The single most recently blocked occurrence. Unlike `recent_blocks()`,
    /// this refreshes on every block — including a dedup hit against an IP
    /// that's already in the event log.
    pub fn last_block(&self) -> Option<BlockEvent> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Block counts bucketed by hour, oldest first, capped at the most
    /// recent 24 hours. Counts every occurrence (dedup hits included), not
    /// unique IPs — this is an activity-over-time view, not an IP census.
    pub fn hourly_blocks(&self) -> Vec<HourlyBucket> {
        self.hourly
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}

// ── Cache ───────────────────────────────────────────────────────────────────

mod cache;
use cache::ReputationCache;

// ── VPN list (X4BNet) ───────────────────────────────────────────────────────

/// URL for the X4BNet VPN + datacenter IP list (IPv4 CIDR ranges).
const VPN_LIST_URL: &str =
    "https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv4.txt";

/// In-memory set of known VPN/datacenter IP ranges, refreshed periodically.
pub struct VpnList {
    /// Sorted list of (network_u32, prefix_len) for fast matching.
    ranges: Mutex<Vec<(u32, u32)>>,
    last_fetch: Mutex<Option<Instant>>,
}

impl Default for VpnList {
    fn default() -> Self {
        Self::new()
    }
}

impl VpnList {
    pub fn new() -> Self {
        Self {
            ranges: Mutex::new(Vec::new()),
            last_fetch: Mutex::new(None),
        }
    }

    /// Check if an IPv4 address is in a known VPN/datacenter range.
    pub fn contains(&self, ip: &IpAddr) -> bool {
        let IpAddr::V4(v4) = ip else { return false };
        let ip_u32 = u32::from(*v4);
        let ranges = self.ranges.lock().unwrap_or_else(|e| e.into_inner());

        // Binary search for the largest network start <= ip
        let idx = ranges.partition_point(|&(net, _)| net <= ip_u32);
        if idx == 0 {
            return false;
        }
        let (net, prefix) = ranges[idx - 1];
        if prefix > 32 {
            return false;
        }
        let mask = if prefix == 0 {
            0
        } else {
            !0u32 << (32 - prefix)
        };
        (ip_u32 & mask) == (net & mask)
    }

    /// Number of CIDR ranges currently loaded. Same "0 means never-loaded
    /// or stuck-empty, not necessarily off" caveat as `TorExitList::count`
    /// — see `IpReputationChecker::vpn_list_len` for the `Option`-wrapped
    /// version that distinguishes those.
    pub fn count(&self) -> usize {
        self.ranges.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Fetch the latest VPN list. Rate-limited to once per 6 hours.
    pub fn refresh(&self) {
        {
            let last = self.last_fetch.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ts) = *last
                && ts.elapsed() < Duration::from_secs(6 * 3600)
            {
                return;
            }
        }

        self.apply_fetch_result(Self::fetch_list());
    }

    /// Apply the outcome of a list fetch: install a non-empty result, but
    /// keep whatever is already loaded on a zero-entry result — same
    /// rationale as `TorExitList::apply_fetch_result`. This is NOT what
    /// hid the previous (dead, 404-ing) `VPN_LIST_URL`: `ureq` is left on
    /// its default `http_status_as_error: true`, so the 404 already
    /// surfaced as `Err` and took the arm below — every six hours, to
    /// stderr, where nobody was looking — rather than reaching this arm.
    /// What this guards against is a *200* response whose body isn't the
    /// expected CIDR-list format — e.g. X4BNet reorganizes the export path
    /// or line format again — which genuinely does parse to zero ranges
    /// and would look like a normal, successful refresh. Installing that
    /// over a good list would silently disarm the layer. The rate-limit
    /// clock still resets either way, so a broken URL is retried on the
    /// normal 6-hourly cadence, not hammered every tick.
    ///
    /// Split out from `refresh` so this decision is unit-testable without
    /// a real network fetch.
    fn apply_fetch_result(&self, result: Result<Vec<(u32, u32)>, String>) {
        match result {
            Ok(ranges) if ranges.is_empty() => {
                *self.last_fetch.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                tracing::warn!(
                    url = VPN_LIST_URL,
                    "vpn list fetch returned zero entries — keeping the previous list, not overwriting it"
                );
            }
            Ok(ranges) => {
                let count = ranges.len();
                *self.ranges.lock().unwrap_or_else(|e| e.into_inner()) = ranges;
                *self.last_fetch.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                tracing::info!(count, "vpn list loaded");
            }
            Err(e) => {
                tracing::warn!(url = VPN_LIST_URL, error = %e, "vpn list fetch failed");
            }
        }
    }

    fn fetch_list() -> Result<Vec<(u32, u32)>, String> {
        let resp = list_fetch_request(VPN_LIST_URL)
            .call()
            .map_err(|e| format!("vpn list fetch failed: {e}"))?;

        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| format!("vpn list read failed: {e}"))?;

        Ok(parse_vpn_list(&text))
    }
}

/// Parse a VPN CIDR list (one CIDR per line) into sorted (network_u32, prefix) pairs.
pub fn parse_vpn_list(text: &str) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = text
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let parts: Vec<&str> = line.splitn(2, '/').collect();
            if parts.len() != 2 {
                return None;
            }
            let ip: std::net::Ipv4Addr = parts[0].parse().ok()?;
            let prefix: u32 = parts[1].parse().ok()?;
            if prefix > 32 {
                return None;
            }
            let mask = if prefix == 0 {
                0
            } else {
                !0u32 << (32 - prefix)
            };
            Some((u32::from(ip) & mask, prefix)) // normalize to network address
        })
        .collect();

    ranges.sort_unstable();
    ranges.dedup();
    ranges
}

// ── GeoIP (DB-IP Lite MMDB) ──────────────────────────────────────────────────

/// GeoIP country lookup using a MaxMind-format MMDB database.
/// Supports DB-IP Lite (CC-BY-4.0) or any compatible MMDB file.
pub struct GeoIpDb {
    reader: maxminddb::Reader<Vec<u8>>,
    /// Country codes to block (ISO 3166-1 alpha-2, uppercase).
    blocked_countries: Mutex<HashSet<String>>,
    /// Country codes to allow (if non-empty, only these are allowed).
    allowed_countries: Mutex<HashSet<String>>,
}

impl GeoIpDb {
    /// Load a GeoIP database from an MMDB file path.
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let reader = maxminddb::Reader::open_readfile(path)
            .map_err(|e| format!("failed to open GeoIP database: {e}"))?;
        Ok(Self {
            reader,
            blocked_countries: Mutex::new(HashSet::new()),
            allowed_countries: Mutex::new(HashSet::new()),
        })
    }

    /// Set the country blocklist (uppercase ISO codes).
    pub fn set_blocked_countries(&self, countries: Vec<String>) {
        let mut set = self
            .blocked_countries
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *set = countries.into_iter().map(|c| c.to_uppercase()).collect();
    }

    /// Set the country allowlist (uppercase ISO codes).
    /// If non-empty, only IPs from these countries are allowed.
    pub fn set_allowed_countries(&self, countries: Vec<String>) {
        let mut set = self
            .allowed_countries
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *set = countries.into_iter().map(|c| c.to_uppercase()).collect();
    }

    /// Look up the country code for an IP address.
    pub fn lookup_country(&self, ip: IpAddr) -> Option<String> {
        // Use a simple custom struct to avoid geoip2 type complexity
        #[derive(serde::Deserialize)]
        struct CountryInfo<'a> {
            iso_code: Option<&'a str>,
        }
        #[derive(serde::Deserialize)]
        struct GeoRecord<'a> {
            #[serde(borrow)]
            country: Option<CountryInfo<'a>>,
        }

        let lookup = self.reader.lookup(ip).ok()?;
        let record: Option<GeoRecord> = lookup.decode().ok()?;
        let code = record?.country?.iso_code?;
        Some(code.to_uppercase())
    }

    /// Check if an IP is blocked by geo policy.
    /// Returns `Some(country_code)` if blocked, `None` if allowed.
    pub fn check_blocked(&self, ip: IpAddr) -> Option<String> {
        let country = self.lookup_country(ip)?;

        // Allowlist mode: if set, only listed countries are allowed
        let allowed = self
            .allowed_countries
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !allowed.is_empty() && !allowed.contains(&country) {
            return Some(country);
        }

        // Blocklist mode: specific countries are blocked
        let blocked = self
            .blocked_countries
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if blocked.contains(&country) {
            return Some(country);
        }

        None
    }
}

// ── Checker (public API) ────────────────────────────────────────────────────

/// State an outgoing `IpReputationChecker` can hand to its replacement
/// across a settings-triggered rebuild, so a change to one reputation
/// setting doesn't reset or re-fetch pieces the change didn't touch.
///
/// `None` in any field means "nothing to carry" — either this is the first
/// checker built (server startup passes `CarriedState::default()`), or the
/// outgoing checker didn't have that piece (e.g. Tor blocking was off).
/// Build one from a live checker with `IpReputationChecker::carry_state`.
#[derive(Default)]
pub struct CarriedState {
    /// The outgoing checker's block-history log, so counters and the
    /// hourly ring survive the rebuild instead of resetting to zero.
    pub log: Option<Arc<BlockLog>>,
    /// The outgoing checker's Tor exit-node list, reused as-is when Tor
    /// blocking stays enabled so the rebuild doesn't re-fetch
    /// `check.torproject.org` synchronously.
    pub tor_list: Option<Arc<TorExitList>>,
    /// The outgoing checker's VPN/datacenter range list, same rationale as
    /// `tor_list` but for the X4BNet list.
    pub vpn_list: Option<Arc<VpnList>>,
}

/// IP reputation checker with caching, pluggable providers, and blocklists.
///
/// Three independent layers, each with its own toggle:
/// - **Reputation providers**: AbuseIPDB, CrowdSec (abuse score threshold)
/// - **Tor blocking**: built-in exit node list from the Tor Project
/// - **VPN blocking**: via providers that support VPN detection (future)
pub struct IpReputationChecker {
    providers: Vec<ProviderSlot>,
    cache: ReputationCache,
    threshold: u8,
    skip_private: bool,
    block_tor: bool,
    block_vpn: bool,
    tor_list: Option<Arc<TorExitList>>,
    vpn_list: Option<Arc<VpnList>>,
    geoip: Option<GeoIpDb>,
    pub block_log: Arc<BlockLog>,
}

/// What the purely local half of a reputation check concluded — the half
/// that consults only in-process state (the Tor/VPN sets, the GeoIP
/// database, the reputation cache) and can never block on the network.
///
/// `is_allowed` is just `check_local` followed by `check_provider` when the
/// verdict comes back `NeedsProvider`. The pair exists so an async caller
/// can run the local half inline on its own thread and reach for
/// `spawn_blocking` only on the rare request that genuinely blocks, instead
/// of paying dispatch — and a blocking-pool thread slot — on every request.
/// See `benches/reputation_dispatch.rs` for what that costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalVerdict {
    /// Settled from local state alone: `true` allows, `false` blocks. The
    /// block log has already been updated for this request.
    Decided(bool),
    /// Every local layer passed, but a reputation provider still has to be
    /// consulted and this IP's answer isn't cached. Resolving it makes a
    /// blocking network call — hand `check_provider` to a blocking thread.
    NeedsProvider,
}

impl IpReputationChecker {
    /// Create a new checker from config. Returns `None` if no protection is active.
    pub fn new(config: &IpReputationConfig) -> Option<Self> {
        Self::new_with_carried(config, CarriedState::default())
    }

    /// Create a new checker from config, reusing whatever pieces of
    /// `carried` still apply under the new config instead of rebuilding
    /// them from scratch. Returns `None` if no protection ends up
    /// configured.
    ///
    /// - `carried.log`: reused if present — a block-history log has no
    ///   on/off flag, it just keeps recording. Pass `None` to start fresh.
    /// - `carried.tor_list` / `carried.vpn_list`: reused ONLY while the new
    ///   config keeps `block_tor`/`block_vpn` enabled (same Arc allocation —
    ///   no re-fetch). If the flag turned off, the carried list is dropped.
    ///   If the flag is on but nothing was carried (freshly enabled, or
    ///   server startup), a new list is constructed — which performs a
    ///   blocking network fetch, exactly like a from-scratch build always
    ///   has.
    ///
    /// This is what makes a settings-triggered rebuild
    /// (`serve.rs::build_ip_reputation_checker_with_carried`,
    /// `settings_scoped.rs::rebuild_ip_reputation`) cheap for a change to an
    /// unrelated reputation key: it no longer re-downloads the Tor exit
    /// list or the X4BNet VPN list just because *some* reputation setting
    /// changed.
    pub fn new_with_carried(config: &IpReputationConfig, carried: CarriedState) -> Option<Self> {
        if !config.has_any_protection() {
            return None;
        }

        let mut providers: Vec<ProviderSlot> = Vec::new();

        // `0` reads as "unset" the same way `block_threshold` already does
        // in this constructor — an admin clearing the field gets the
        // documented default back, not a provider budgeted to zero calls.
        let nonzero = |v: Option<u32>| v.filter(|n| *n > 0);

        if let Some(ref key) = config.abuseipdb_key
            && !key.is_empty()
        {
            let quota = CallQuota::per_day(
                nonzero(config.abuseipdb_daily_quota).unwrap_or(ABUSEIPDB_DEFAULT_DAILY_QUOTA),
            );
            providers.push(ProviderSlot::new(
                Box::new(AbuseIpDb::new(key.clone())),
                Some(quota),
            ));
        }

        if let Some(ref url) = config.crowdsec_url
            && let Some(ref key) = config.crowdsec_key
            && !url.is_empty()
            && !key.is_empty()
        {
            // Self-hosted: no published allowance to stay inside.
            providers.push(ProviderSlot::new(
                Box::new(CrowdSec::new(url.clone(), key.clone())),
                None,
            ));
        }

        if let Some(ref email) = config.getipintel_email
            && !email.is_empty()
        {
            let quota = CallQuota::per_minute(
                nonzero(config.getipintel_minute_quota).unwrap_or(GETIPINTEL_DEFAULT_MINUTE_QUOTA),
            );
            providers.push(ProviderSlot::new(
                Box::new(GetIpIntel::new(email.clone())),
                Some(quota),
            ));
        }

        let ttl = Duration::from_secs(config.cache_ttl_secs.max(60));
        let threshold = if config.block_threshold == 0 {
            80
        } else {
            config.block_threshold
        };

        // Tor exit list: reuse the carried Arc (no fetch) if Tor blocking
        // stayed enabled across this rebuild; otherwise construct fresh
        // (blocking fetch) — same as a from-scratch build, e.g. at startup
        // or the moment an admin first flips the flag on.
        let tor_list = if config.block_tor {
            Some(carried.tor_list.unwrap_or_else(|| {
                let list = Arc::new(TorExitList::new());
                list.refresh(); // Initial fetch (blocking)
                list
            }))
        } else {
            None
        };

        // VPN list: same carry-or-construct rule as the Tor list above.
        let vpn_list = if config.block_vpn {
            Some(carried.vpn_list.unwrap_or_else(|| {
                let list = Arc::new(VpnList::new());
                list.refresh(); // Initial fetch (blocking)
                list
            }))
        } else {
            None
        };

        // Initialize GeoIP if a database path is configured
        let geoip = if let Some(ref path) = config.geoip_path {
            match GeoIpDb::load(std::path::Path::new(path)) {
                Ok(db) => {
                    if !config.geoip_blocked_countries.is_empty() {
                        db.set_blocked_countries(config.geoip_blocked_countries.clone());
                    }
                    if !config.geoip_allowed_countries.is_empty() {
                        db.set_allowed_countries(config.geoip_allowed_countries.clone());
                    }
                    tracing::info!(path = %path, "geoip database loaded");
                    Some(db)
                }
                Err(e) => {
                    tracing::warn!(path = %path, error = %e, "geoip database failed to load");
                    None
                }
            }
        } else {
            None
        };

        // If no providers, no tor list, no vpn list, and no geoip — nothing to do
        if providers.is_empty() && tor_list.is_none() && vpn_list.is_none() && geoip.is_none() {
            return None;
        }

        Some(Self {
            providers,
            cache: ReputationCache::new(ttl),
            threshold,
            skip_private: config.skip_private,
            block_tor: config.block_tor,
            block_vpn: config.block_vpn,
            tor_list,
            vpn_list,
            geoip,
            block_log: carried.log.unwrap_or_else(|| Arc::new(BlockLog::new(200))),
        })
    }

    /// Snapshot the pieces of this checker a rebuild should carry forward:
    /// the block-history log (always) and whichever Tor/VPN lists this
    /// checker currently has loaded (only if that layer is active). Call
    /// this on the OUTGOING checker before building its replacement — see
    /// `new_with_carried`.
    pub fn carry_state(&self) -> CarriedState {
        CarriedState {
            log: Some(self.block_log.clone()),
            tor_list: self.tor_list.clone(),
            vpn_list: self.vpn_list.clone(),
        }
    }

    /// Refresh the Tor exit node list and VPN list. Call periodically.
    /// Each list has its own internal rate-limiting (Tor: 1/hr, VPN: 1/6hr).
    pub fn refresh_lists(&self) {
        if let Some(ref list) = self.tor_list {
            list.refresh();
        }
        if let Some(ref list) = self.vpn_list {
            list.refresh();
        }
    }

    /// Check if an IP is allowed. Returns `true` if allowed, `false` if blocked.
    ///
    /// Checks in order: private IP skip → Tor blocklist → reputation providers.
    ///
    /// **Blocking.** On a reputation-cache miss this reaches out to a
    /// provider over the network (`query`, below) — deliberately a plain,
    /// synchronous call rather than an `async fn` with no real yield point
    /// in its body. This crate's shipped code has no tokio dependency and
    /// makes no offloading decision of its own; a caller running on an
    /// async runtime must run this method via `tokio::task::spawn_blocking`
    /// (or equivalent) itself.
    ///
    /// A caller that would rather not pay for that offload on requests
    /// which never touch the network should call `check_local` and
    /// `check_provider` separately instead — that split is precisely what
    /// this method composes, and what the firewall's request-path caller
    /// (`engine/src/api/mod.rs`) uses.
    pub fn is_allowed(&self, ip: IpAddr) -> bool {
        match self.check_local(ip) {
            LocalVerdict::Decided(allowed) => allowed,
            LocalVerdict::NeedsProvider => self.check_provider(ip),
        }
    }

    /// The non-blocking half of `is_allowed`: private-IP skip, Tor list, VPN
    /// ranges, GeoIP country policy, and the reputation cache — every layer
    /// that answers from in-process state.
    ///
    /// Never makes a network call, so an async caller can run this directly
    /// on its own thread. `NeedsProvider` is the one outcome it can't
    /// settle: pass that to `check_provider` on a blocking thread.
    ///
    /// Records into the block log exactly what `is_allowed` always did —
    /// the block event on a `Decided(false)`, the allow on a
    /// `Decided(true)`, and the cache hit/miss counter either way.
    pub fn check_local(&self, ip: IpAddr) -> LocalVerdict {
        // Skip private/loopback IPs
        if self.skip_private && is_private_ip(ip) {
            return LocalVerdict::Decided(true);
        }

        // GeoIP lookup for enriching block events (cheap local lookup)
        let country = self.lookup_country(ip);

        // Tor exit node check (O(1) HashSet lookup, no API call)
        if self.block_tor
            && let Some(ref list) = self.tor_list
            && list.contains(&ip)
        {
            self.block_log
                .record_block_with_country(ip, BlockReason::TorExit, country);
            return LocalVerdict::Decided(false);
        }

        // VPN/datacenter check (binary search on sorted CIDR ranges)
        if self.block_vpn
            && let Some(ref list) = self.vpn_list
            && list.contains(&ip)
        {
            self.block_log
                .record_block_with_country(ip, BlockReason::Vpn, country);
            return LocalVerdict::Decided(false);
        }

        // GeoIP country check (local MMDB lookup, no API call)
        if let Some(ref db) = self.geoip
            && let Some(blocked_country) = db.check_blocked(ip)
        {
            self.block_log.record_block(
                ip,
                BlockReason::Geo {
                    country: blocked_country,
                },
            );
            return LocalVerdict::Decided(false);
        }

        // With no providers configured there is no reputation layer to
        // consult at all — nothing here can ever need the network.
        if self.providers.is_empty() {
            self.block_log.record_allowed();
            return LocalVerdict::Decided(true);
        }

        // Reputation providers — answerable locally only while the cache is warm.
        if let Some((score, provider)) = self.cache.get(&ip) {
            self.block_log.record_cache_hit();
            if score >= self.threshold {
                self.block_log.record_block_with_country(
                    ip,
                    BlockReason::Reputation { score, provider },
                    country,
                );
                return LocalVerdict::Decided(false);
            }
            self.block_log.record_allowed();
            return LocalVerdict::Decided(true);
        }

        self.block_log.record_cache_miss();
        LocalVerdict::NeedsProvider
    }

    /// The blocking half of `is_allowed`: consult the reputation providers
    /// for an IP `check_local` couldn't settle. Returns `true` to allow.
    ///
    /// **Blocking** — makes a network call, bounded by `http_agent`'s
    /// timeouts and skipped entirely for any provider whose circuit breaker
    /// is open. Run it on a blocking thread.
    ///
    /// Only meaningful after `check_local` returned `NeedsProvider`; calling
    /// it directly skips every local layer. Every provider failing allows
    /// the request — the checker's documented fail-open — and counts as
    /// allowed, exactly as it did before the split.
    pub fn check_provider(&self, ip: IpAddr) -> bool {
        match self.query(ip) {
            Some(result) if result.blocked => {
                // Second GeoIP lookup for this request: `check_local`
                // resolved the country too, but that value belongs to a
                // call frame that has already returned, and threading it
                // through `LocalVerdict` would put a field on the common
                // path to serve the rare one. This path is about to be
                // dominated by a network round trip either way — an
                // in-memory MMDB lookup does not register against it.
                self.block_log.record_block_with_country(
                    ip,
                    BlockReason::Reputation {
                        score: result.score,
                        provider: result.provider,
                    },
                    self.lookup_country(ip),
                );
                false
            }
            // A clean score, or no provider able to answer at all.
            _ => {
                self.block_log.record_allowed();
                true
            }
        }
    }

    /// Query providers and return the result. Caches the result.
    ///
    /// **Blocking** — see `is_allowed`'s doc comment for why this is a
    /// plain synchronous method rather than `async fn`.
    pub fn query(&self, ip: IpAddr) -> Option<ReputationResult> {
        if self.skip_private && is_private_ip(ip) {
            return Some(ReputationResult {
                score: 0,
                provider: "local",
                blocked: false,
            });
        }

        // Check cache
        if let Some((score, provider)) = self.cache.get(&ip) {
            return Some(ReputationResult {
                score,
                provider,
                blocked: score >= self.threshold,
            });
        }

        // Try each provider in order and return the first successful
        // result. `provider.check` makes a blocking `ureq` call (bounded by
        // `http_agent`'s timeouts) — see the `query`/`is_allowed` doc
        // comments for why offloading this is the caller's responsibility,
        // not this crate's.
        //
        // A provider whose breaker is open is skipped without a call at
        // all. That is what keeps a provider outage from costing one parked
        // blocking-pool thread per uncached IP: the outage is remembered on
        // the provider, where it happened, instead of being rediscovered by
        // every address that happens to arrive next. See `CircuitBreaker`.
        for slot in &self.providers {
            let name = slot.provider.name();
            if !slot.breaker.allow_attempt(Instant::now()) {
                continue;
            }
            // Budget checked AFTER the breaker, deliberately: a token is
            // spent by asking, so testing it first would let a provider
            // that is already skipped eat the allowance anyway.
            if let Some(ref budget) = slot.budget
                && !budget.allow_at(name, Instant::now())
            {
                continue;
            }
            match slot.provider.check(ip) {
                Ok(score) => {
                    slot.breaker.record_success(name);
                    self.cache.set(ip, score, name);
                    return Some(ReputationResult {
                        score,
                        provider: name,
                        blocked: score >= self.threshold,
                    });
                }
                Err(e) => {
                    slot.breaker.record_failure(name, e.kind, Instant::now());
                    match e.kind {
                        // Distinct from the others on purpose: this one is
                        // not an outage and not our load. It means the
                        // provider changed its response shape and the
                        // parser here needs updating — nothing recovers on
                        // its own, so it must be greppable as its own
                        // thing rather than buried in generic failures.
                        ProviderErrorKind::Malformed => tracing::warn!(
                            provider = name, ip = %ip, error = %e,
                            "reputation provider answered in an unrecognised shape — the parser needs updating"
                        ),
                        _ => tracing::warn!(
                            provider = name, ip = %ip, error = %e,
                            "reputation provider check failed"
                        ),
                    }
                    continue;
                }
            }
        }

        // Every provider either failed or was skipped as known-down.
        None
    }

    /// Get the configured threshold.
    pub fn threshold(&self) -> u8 {
        self.threshold
    }

    /// Whether any reputation providers are configured.
    pub fn providers_empty(&self) -> bool {
        self.providers.is_empty()
    }

    /// Live state of every configured provider, for the admin dashboard.
    ///
    /// "Configured" and "answering" are different things, and the dashboard
    /// previously only knew the first: a provider paused by its breaker, or
    /// one this instance has stopped calling because it is at the published
    /// allowance, counted exactly the same as one answering every request.
    /// Reads the breaker with `is_paused` rather than `allow_attempt`, so
    /// polling this endpoint can never consume the half-open probe that a
    /// real request should get.
    pub fn provider_statuses(&self) -> Vec<ProviderStatus> {
        let now = Instant::now();
        self.providers
            .iter()
            .map(|slot| {
                // Breaker first, matching the order `query` applies them:
                // a paused provider isn't being called at all, so its
                // budget position is not what an admin needs to see.
                let state = if slot.breaker.is_paused(now) {
                    ProviderState::Paused
                } else if slot.budget.as_ref().is_some_and(CallBudget::is_exhausted) {
                    ProviderState::QuotaSpent
                } else {
                    ProviderState::Active
                };
                ProviderStatus {
                    name: slot.provider.name().to_string(),
                    state,
                }
            })
            .collect()
    }

    /// Whether Tor exit blocking is enabled.
    pub fn tor_enabled(&self) -> bool {
        self.block_tor
    }

    /// Number of Tor exit IPs currently loaded. `None` when Tor blocking
    /// is off (`tor_list` was never built); `Some(n)` when on — `Some(0)`
    /// means the layer is active but the list hasn't loaded any entries
    /// (first fetch still pending, or every fetch since has come back
    /// empty and been rejected by `TorExitList::apply_fetch_result`),
    /// which is a materially different state from "off" even though both
    /// would otherwise render as the same "Blocking" toggle.
    pub fn tor_list_len(&self) -> Option<usize> {
        self.tor_list.as_ref().map(|list| list.count())
    }

    /// Whether VPN blocking is enabled.
    pub fn vpn_enabled(&self) -> bool {
        self.block_vpn
    }

    /// Number of VPN/datacenter CIDR ranges currently loaded. Same
    /// None/`Some(0)`/`Some(n)` distinction as `tor_list_len`.
    pub fn vpn_list_len(&self) -> Option<usize> {
        self.vpn_list.as_ref().map(|list| list.count())
    }

    /// Whether GeoIP blocking is active (database loaded).
    pub fn geoip_enabled(&self) -> bool {
        self.geoip.is_some()
    }

    /// Look up the country code for an IP address (if GeoIP is configured).
    pub fn lookup_country(&self, ip: IpAddr) -> Option<String> {
        self.geoip.as_ref()?.lookup_country(ip)
    }
}

/// Check if an IP is loopback or private (RFC 1918 / RFC 4193).
fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
