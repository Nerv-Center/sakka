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

struct CacheEntry {
    score: u8,
    provider: &'static str,
    expires: Instant,
}

struct ReputationCache {
    entries: Mutex<HashMap<IpAddr, CacheEntry>>,
    ttl: Duration,
}

impl ReputationCache {
    fn new(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
        }
    }

    fn get(&self, ip: &IpAddr) -> Option<(u8, &'static str)> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        match map.get(ip) {
            Some(entry) if entry.expires > Instant::now() => Some((entry.score, entry.provider)),
            _ => None,
        }
    }

    fn set(&self, ip: IpAddr, score: u8, provider: &'static str) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());

        // Lazy cleanup when cache gets large
        if map.len() > 5000 {
            let now = Instant::now();
            map.retain(|_, e| e.expires > now);
        }

        map.insert(
            ip,
            CacheEntry {
                score,
                provider,
                expires: Instant::now() + self.ttl,
            },
        );
    }
}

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
mod tests {
    use super::*;

    // ── Shared HTTP agent ──
    //
    // Can't prove the timeouts actually fire without a real (and therefore
    // flaky/slow/network-dependent) outbound call, so this only proves what
    // doesn't need one: the shared agent's `Config` genuinely carries the
    // two timeouts `http_agent` sets, via `ureq`'s own public
    // `Config::timeouts()` accessor. The five call sites all route through
    // `http_agent()` (see the `ureq::get(` -> `http_agent().get(` edits
    // throughout this file) and `ureq`'s `RequestBuilder` always inherits
    // its originating `Agent`'s config, so a request built from this agent
    // is bound by these same timeouts by construction — not re-proven here
    // per call site.
    #[test]
    fn http_agent_has_bounded_connect_and_global_timeouts() {
        let timeouts = http_agent().config().timeouts();
        assert_eq!(
            timeouts.connect,
            Some(Duration::from_secs(5)),
            "connect must be bounded so an unreachable/firewalled host fails fast"
        );
        assert_eq!(
            timeouts.global,
            Some(Duration::from_secs(5)),
            "global must bound the whole call end-to-end, whichever phase stalls"
        );
    }

    // `RequestLevelConfig` is `pub(crate)` inside ureq, so a built request's
    // effective timeout can't be read back from here, and proving the
    // override *fires* would need a real slow transfer. What this does pin
    // is the relationship the override exists for: the blocklist downloads
    // must not be bounded by a ceiling sized for a small provider lookup.
    // Collapse the two values and this fails, which is the regression that
    // matters — `list_fetch_request` is the single place either list is
    // fetched, so there is nowhere else for the constant to be wired.
    #[test]
    fn blocklist_downloads_are_not_bound_by_the_provider_timeout() {
        let provider_ceiling = http_agent()
            .config()
            .timeouts()
            .global
            .expect("the shared agent must keep a bounded global timeout");
        assert!(
            LIST_FETCH_TIMEOUT > provider_ceiling,
            "a multi-hundred-KB list download must get more headroom than a single provider lookup \
             ({LIST_FETCH_TIMEOUT:?} vs {provider_ceiling:?}) — under the provider ceiling a slow \
             link yields no list at all, silently leaving the layer enforcing nothing"
        );
    }

    #[test]
    fn http_agent_is_a_singleton() {
        // Same underlying Agent (Arc-backed config) on repeated calls — not
        // rebuilt (and not re-resolving timeouts) on every outbound request.
        let a = http_agent() as *const ureq::Agent;
        let b = http_agent() as *const ureq::Agent;
        assert_eq!(
            a, b,
            "http_agent() must return the same static instance every call"
        );
    }

    // ── Config tests ──

    #[test]
    fn config_defaults() {
        let config = IpReputationConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.block_threshold, 0);
        assert!(config.abuseipdb_key.is_none());
        assert!(config.crowdsec_url.is_none());
        assert!(!config.has_any_provider());
    }

    #[test]
    fn config_has_provider_requires_enabled() {
        let config = IpReputationConfig {
            enabled: false,
            abuseipdb_key: Some("key".into()),
            ..Default::default()
        };
        assert!(!config.has_any_provider());
    }

    #[test]
    fn config_has_provider_with_abuseipdb() {
        let config = IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("key".into()),
            ..Default::default()
        };
        assert!(config.has_any_provider());
    }

    #[test]
    fn config_has_provider_crowdsec_needs_both_url_and_key() {
        let no_key = IpReputationConfig {
            enabled: true,
            crowdsec_url: Some("http://localhost:8080".into()),
            crowdsec_key: None,
            ..Default::default()
        };
        assert!(!no_key.has_any_provider());

        let both = IpReputationConfig {
            enabled: true,
            crowdsec_url: Some("http://localhost:8080".into()),
            crowdsec_key: Some("key".into()),
            ..Default::default()
        };
        assert!(both.has_any_provider());
    }

    // ── Private IP tests ──

    #[test]
    fn private_ips_detected() {
        assert!(is_private_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_ip("10.0.0.1".parse().unwrap()));
        assert!(is_private_ip("192.168.1.1".parse().unwrap()));
        assert!(is_private_ip("172.16.0.1".parse().unwrap()));
        assert!(is_private_ip("169.254.1.1".parse().unwrap()));
        assert!(is_private_ip("::1".parse().unwrap()));
    }

    #[test]
    fn public_ips_not_private() {
        assert!(!is_private_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_private_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_private_ip("203.0.113.1".parse().unwrap()));
    }

    // ── Cache tests ──

    #[test]
    fn cache_stores_and_retrieves() {
        let cache = ReputationCache::new(Duration::from_secs(60));
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        cache.set(ip, 42, "test");
        let result = cache.get(&ip);
        assert_eq!(result, Some((42, "test")));
    }

    #[test]
    fn cache_expires() {
        let cache = ReputationCache::new(Duration::from_millis(1));
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        cache.set(ip, 50, "test");
        std::thread::sleep(Duration::from_millis(10));
        assert!(cache.get(&ip).is_none());
    }

    #[test]
    fn cache_miss_returns_none() {
        let cache = ReputationCache::new(Duration::from_secs(60));
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(cache.get(&ip).is_none());
    }

    #[test]
    fn cache_different_ips_independent() {
        let cache = ReputationCache::new(Duration::from_secs(60));
        let ip_a: IpAddr = "1.1.1.1".parse().unwrap();
        let ip_b: IpAddr = "2.2.2.2".parse().unwrap();
        cache.set(ip_a, 10, "a");
        cache.set(ip_b, 90, "b");
        assert_eq!(cache.get(&ip_a), Some((10, "a")));
        assert_eq!(cache.get(&ip_b), Some((90, "b")));
    }

    #[test]
    fn cache_overwrite() {
        let cache = ReputationCache::new(Duration::from_secs(60));
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        cache.set(ip, 10, "first");
        cache.set(ip, 99, "second");
        assert_eq!(cache.get(&ip), Some((99, "second")));
    }

    #[test]
    fn cache_cleanup_on_large_size() {
        // Use 100ms TTL — Windows Instant has ~15ms resolution
        let cache = ReputationCache::new(Duration::from_millis(100));
        // Fill with > 5000 entries
        for i in 0..5100u32 {
            let ip: IpAddr = IpAddr::V4(std::net::Ipv4Addr::from(i + 1));
            cache.set(ip, 0, "test");
        }
        // Wait for ALL entries to expire
        std::thread::sleep(Duration::from_millis(200));
        // Insert one more to trigger cleanup (map.len() > 5000)
        let fresh_ip: IpAddr = "99.99.99.99".parse().unwrap();
        cache.set(fresh_ip, 50, "test");
        // All expired entries should be cleaned up, only the fresh one remains
        let map = cache.entries.lock().unwrap();
        assert_eq!(
            map.len(),
            1,
            "only the fresh entry should remain, got {}",
            map.len()
        );
    }

    // ── Checker construction tests ──

    #[test]
    fn checker_none_when_disabled() {
        let config = IpReputationConfig::default();
        assert!(IpReputationChecker::new(&config).is_none());
    }

    #[test]
    fn checker_none_when_no_providers() {
        let config = IpReputationConfig {
            enabled: true,
            ..Default::default()
        };
        assert!(IpReputationChecker::new(&config).is_none());
    }

    #[test]
    fn checker_created_with_abuseipdb() {
        let config = IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("test-key".into()),
            ..Default::default()
        };
        let checker = IpReputationChecker::new(&config);
        assert!(checker.is_some());
        assert_eq!(checker.unwrap().threshold(), 80); // default threshold
    }

    #[test]
    fn checker_custom_threshold() {
        let config = IpReputationConfig {
            enabled: true,
            block_threshold: 50,
            abuseipdb_key: Some("key".into()),
            ..Default::default()
        };
        let checker = IpReputationChecker::new(&config).unwrap();
        assert_eq!(checker.threshold(), 50);
    }

    #[test]
    fn checker_empty_keys_ignored() {
        let config = IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some(String::new()),
            crowdsec_url: Some(String::new()),
            crowdsec_key: Some(String::new()),
            ..Default::default()
        };
        assert!(IpReputationChecker::new(&config).is_none());
    }

    // ── Mock provider for integration tests ──

    struct MockProvider {
        score: u8,
    }

    impl ReputationProvider for MockProvider {
        fn name(&self) -> &'static str {
            "mock"
        }
        fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
            Ok(self.score)
        }
    }

    struct FailingProvider;

    impl ReputationProvider for FailingProvider {
        fn name(&self) -> &'static str {
            "failing"
        }
        fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
            Err(ProviderError::unavailable("provider down"))
        }
    }

    /// Always refuses with the provider's own "you are over the limit"
    /// signal, optionally carrying a `Retry-After` hint.
    struct ThrottlingProvider {
        retry_after: Option<Duration>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ThrottlingProvider {
        fn new(retry_after: Option<Duration>) -> (Self, Arc<std::sync::atomic::AtomicUsize>) {
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            (
                Self {
                    retry_after,
                    calls: calls.clone(),
                },
                calls,
            )
        }
    }

    impl ReputationProvider for ThrottlingProvider {
        fn name(&self) -> &'static str {
            "throttling"
        }
        fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(ProviderError::rate_limited(self.retry_after, "HTTP 429"))
        }
    }

    /// A provider that counts how many times it was actually reached — the
    /// only way to tell "skipped without a call" apart from "called and
    /// failed", since both produce the same verdict.
    struct CountingProvider {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        result: Result<u8, ProviderError>,
    }

    impl CountingProvider {
        fn failing() -> (Self, Arc<std::sync::atomic::AtomicUsize>) {
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            (
                Self {
                    calls: calls.clone(),
                    result: Err(ProviderError::unavailable("provider down")),
                },
                calls,
            )
        }

        /// A healthy provider, so the circuit breaker never opens and
        /// whatever the test is measuring is the only thing limiting calls.
        fn succeeding(score: u8) -> (Self, Arc<std::sync::atomic::AtomicUsize>) {
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            (
                Self {
                    calls: calls.clone(),
                    result: Ok(score),
                },
                calls,
            )
        }
    }

    impl ReputationProvider for CountingProvider {
        fn name(&self) -> &'static str {
            "counting"
        }
        fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.result.clone()
        }
    }

    /// Unbudgeted by default: these tests are about verdicts and breaker
    /// behaviour, and a budget would silently cap how many calls they get
    /// to make. `make_budgeted_checker` is the one that opts in.
    fn make_checker(
        providers: Vec<Box<dyn ReputationProvider>>,
        threshold: u8,
    ) -> IpReputationChecker {
        IpReputationChecker {
            providers: providers
                .into_iter()
                .map(|p| ProviderSlot::new(p, None))
                .collect(),
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold,
            skip_private: true,
            block_tor: false,
            block_vpn: false,
            tor_list: None,
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        }
    }

    fn make_checker_with_tor(tor_ips: &[&str]) -> IpReputationChecker {
        let list = TorExitList::new();
        {
            let mut set = list.ips.lock().unwrap();
            for ip_str in tor_ips {
                set.insert(ip_str.parse().unwrap());
            }
        }
        IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: true,
            block_vpn: false,
            tor_list: Some(Arc::new(list)),
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        }
    }

    #[test]
    fn checker_allows_clean_ip() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 10 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn checker_blocks_bad_ip() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 95 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(!checker.is_allowed(ip));
    }

    #[test]
    fn checker_blocks_at_exact_threshold() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 80 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(!checker.is_allowed(ip));
    }

    #[test]
    fn checker_allows_just_below_threshold() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 79 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn checker_skips_loopback() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn checker_skips_private() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "192.168.1.1".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn checker_caches_result() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 50 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        // First call — hits provider
        assert!(checker.is_allowed(ip));
        // Second call — should use cache (mock would give same result anyway)
        assert!(checker.is_allowed(ip));
        // Verify it's in cache
        assert!(checker.cache.get(&ip).is_some());
    }

    #[test]
    fn checker_fail_open_when_provider_down() {
        let checker = make_checker(vec![Box::new(FailingProvider)], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        // All providers fail → allow (fail-open)
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn checker_falls_through_to_second_provider() {
        let checker = make_checker(
            vec![
                Box::new(FailingProvider),
                Box::new(MockProvider { score: 95 }),
            ],
            80,
        );
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        // First provider fails, second returns 95 → blocked
        assert!(!checker.is_allowed(ip));
    }

    #[test]
    fn query_returns_result_with_metadata() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 42 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        let result = checker.query(ip).unwrap();
        assert_eq!(result.score, 42);
        assert_eq!(result.provider, "mock");
        assert!(!result.blocked);
    }

    #[test]
    fn query_private_ip_returns_zero() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let result = checker.query(ip).unwrap();
        assert_eq!(result.score, 0);
        assert_eq!(result.provider, "local");
        assert!(!result.blocked);
    }

    // ── check_local / check_provider split ──
    //
    // The API middleware runs `check_local` inline on its tokio worker and
    // only hands `check_provider` to the blocking pool, so the boundary
    // between them is load-bearing: anything that can reach the network has
    // to land on the `NeedsProvider` side. These pin both halves of that —
    // which outcomes `check_local` may return, and that composing the two
    // reproduces `is_allowed` exactly, block-log side effects included.

    #[test]
    fn check_local_settles_a_tor_hit_without_asking_a_provider() {
        let checker = make_checker_with_tor(&["185.220.101.34"]);
        let ip: IpAddr = "185.220.101.34".parse().unwrap();

        assert_eq!(checker.check_local(ip), LocalVerdict::Decided(false));
        assert_eq!(
            checker.block_log.counters().tor,
            1,
            "the block must be logged by the local half"
        );
    }

    #[test]
    fn check_local_settles_everything_when_no_providers_are_configured() {
        // No providers means no reputation layer at all, so no request can
        // ever need the network — the middleware must never offload here.
        let checker = make_checker(vec![], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        assert_eq!(checker.check_local(ip), LocalVerdict::Decided(true));
        assert_eq!(checker.block_log.counters().allowed, 1);
        assert_eq!(
            checker.block_log.counters().cache_misses,
            0,
            "with no providers there is no cache to miss — this must not be counted as one"
        );
    }

    #[test]
    fn check_local_defers_a_cache_miss_and_settles_the_hit_that_follows() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 10 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        // Cold: the only outcome that may reach the network.
        assert_eq!(checker.check_local(ip), LocalVerdict::NeedsProvider);
        assert_eq!(checker.block_log.counters().cache_misses, 1);
        assert!(checker.check_provider(ip));

        // Warm: answerable locally, so the middleware stays off the
        // blocking pool for every subsequent request from this IP.
        assert_eq!(checker.check_local(ip), LocalVerdict::Decided(true));
        assert_eq!(checker.block_log.counters().cache_hits, 1);
        assert_eq!(
            checker.block_log.counters().cache_misses,
            1,
            "a hit must not re-count as a miss"
        );
    }

    #[test]
    fn check_local_blocks_from_a_warm_cache_entry_over_threshold() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 95 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        assert_eq!(checker.check_local(ip), LocalVerdict::NeedsProvider);
        assert!(!checker.check_provider(ip));

        assert_eq!(
            checker.check_local(ip),
            LocalVerdict::Decided(false),
            "a cached over-threshold score must block inline, without a second provider call"
        );
        assert_eq!(checker.block_log.counters().reputation, 2);
    }

    #[test]
    fn check_local_settles_a_skipped_private_ip() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "192.168.1.1".parse().unwrap();

        assert_eq!(checker.check_local(ip), LocalVerdict::Decided(true));
    }

    // ── Provider circuit breaker ──
    //
    // The bottleneck these close: a provider outage is provider-wide, so
    // without a breaker every uncached IP re-discovers it with its own
    // doomed request — each one parking a blocking-pool thread (the pool
    // argon2id login hashing shares) for the full HTTP timeout. A negative
    // cache keyed by IP cannot help, because the IPs are all different.

    #[test]
    fn a_provider_outage_stops_costing_a_call_per_uncached_ip() {
        let (provider, calls) = CountingProvider::failing();
        let checker = make_checker(vec![Box::new(provider)], 80);

        // 50 distinct addresses, i.e. 50 cache misses — the shape of any
        // real traffic mix, and of a spray.
        for i in 0..50u8 {
            let ip: IpAddr = format!("203.0.113.{i}").parse().unwrap();
            assert!(checker.check_provider(ip), "an outage must still fail open");
        }

        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst) as u32,
            BREAKER_FAILURE_THRESHOLD,
            "the outage must be learned once, from the first {BREAKER_FAILURE_THRESHOLD} calls — \
             without the breaker this is 50, one parked blocking-pool thread per address"
        );
    }

    #[test]
    fn breaker_opens_only_after_consecutive_failures_reach_the_threshold() {
        let breaker = CircuitBreaker::new(3, Duration::from_secs(60), Duration::from_secs(30));
        let now = Instant::now();

        for _ in 0..2 {
            breaker.record_failure("p", ProviderErrorKind::Unavailable, now);
            assert!(
                breaker.allow_attempt(now),
                "under the threshold the provider stays in use"
            );
        }
        breaker.record_failure("p", ProviderErrorKind::Unavailable, now);
        assert!(
            !breaker.allow_attempt(now),
            "the threshold'th failure opens the breaker"
        );
    }

    #[test]
    fn a_success_resets_the_failure_run_so_intermittent_errors_never_open_it() {
        let breaker = CircuitBreaker::new(3, Duration::from_secs(60), Duration::from_secs(30));
        let now = Instant::now();

        // Two fail, one succeeds, two fail again: five failures overall but
        // never three in a row, so the provider is never taken out of use.
        breaker.record_failure("p", ProviderErrorKind::Unavailable, now);
        breaker.record_failure("p", ProviderErrorKind::Unavailable, now);
        breaker.record_success("p");
        breaker.record_failure("p", ProviderErrorKind::Unavailable, now);
        breaker.record_failure("p", ProviderErrorKind::Unavailable, now);

        assert!(
            breaker.allow_attempt(now),
            "consecutive failures, not cumulative, open the breaker"
        );
    }

    #[test]
    fn a_finished_cooldown_hands_out_exactly_one_probe() {
        let cooldown = Duration::from_secs(60);
        let breaker = CircuitBreaker::new(1, cooldown, Duration::from_secs(30));
        let opened_at = Instant::now();
        breaker.record_failure("p", ProviderErrorKind::Unavailable, opened_at);

        let mid_cooldown = opened_at + Duration::from_secs(30);
        assert!(!breaker.allow_attempt(mid_cooldown), "still cooling down");

        // Everyone arrives at once the instant the cooldown ends. Exactly
        // one may go — releasing the whole waiting population at a provider
        // that is probably still down is the stampede this phase prevents.
        let after = opened_at + cooldown + Duration::from_millis(1);
        assert!(
            breaker.allow_attempt(after),
            "the first caller past the cooldown probes"
        );
        assert!(
            !breaker.allow_attempt(after),
            "a second concurrent caller must not also probe"
        );
        assert!(!breaker.allow_attempt(after), "nor a third");
    }

    #[test]
    fn a_failed_probe_restarts_the_cooldown_and_a_successful_one_reopens_the_provider() {
        let cooldown = Duration::from_secs(60);
        let breaker = CircuitBreaker::new(1, cooldown, Duration::from_secs(30));
        let t0 = Instant::now();
        breaker.record_failure("p", ProviderErrorKind::Unavailable, t0);

        // Probe #1 fails — back to skipping for another full cooldown.
        let t1 = t0 + cooldown + Duration::from_millis(1);
        assert!(breaker.allow_attempt(t1));
        breaker.record_failure("p", ProviderErrorKind::Unavailable, t1);
        assert!(
            !breaker.allow_attempt(t1 + Duration::from_secs(30)),
            "a failed probe restarts the cooldown"
        );

        // Probe #2 succeeds — the provider is back in normal rotation.
        let t2 = t1 + cooldown + Duration::from_millis(1);
        assert!(breaker.allow_attempt(t2));
        breaker.record_success("p");
        assert!(
            breaker.allow_attempt(t2),
            "a recovered provider is called again immediately"
        );
        assert!(
            breaker.allow_attempt(t2),
            "and by every caller, not one probe at a time"
        );
    }

    #[test]
    fn a_probe_that_never_reports_back_cannot_disarm_the_provider_forever() {
        let probe_timeout = Duration::from_secs(30);
        let breaker = CircuitBreaker::new(1, Duration::from_secs(60), probe_timeout);
        let t0 = Instant::now();
        breaker.record_failure("p", ProviderErrorKind::Unavailable, t0);

        // Claim the probe, then never call record_success/record_failure.
        let probe_at = t0 + Duration::from_secs(61);
        assert!(breaker.allow_attempt(probe_at));

        assert!(
            !breaker.allow_attempt(probe_at + probe_timeout - Duration::from_secs(1)),
            "a probe still within its window keeps other callers out"
        );
        assert!(
            breaker.allow_attempt(probe_at + probe_timeout + Duration::from_secs(1)),
            "an aged-out probe must be taken over — a lost one must not skip this provider forever"
        );
    }

    // ── Call budget ──
    //
    // The bug these close: nothing counted outbound provider calls, so the
    // instance learned a provider's allowance by being refused. GetIPIntel
    // publishes 15 requests/MINUTE, which sixteen first-time visitors in
    // one minute exceed — a shared link, not an attack. The budget makes
    // the limit something observed rather than discovered.

    fn make_budgeted_checker(
        provider: Box<dyn ReputationProvider>,
        quota: CallQuota,
    ) -> IpReputationChecker {
        IpReputationChecker {
            providers: vec![ProviderSlot::new(provider, Some(quota))],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: false,
            tor_list: None,
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        }
    }

    #[test]
    fn a_per_minute_quota_bursts_its_whole_window_then_holds() {
        let quota = CallQuota::per_minute(15);
        assert_eq!(
            quota.burst_capacity(),
            15,
            "a per-minute allowance should burst its own window — that is what the provider grants"
        );

        let budget = CallBudget::new(quota);
        let t0 = Instant::now();
        for i in 0..15 {
            assert!(
                budget.allow_at("p", t0),
                "call {i} is inside the published allowance"
            );
        }
        assert!(
            !budget.allow_at("p", t0),
            "the 16th in the same minute is over the line"
        );
        assert!(budget.is_exhausted());

        // Four seconds buys one token back at 15/min.
        assert!(budget.allow_at("p", t0 + Duration::from_secs(4)));
        assert!(
            !budget.is_exhausted(),
            "and the exhausted flag clears once calls resume"
        );
    }

    #[test]
    fn a_daily_quota_refuses_to_burst_because_that_is_how_it_gets_refused() {
        // A bucket able to spend a full day at once would then refill a
        // second full day inside the provider's own fixed 24h accounting
        // window — up to 2x the allowance, i.e. the 429 this prevents.
        let quota = CallQuota::per_day(1_000);
        assert_eq!(
            quota.burst_capacity(),
            1,
            "a daily allowance must trickle, not burst"
        );

        let budget = CallBudget::new(quota);
        let t0 = Instant::now();
        assert!(budget.allow_at("p", t0));
        assert!(
            !budget.allow_at("p", t0),
            "the second back-to-back call is over the sustained rate"
        );

        // 1000/day is one call per 86.4s.
        assert!(!budget.allow_at("p", t0 + Duration::from_secs(80)));
        assert!(budget.allow_at("p", t0 + Duration::from_secs(87)));
    }

    #[test]
    fn a_spent_budget_skips_the_provider_instead_of_letting_it_refuse_us() {
        // A HEALTHY provider, so the circuit breaker never opens and the
        // budget is demonstrably the only thing limiting the call count.
        // With a failing provider the breaker would cap the calls too and
        // this would prove nothing about the budget.
        let (provider, calls) = CountingProvider::succeeding(10);
        // A deliberately tiny allowance so the test states the rule rather
        // than simulating a whole minute of real traffic.
        let checker = make_budgeted_checker(Box::new(provider), CallQuota::per_minute(2));

        for i in 0..30u8 {
            let ip: IpAddr = format!("203.0.113.{i}").parse().unwrap();
            assert!(
                checker.check_provider(ip),
                "a clean score, and over budget still fails open"
            );
        }

        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "the provider must be asked only as often as it allows — unbudgeted, all 30 uncached \
             IPs are 30 separate calls and the provider is the one doing the refusing"
        );
    }

    #[test]
    fn an_open_breaker_does_not_eat_the_call_budget() {
        // Order matters: a token is spent by asking, so testing the budget
        // before the breaker would drain the allowance on calls that were
        // never going to be made. The allowance here is deliberately just
        // one more than the breaker's failure threshold, so "charged for
        // every attempt" and "charged only for real calls" give different
        // answers.
        let allowance = BREAKER_FAILURE_THRESHOLD + 1;
        let (provider, calls) = CountingProvider::failing();
        let checker = make_budgeted_checker(Box::new(provider), CallQuota::per_minute(allowance));

        for i in 0..40u8 {
            let ip: IpAddr = format!("203.0.113.{i}").parse().unwrap();
            checker.check_provider(ip);
        }

        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            BREAKER_FAILURE_THRESHOLD as usize,
            "the breaker should have stopped the calls after its threshold"
        );
        let budget = checker.providers[0].budget.as_ref().unwrap();
        assert!(!budget.is_exhausted());
        assert!(
            budget.allow_at("counting", Instant::now()),
            "only the {BREAKER_FAILURE_THRESHOLD} real calls may be charged — had the other 37 \
             skipped attempts been billed, this last token would be long gone"
        );
    }

    #[test]
    fn crowdsec_is_unbudgeted_because_a_self_hosted_instance_publishes_no_limit() {
        let config = IpReputationConfig {
            enabled: true,
            crowdsec_url: Some("http://localhost:8080".into()),
            crowdsec_key: Some("k".into()),
            abuseipdb_key: Some("a".into()),
            getipintel_email: Some("me@example.com".into()),
            ..Default::default()
        };
        let checker = IpReputationChecker::new(&config).expect("three providers configured");

        let budgeted: Vec<(&str, bool)> = checker
            .providers
            .iter()
            .map(|s| (s.provider.name(), s.budget.is_some()))
            .collect();
        assert_eq!(
            budgeted,
            vec![
                ("abuseipdb", true),
                ("crowdsec", false),
                ("getipintel", true)
            ],
            "only the hosted services publish an allowance to stay inside"
        );
    }

    #[test]
    fn quota_overrides_are_honoured_and_zero_falls_back_to_the_documented_default() {
        let with_override = IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("a".into()),
            getipintel_email: Some("me@example.com".into()),
            abuseipdb_daily_quota: Some(50_000), // a paid plan
            getipintel_minute_quota: Some(500),
            ..Default::default()
        };
        let checker = IpReputationChecker::new(&with_override).unwrap();
        let quotas: Vec<CallQuota> = checker
            .providers
            .iter()
            .filter_map(|s| s.budget.as_ref().map(|b| b.quota))
            .collect();
        assert_eq!(
            quotas[0],
            CallQuota::per_day(50_000),
            "a paid plan must not be capped at the free tier"
        );
        assert_eq!(quotas[1], CallQuota::per_minute(500));

        // Clearing the field must restore the default, not budget the
        // provider to zero calls — same `0 means unset` rule the block
        // threshold already follows in this constructor.
        let cleared = IpReputationConfig {
            abuseipdb_daily_quota: Some(0),
            getipintel_minute_quota: Some(0),
            ..with_override
        };
        let checker = IpReputationChecker::new(&cleared).unwrap();
        let quotas: Vec<CallQuota> = checker
            .providers
            .iter()
            .filter_map(|s| s.budget.as_ref().map(|b| b.quota))
            .collect();
        assert_eq!(quotas[0], CallQuota::per_day(ABUSEIPDB_DEFAULT_DAILY_QUOTA));
        assert_eq!(
            quotas[1],
            CallQuota::per_minute(GETIPINTEL_DEFAULT_MINUTE_QUOTA)
        );
    }

    // ── Failure classification ──
    //
    // "You are asking too fast" and "you are broken" are different events
    // and used to be the same string. These pin the behaviour that
    // distinction buys.

    #[test]
    fn classify_status_separates_a_throttle_from_a_failure_from_a_success() {
        let empty = http::HeaderMap::new();
        assert_eq!(
            classify_status(200, &empty),
            None,
            "a success must not classify as an error at all"
        );
        assert_eq!(classify_status(204, &empty), None);
        assert_eq!(
            classify_status(429, &empty),
            Some(ProviderErrorKind::RateLimited { retry_after: None }),
            "429 is the explicit over-the-limit signal"
        );
        assert_eq!(
            classify_status(503, &empty),
            Some(ProviderErrorKind::RateLimited { retry_after: None }),
            "503 means come back later too — spending the failure budget on it would be wrong"
        );
        assert_eq!(
            classify_status(500, &empty),
            Some(ProviderErrorKind::Unavailable)
        );
        assert_eq!(
            classify_status(403, &empty),
            Some(ProviderErrorKind::Unavailable),
            "a bad key is not a throttle"
        );
    }

    #[test]
    fn a_retry_after_hint_is_read_from_the_response_and_ignored_when_unusable() {
        let mut headers = http::HeaderMap::new();
        headers.insert("retry-after", "120".parse().unwrap());
        assert_eq!(
            classify_status(429, &headers),
            Some(ProviderErrorKind::RateLimited {
                retry_after: Some(Duration::from_secs(120))
            })
        );

        // The RFC's HTTP-date form is deliberately not parsed. Falling back
        // to `None` costs precision, never correctness.
        let mut dated = http::HeaderMap::new();
        dated.insert(
            "retry-after",
            "Wed, 21 Oct 2026 07:28:00 GMT".parse().unwrap(),
        );
        assert_eq!(parse_retry_after(&dated), None);
        assert_eq!(parse_retry_after(&http::HeaderMap::new()), None);
    }

    #[test]
    fn one_throttle_opens_the_breaker_rather_than_spending_two_more_calls_confirming_it() {
        let (provider, calls) = ThrottlingProvider::new(None);
        let checker = make_checker(vec![Box::new(provider)], 80);

        for i in 0..25u8 {
            let ip: IpAddr = format!("203.0.113.{i}").parse().unwrap();
            assert!(
                checker.check_provider(ip),
                "a throttled provider still fails open"
            );
        }

        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "a 429 is the provider stating the limit, not a symptom needing two more identical \
             refusals to confirm — and those two would land against the spent quota"
        );
    }

    #[test]
    fn a_throttle_honours_the_provider_retry_after_instead_of_the_default_cooldown() {
        let breaker = CircuitBreaker::new(3, Duration::from_secs(60), Duration::from_secs(30));
        let t0 = Instant::now();

        // The provider asked for 10 minutes — far longer than the 60s the
        // breaker would have guessed on its own.
        breaker.record_failure(
            "p",
            ProviderErrorKind::RateLimited {
                retry_after: Some(Duration::from_secs(600)),
            },
            t0,
        );

        assert!(
            !breaker.allow_attempt(t0 + Duration::from_secs(61)),
            "the default cooldown must not cut the hint short"
        );
        assert!(!breaker.allow_attempt(t0 + Duration::from_secs(599)));
        assert!(
            breaker.allow_attempt(t0 + Duration::from_secs(601)),
            "and it must end when the provider said it would"
        );
    }

    #[test]
    fn an_absurd_or_zero_retry_after_is_clamped_rather_than_obeyed() {
        let breaker = CircuitBreaker::new(3, Duration::from_secs(60), Duration::from_secs(30));
        let t0 = Instant::now();

        // Zero would make the breaker a no-op and put us straight back
        // into the hammering it exists to prevent.
        breaker.record_failure(
            "p",
            ProviderErrorKind::RateLimited {
                retry_after: Some(Duration::ZERO),
            },
            t0,
        );
        assert!(
            !breaker.allow_attempt(t0),
            "a zero hint must still hold the breaker open for the floor"
        );
        assert!(breaker.allow_attempt(t0 + RETRY_AFTER_MIN + Duration::from_millis(1)));

        // A year would wedge the provider off for good.
        let breaker = CircuitBreaker::new(3, Duration::from_secs(60), Duration::from_secs(30));
        let t1 = Instant::now();
        breaker.record_failure(
            "p",
            ProviderErrorKind::RateLimited {
                retry_after: Some(Duration::from_secs(365 * 24 * 3600)),
            },
            t1,
        );
        assert!(!breaker.allow_attempt(t1 + RETRY_AFTER_MAX - Duration::from_secs(1)));
        assert!(
            breaker.allow_attempt(t1 + RETRY_AFTER_MAX + Duration::from_secs(1)),
            "the ceiling must cap an absurd hint"
        );
    }

    #[test]
    fn a_malformed_answer_still_needs_a_run_before_it_takes_the_provider_out() {
        // Unlike a throttle, an unparseable answer is not the provider
        // telling us to stop — it could be one bad response, so it goes
        // through the same confirmation run as any other failure.
        let breaker = CircuitBreaker::new(3, Duration::from_secs(60), Duration::from_secs(30));
        let now = Instant::now();

        breaker.record_failure("p", ProviderErrorKind::Malformed, now);
        assert!(breaker.allow_attempt(now));
        breaker.record_failure("p", ProviderErrorKind::Malformed, now);
        assert!(breaker.allow_attempt(now));
        breaker.record_failure("p", ProviderErrorKind::Malformed, now);
        assert!(
            !breaker.allow_attempt(now),
            "a persistent parse failure must still back off eventually"
        );
    }

    #[test]
    fn an_open_breaker_does_not_take_a_healthy_provider_down_with_it() {
        // Provider order is the fallthrough order, so a dead first provider
        // must not stop the second from answering.
        let (dead, dead_calls) = CountingProvider::failing();
        let checker = make_checker(
            vec![Box::new(dead), Box::new(MockProvider { score: 95 })],
            80,
        );

        for i in 0..20u8 {
            let ip: IpAddr = format!("203.0.113.{i}").parse().unwrap();
            assert!(
                !checker.check_provider(ip),
                "the healthy provider still scores and blocks"
            );
        }

        assert_eq!(
            dead_calls.load(std::sync::atomic::Ordering::SeqCst) as u32,
            BREAKER_FAILURE_THRESHOLD,
            "the dead provider is skipped once learned, while the healthy one keeps serving"
        );
    }

    #[test]
    fn check_provider_fails_open_and_counts_it_as_allowed() {
        let checker = make_checker(vec![Box::new(FailingProvider)], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        assert!(
            checker.check_provider(ip),
            "every provider failing allows — the documented fail-open"
        );
        assert_eq!(
            checker.block_log.counters().allowed,
            1,
            "fail-open counted as allowed before the split; it still must"
        );
    }

    #[test]
    fn is_allowed_still_equals_check_local_then_check_provider() {
        // One case per branch the split runs through, each verified against
        // a second checker driven the way the middleware drives it. Both
        // the verdict and the resulting counters have to match, so a future
        // edit can't quietly move a block-log write across the boundary.
        let cases: Vec<(&str, fn() -> IpReputationChecker, &str)> = vec![
            (
                "clean score",
                || make_checker(vec![Box::new(MockProvider { score: 10 })], 80),
                "8.8.8.8",
            ),
            (
                "over threshold",
                || make_checker(vec![Box::new(MockProvider { score: 95 })], 80),
                "8.8.8.8",
            ),
            (
                "provider down",
                || make_checker(vec![Box::new(FailingProvider)], 80),
                "8.8.8.8",
            ),
            (
                "private skip",
                || make_checker(vec![Box::new(MockProvider { score: 100 })], 80),
                "10.0.0.1",
            ),
            ("no providers", || make_checker(vec![], 80), "8.8.8.8"),
            (
                "tor hit",
                || make_checker_with_tor(&["185.220.101.34"]),
                "185.220.101.34",
            ),
            (
                "tor miss",
                || make_checker_with_tor(&["185.220.101.34"]),
                "8.8.8.8",
            ),
        ];

        for (label, build, ip_str) in cases {
            let ip: IpAddr = ip_str.parse().unwrap();

            let whole = build();
            let combined = whole.is_allowed(ip);

            let split_checker = build();
            let split = match split_checker.check_local(ip) {
                LocalVerdict::Decided(allowed) => allowed,
                LocalVerdict::NeedsProvider => split_checker.check_provider(ip),
            };

            assert_eq!(combined, split, "{label}: verdicts diverged");
            let a = whole.block_log.counters();
            let b = split_checker.block_log.counters();
            assert_eq!(
                (
                    a.reputation,
                    a.tor,
                    a.vpn,
                    a.geo,
                    a.allowed,
                    a.cache_hits,
                    a.cache_misses
                ),
                (
                    b.reputation,
                    b.tor,
                    b.vpn,
                    b.geo,
                    b.allowed,
                    b.cache_hits,
                    b.cache_misses
                ),
                "{label}: block-log side effects diverged"
            );
        }
    }

    // ── Tor exit list parsing tests ──

    #[test]
    fn parse_tor_list_extracts_ips() {
        let text = "\
ExitNode 0011BD2485AD45D984EC4159C88FC066E5E3300E
Published 2026-03-22 09:00:00
LastStatus 2026-03-22 10:00:00
ExitAddress 185.220.101.34 2026-03-22 10:15:00
ExitNode 0123456789ABCDEF0123456789ABCDEF01234567
Published 2026-03-22 09:00:00
LastStatus 2026-03-22 10:00:00
ExitAddress 91.132.147.89 2026-03-22 10:20:00
";
        let ips = parse_tor_exit_list(text);
        assert_eq!(ips.len(), 2);
        assert!(ips.contains(&"185.220.101.34".parse::<IpAddr>().unwrap()));
        assert!(ips.contains(&"91.132.147.89".parse::<IpAddr>().unwrap()));
    }

    #[test]
    fn parse_tor_list_ignores_non_exit_lines() {
        let text =
            "ExitNode ABC\nPublished 2026\nExitAddress 1.2.3.4 2026-01-01 00:00:00\n# comment\n";
        let ips = parse_tor_exit_list(text);
        assert_eq!(ips.len(), 1);
        assert!(ips.contains(&"1.2.3.4".parse::<IpAddr>().unwrap()));
    }

    #[test]
    fn parse_tor_list_empty_input() {
        assert!(parse_tor_exit_list("").is_empty());
        assert!(parse_tor_exit_list("# just comments\n").is_empty());
    }

    #[test]
    fn parse_tor_list_invalid_ips_skipped() {
        let text =
            "ExitAddress not-an-ip 2026-01-01 00:00:00\nExitAddress 8.8.8.8 2026-01-01 00:00:00\n";
        let ips = parse_tor_exit_list(text);
        assert_eq!(ips.len(), 1);
    }

    #[test]
    fn parse_tor_list_deduplicates() {
        let text = "ExitAddress 1.1.1.1 2026-01-01\nExitAddress 1.1.1.1 2026-01-02\n";
        let ips = parse_tor_exit_list(text);
        assert_eq!(ips.len(), 1);
    }

    // ── Tor list refresh: don't let an empty fetch wipe a good list ──

    /// Regression coverage for the class of bug a dead/broken list URL
    /// causes: a fetch that "succeeds" (200 OK) but parses to zero entries
    /// must not silently empty out an already-populated list. Network-free
    /// — exercises `apply_fetch_result` directly rather than `refresh`,
    /// which would need a real fetch.
    #[test]
    fn tor_list_refresh_does_not_overwrite_existing_list_with_empty_result() {
        let list = TorExitList::new();
        {
            let mut set = list.ips.lock().unwrap();
            set.insert("185.220.101.34".parse().unwrap());
        }

        list.apply_fetch_result(Ok(HashSet::new()));

        let set = list.ips.lock().unwrap();
        assert_eq!(
            set.len(),
            1,
            "a zero-entry fetch result must not clear a previously-populated list"
        );
        assert!(set.contains(&"185.220.101.34".parse().unwrap()));
    }

    // ── Tor blocking tests ──

    #[test]
    fn tor_blocking_blocks_exit_node() {
        let checker = make_checker_with_tor(&["185.220.101.34"]);
        let ip: IpAddr = "185.220.101.34".parse().unwrap();
        assert!(!checker.is_allowed(ip));
    }

    #[test]
    fn tor_blocking_allows_non_exit() {
        let checker = make_checker_with_tor(&["185.220.101.34"]);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn tor_blocking_skips_private() {
        let checker = make_checker_with_tor(&["127.0.0.1"]);
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        // Private IPs skip all checks, even if they're in the Tor list
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn tor_disabled_allows_exit_nodes() {
        // Same setup but block_tor = false
        let list = TorExitList::new();
        {
            let mut set = list.ips.lock().unwrap();
            set.insert("185.220.101.34".parse().unwrap());
        }
        let checker = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false, // disabled
            block_vpn: false,
            tor_list: Some(Arc::new(list)),
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        let ip: IpAddr = "185.220.101.34".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    // ── Carrying Tor/VPN lists across a rebuild ──
    //
    // Regression tests for the bug this feature fixes: a settings-triggered
    // rebuild (`new_with_carried`) used to always build a fresh
    // `TorExitList`/`VpnList` when the corresponding flag was on, which
    // performs a blocking network fetch — so nudging an unrelated
    // reputation key (e.g. the threshold) re-downloaded the Tor exit list
    // and/or the X4BNet VPN list synchronously inside the admin's request.
    //
    // These tests only exercise the REUSE and DROP branches, which are
    // fetch-free by construction (`Some(list) => list` never calls
    // `TorExitList::new()`/`VpnList::new()`/`.refresh()`). The "nothing
    // carried, flag on -> construct fresh" branch is identical to the
    // pre-existing from-scratch construction path and is NOT exercised
    // here for the same reason every other test in this file avoids
    // `block_tor`/`block_vpn` with real construction: it performs a real
    // network fetch. That branch is reasoned-only, verified by code
    // review rather than execution.

    #[test]
    fn carried_tor_list_is_reused_when_block_tor_stays_enabled() {
        let carried_list = Arc::new(TorExitList::new());
        let config = IpReputationConfig {
            enabled: true,
            block_tor: true,
            ..Default::default()
        };
        let carried = CarriedState {
            tor_list: Some(carried_list.clone()),
            ..Default::default()
        };

        let checker = IpReputationChecker::new_with_carried(&config, carried)
            .expect("tor blocking alone activates the checker");

        assert!(
            Arc::ptr_eq(&carried_list, checker.tor_list.as_ref().unwrap()),
            "a carried Tor list must be reused (same allocation), not rebuilt from scratch"
        );
    }

    #[test]
    fn carried_vpn_list_is_reused_when_block_vpn_stays_enabled() {
        let carried_list = Arc::new(VpnList::new());
        let config = IpReputationConfig {
            enabled: true,
            block_vpn: true,
            ..Default::default()
        };
        let carried = CarriedState {
            vpn_list: Some(carried_list.clone()),
            ..Default::default()
        };

        let checker = IpReputationChecker::new_with_carried(&config, carried)
            .expect("vpn blocking alone activates the checker");

        assert!(
            Arc::ptr_eq(&carried_list, checker.vpn_list.as_ref().unwrap()),
            "a carried VPN list must be reused (same allocation), not rebuilt from scratch"
        );
    }

    #[test]
    fn carried_tor_list_is_dropped_when_block_tor_becomes_disabled() {
        let carried_list = Arc::new(TorExitList::new());
        let config = IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("test-key".to_string()), // keeps the checker alive, no network at construction
            block_tor: false,                            // flag turned off this rebuild
            ..Default::default()
        };
        let carried = CarriedState {
            tor_list: Some(carried_list),
            ..Default::default()
        };

        let checker = IpReputationChecker::new_with_carried(&config, carried)
            .expect("provider key alone activates the checker");

        assert!(
            checker.tor_list.is_none(),
            "a carried Tor list must be dropped once block_tor is disabled"
        );
    }

    #[test]
    fn carried_vpn_list_is_dropped_when_block_vpn_becomes_disabled() {
        let carried_list = Arc::new(VpnList::new());
        let config = IpReputationConfig {
            enabled: true,
            abuseipdb_key: Some("test-key".to_string()),
            block_vpn: false, // flag turned off this rebuild
            ..Default::default()
        };
        let carried = CarriedState {
            vpn_list: Some(carried_list),
            ..Default::default()
        };

        let checker = IpReputationChecker::new_with_carried(&config, carried)
            .expect("provider key alone activates the checker");

        assert!(
            checker.vpn_list.is_none(),
            "a carried VPN list must be dropped once block_vpn is disabled"
        );
    }

    #[test]
    fn carry_state_snapshots_log_and_active_lists() {
        let checker = make_checker_with_tor(&["1.2.3.4"]);

        let carried = checker.carry_state();

        assert!(
            Arc::ptr_eq(&checker.block_log, carried.log.as_ref().unwrap()),
            "carry_state must hand over the SAME block log allocation"
        );
        assert!(
            Arc::ptr_eq(
                checker.tor_list.as_ref().unwrap(),
                carried.tor_list.as_ref().unwrap()
            ),
            "carry_state must hand over the SAME tor list allocation"
        );
        assert!(
            carried.vpn_list.is_none(),
            "vpn was never active on this checker, nothing to carry"
        );
    }

    // ── List-length accessors (tor_list_len / vpn_list_len) ──
    //
    // The Dashboard's TOR/VPN cells used to read `tor_enabled`/`vpn_enabled`
    // only — the toggle, not whether a list ever loaded — so a dead list
    // URL (185 KB of ranges expected, zero actually loaded) rendered
    // identically to a healthy one. These pin the three states the
    // accessors must tell apart: off (`None`), on but never
    // loaded/stuck-empty (`Some(0)`), and on with entries (`Some(n)`).

    #[test]
    fn tor_list_len_distinguishes_off_empty_and_loaded() {
        let off = make_checker(vec![], 80);
        assert_eq!(off.tor_list_len(), None, "off must read None, not Some(0)");

        let on_but_empty = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: true,
            block_vpn: false,
            tor_list: Some(Arc::new(TorExitList::new())),
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        assert_eq!(
            on_but_empty.tor_list_len(),
            Some(0),
            "an active layer with a never-loaded/stuck-empty list must read Some(0), not None"
        );

        let loaded = make_checker_with_tor(&["185.220.101.34", "185.220.101.35"]);
        assert_eq!(loaded.tor_list_len(), Some(2));
    }

    #[test]
    fn vpn_list_len_distinguishes_off_empty_and_loaded() {
        let off = make_checker(vec![], 80);
        assert_eq!(off.vpn_list_len(), None, "off must read None, not Some(0)");

        let on_but_empty = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: true,
            tor_list: None,
            vpn_list: Some(Arc::new(VpnList::new())),
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        assert_eq!(
            on_but_empty.vpn_list_len(),
            Some(0),
            "an active layer with a never-loaded/stuck-empty list must read Some(0), not None"
        );

        let vpn = VpnList::new();
        {
            let mut ranges = vpn.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n198.51.100.0/24\n");
        }
        let loaded = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: true,
            tor_list: None,
            vpn_list: Some(Arc::new(vpn)),
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        assert_eq!(loaded.vpn_list_len(), Some(2));
    }

    // ── Config with Tor/VPN flags ──

    #[test]
    fn config_tor_only_has_protection() {
        let config = IpReputationConfig {
            enabled: true,
            block_tor: true,
            ..Default::default()
        };
        assert!(config.has_any_protection());
        assert!(!config.has_any_provider()); // No reputation providers
    }

    #[test]
    fn config_vpn_only_has_protection() {
        let config = IpReputationConfig {
            enabled: true,
            block_vpn: true,
            ..Default::default()
        };
        assert!(config.has_any_protection());
    }

    #[test]
    fn config_nothing_enabled_no_protection() {
        let config = IpReputationConfig {
            enabled: true,
            ..Default::default()
        };
        assert!(!config.has_any_protection());
    }

    // ── Block log tests ──

    #[test]
    fn block_log_records_reputation_block() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        log.record_block(
            ip,
            BlockReason::Reputation {
                score: 90,
                provider: "abuseipdb",
            },
        );

        let events = log.recent_blocks();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].ip, "1.2.3.4");
        assert_eq!(events[0].score, Some(90));
        assert_eq!(events[0].provider, "abuseipdb");
        assert_eq!(events[0].hits, 1);

        let c = log.counters();
        assert_eq!(c.reputation, 1);
        assert_eq!(c.tor, 0);
    }

    #[test]
    fn block_log_records_tor_block() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        log.record_block(ip, BlockReason::TorExit);

        let events = log.recent_blocks();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].provider, "tor-list");
        assert_eq!(events[0].score, None);

        let c = log.counters();
        assert_eq!(c.tor, 1);
        assert_eq!(c.reputation, 0);
    }

    #[test]
    fn block_log_deduplicates_by_ip() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        log.record_block(ip, BlockReason::TorExit);
        log.record_block(ip, BlockReason::TorExit);
        log.record_block(ip, BlockReason::TorExit);

        let events = log.recent_blocks();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].hits, 3);

        // But counters still track every block
        let c = log.counters();
        assert_eq!(c.tor, 3);
    }

    #[test]
    fn block_log_caps_at_max_events() {
        let log = BlockLog::new(3);
        for i in 0..5 {
            let ip: IpAddr = format!("1.2.3.{i}").parse().unwrap();
            log.record_block(
                ip,
                BlockReason::Reputation {
                    score: 80,
                    provider: "test",
                },
            );
        }

        let events = log.recent_blocks();
        assert_eq!(events.len(), 3);
        // Oldest entries (1.2.3.0, 1.2.3.1) should be evicted
        let ips: Vec<&str> = events.iter().map(|e| e.ip.as_str()).collect();
        assert!(!ips.contains(&"1.2.3.0"));
        assert!(!ips.contains(&"1.2.3.1"));
    }

    #[test]
    fn block_log_sorts_by_severity() {
        let log = BlockLog::new(100);
        log.record_block("1.1.1.1".parse().unwrap(), BlockReason::TorExit); // score None → 0
        log.record_block(
            "2.2.2.2".parse().unwrap(),
            BlockReason::Reputation {
                score: 97,
                provider: "abuseipdb",
            },
        );
        log.record_block(
            "3.3.3.3".parse().unwrap(),
            BlockReason::Reputation {
                score: 50,
                provider: "crowdsec",
            },
        );

        let events = log.recent_blocks();
        assert_eq!(events[0].ip, "2.2.2.2"); // highest score first
        assert_eq!(events[1].ip, "3.3.3.3");
        assert_eq!(events[2].ip, "1.1.1.1"); // Tor (no score) last
    }

    #[test]
    fn block_log_allowed_and_cache_counters() {
        let log = BlockLog::new(100);
        log.record_allowed();
        log.record_allowed();
        log.record_cache_hit();
        log.record_cache_hit();
        log.record_cache_hit();
        log.record_cache_miss();

        let c = log.counters();
        assert_eq!(c.allowed, 2);
        assert_eq!(c.cache_hits, 3);
        assert_eq!(c.cache_misses, 1);
    }

    #[test]
    fn hourly_ring_buckets_by_hour_and_caps_at_24() {
        let log = BlockLog::new(100);
        let base = 1_700_000_000_i64 - (1_700_000_000 % 3600); // hour-aligned
        log.record_block_at(
            "1.1.1.1".parse().unwrap(),
            BlockReason::TorExit,
            None,
            base + 10,
        );
        log.record_block_at(
            "1.1.1.2".parse().unwrap(),
            BlockReason::TorExit,
            None,
            base + 20,
        );
        log.record_block_at(
            "2.2.2.2".parse().unwrap(),
            BlockReason::Vpn,
            None,
            base + 3600 + 5,
        );
        let h = log.hourly_blocks();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].hour_start, base);
        assert_eq!(h[0].tor, 2);
        assert_eq!(h[1].hour_start, base + 3600);
        assert_eq!(h[1].vpn, 1);
        // 30 distinct hours -> only the latest 24 buckets survive
        for i in 0..30 {
            log.record_block_at(
                "3.3.3.3".parse().unwrap(),
                BlockReason::TorExit,
                None,
                base + 7200 + i * 3600,
            );
        }
        assert_eq!(log.hourly_blocks().len(), 24);
    }

    #[test]
    fn last_block_refreshes_on_dedup() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "9.9.9.9".parse().unwrap();
        log.record_block_at(ip, BlockReason::TorExit, None, 1000);
        log.record_block_at(ip, BlockReason::TorExit, None, 2000); // same IP -> dedup path
        let last = log.last_block().unwrap();
        assert_eq!(last.timestamp, 2000, "dedup must still refresh last_block");
        assert_eq!(last.hits, 2);
    }

    // ── Pending flush queue tests ──

    #[test]
    fn drain_pending_returns_occurrence_deltas_then_empties() {
        let log = BlockLog::new(100);
        let ip1: IpAddr = "1.2.3.4".parse().unwrap();
        let ip2: IpAddr = "5.6.7.8".parse().unwrap();
        log.record_block_at(ip1, BlockReason::TorExit, None, 1000);
        log.record_block_at(ip1, BlockReason::TorExit, None, 1001);
        log.record_block_at(ip2, BlockReason::Vpn, None, 1002);

        let mut drained = log.drain_pending();
        drained.sort_by(|a, b| a.ip.cmp(&b.ip));
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].ip, "1.2.3.4");
        assert_eq!(drained[0].reason, BlockEventReason::Tor);
        assert_eq!(drained[0].occurrences, 2);
        assert_eq!(drained[1].ip, "5.6.7.8");
        assert_eq!(drained[1].reason, BlockEventReason::Vpn);
        assert_eq!(drained[1].occurrences, 1);

        // Regression guard: a repeated drain with no intervening
        // record_block_at calls returns nothing — every recorded
        // occurrence is flushed exactly once.
        assert!(log.drain_pending().is_empty());
    }

    #[test]
    fn drain_pending_tracks_same_ip_different_reasons_separately() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        log.record_block_at(ip, BlockReason::TorExit, None, 1000);
        log.record_block_at(ip, BlockReason::Vpn, None, 1001);

        let drained = log.drain_pending();
        assert_eq!(
            drained.len(),
            2,
            "same IP, different reasons, are separate pending pairs"
        );
    }

    #[test]
    fn drain_pending_latest_score_provider_country_wins() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "9.9.9.9".parse().unwrap();
        log.record_block_at(
            ip,
            BlockReason::Reputation {
                score: 50,
                provider: "abuseipdb",
            },
            None,
            1000,
        );
        log.record_block_at(
            ip,
            BlockReason::Reputation {
                score: 95,
                provider: "crowdsec",
            },
            Some("DE".into()),
            1001,
        );

        let drained = log.drain_pending();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].occurrences, 2);
        assert_eq!(drained[0].score, Some(95), "latest score wins");
        assert_eq!(drained[0].provider, "crowdsec", "latest provider wins");
        assert_eq!(
            drained[0].country.as_deref(),
            Some("DE"),
            "latest country wins"
        );
    }

    #[test]
    fn drain_pending_bounded_drops_new_pairs_beyond_cap() {
        let log = BlockLog::new(100);
        // Fill the pending map to its 10_000 (ip, reason) pair cap.
        for i in 0..10_000u32 {
            let ip = IpAddr::V4(std::net::Ipv4Addr::from(i + 1));
            log.record_block_at(ip, BlockReason::TorExit, None, 1000);
        }
        // A brand-new pair beyond the cap is dropped, not queued.
        let overflow_ip: IpAddr = "255.255.255.254".parse().unwrap();
        log.record_block_at(overflow_ip, BlockReason::TorExit, None, 1000);
        // An already-queued pair keeps accumulating even while the map is full.
        let existing_ip = IpAddr::V4(std::net::Ipv4Addr::from(1u32));
        log.record_block_at(existing_ip, BlockReason::TorExit, None, 1001);

        let drained = log.drain_pending();
        assert_eq!(
            drained.len(),
            10_000,
            "pending map must stay capped at 10_000 pairs"
        );
        assert!(
            !drained.iter().any(|p| p.ip == overflow_ip.to_string()),
            "a new pair beyond the cap must be dropped"
        );
        let existing = drained
            .iter()
            .find(|p| p.ip == existing_ip.to_string())
            .unwrap();
        assert_eq!(
            existing.occurrences, 2,
            "existing pairs keep accumulating at capacity"
        );
    }

    #[test]
    fn requeue_restores_drained_entries_for_next_drain() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        log.record_block_at(ip, BlockReason::TorExit, None, 1000);
        log.record_block_at(ip, BlockReason::TorExit, None, 1001);

        let drained = log.drain_pending();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].occurrences, 2);

        // Simulate a failed DB flush: the caller puts the drained entries back.
        log.requeue(drained);

        let redrained = log.drain_pending();
        assert_eq!(redrained.len(), 1);
        assert_eq!(
            redrained[0].occurrences, 2,
            "requeue must preserve the occurrence count"
        );
        assert_eq!(redrained[0].ip, "1.2.3.4");
        assert_eq!(redrained[0].reason, BlockEventReason::Tor);
    }

    #[test]
    fn requeue_merges_occurrences_into_fresher_pending_entry() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "9.9.9.9".parse().unwrap();

        log.record_block_at(ip, BlockReason::TorExit, None, 1000);
        log.record_block_at(ip, BlockReason::TorExit, None, 1001);
        let first_batch = log.drain_pending();
        assert_eq!(first_batch.len(), 1);
        assert_eq!(first_batch[0].occurrences, 2);

        // More occurrences land for the same pair after the drain — this is
        // the "fresher" pending entry already back in the map.
        log.record_block_at(ip, BlockReason::TorExit, None, 1002);
        log.record_block_at(ip, BlockReason::TorExit, None, 1003);
        log.record_block_at(ip, BlockReason::TorExit, None, 1004);

        // The first batch's flush failed — requeue it.
        log.requeue(first_batch);

        let merged = log.drain_pending();
        assert_eq!(
            merged.len(),
            1,
            "same (ip, reason) pair merges into one entry"
        );
        assert_eq!(merged[0].occurrences, 5, "2 requeued + 3 fresh = 5");
    }

    #[test]
    fn requeue_keeps_fresher_score_provider_country_on_merge() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "7.7.7.7".parse().unwrap();

        log.record_block_at(
            ip,
            BlockReason::Reputation {
                score: 10,
                provider: "abuseipdb",
            },
            None,
            1000,
        );
        let stale_batch = log.drain_pending();
        assert_eq!(stale_batch.len(), 1);
        assert_eq!(stale_batch[0].score, Some(10));

        // A fresh occurrence lands after the drain, with a different
        // score/provider/country — this is now the fresher pending entry.
        log.record_block_at(
            ip,
            BlockReason::Reputation {
                score: 90,
                provider: "crowdsec",
            },
            Some("DE".into()),
            1001,
        );

        log.requeue(stale_batch);

        let merged = log.drain_pending();
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].occurrences, 2);
        assert_eq!(
            merged[0].score,
            Some(90),
            "the map's fresher score must win over the requeued stale value"
        );
        assert_eq!(
            merged[0].provider, "crowdsec",
            "the map's fresher provider must win"
        );
        assert_eq!(
            merged[0].country.as_deref(),
            Some("DE"),
            "the map's fresher country must win"
        );
    }

    #[test]
    fn requeue_drops_new_pairs_beyond_cap() {
        let log = BlockLog::new(100);

        // Build a batch of exactly MAX_PENDING_PAIRS synthetic entries, plus
        // one more beyond the cap — cheaper than driving 10,000 calls
        // through record_block_at just to set up state for this test.
        let mut batch: Vec<PendingBlockFlush> = (0..10_000u32)
            .map(|i| PendingBlockFlush {
                ip: format!("10.{}.{}.{}", i / 65536, (i / 256) % 256, i % 256),
                reason: BlockEventReason::Tor,
                score: None,
                provider: "tor-list",
                country: None,
                occurrences: 1,
            })
            .collect();
        batch.push(PendingBlockFlush {
            ip: "255.255.255.254".to_string(),
            reason: BlockEventReason::Tor,
            score: None,
            provider: "tor-list",
            country: None,
            occurrences: 1,
        });

        log.requeue(batch);

        let drained = log.drain_pending();
        assert_eq!(
            drained.len(),
            10_000,
            "requeue must respect the same cap as record_block_at"
        );
        assert!(
            !drained.iter().any(|p| p.ip == "255.255.255.254"),
            "a brand-new pair beyond the cap must be dropped on requeue too"
        );
    }

    /// A sustained multi-day DB outage can requeue the same (ip, reason)
    /// pair every flush tick for a long time; `occurrences` must saturate
    /// at `u32::MAX` instead of wrapping (release) or panicking (debug —
    /// which would permanently kill the spawned flush task).
    #[test]
    fn requeue_saturates_occurrences_instead_of_overflowing() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "3.3.3.3".parse().unwrap();

        // Seed a pending entry sitting just below the u32 ceiling — as if
        // many prior flush cycles already failed and requeued into it.
        log.requeue(vec![PendingBlockFlush {
            ip: ip.to_string(),
            reason: BlockEventReason::Tor,
            score: None,
            provider: "tor-list",
            country: None,
            occurrences: u32::MAX - 1,
        }]);

        // One more requeue for the same pair pushes the merge past u32::MAX.
        log.requeue(vec![PendingBlockFlush {
            ip: ip.to_string(),
            reason: BlockEventReason::Tor,
            score: None,
            provider: "tor-list",
            country: None,
            occurrences: 5,
        }]);

        let drained = log.drain_pending();
        assert_eq!(drained.len(), 1);
        assert_eq!(
            drained[0].occurrences,
            u32::MAX,
            "must saturate at u32::MAX, not wrap or panic"
        );
    }

    /// `record_block_at`'s own pending-map increment must saturate too, not
    /// just `requeue`'s merge above — the two are separate code paths that
    /// can each push the same map entry past `u32::MAX`: sustained attack
    /// traffic hitting `record_block_at` directly (the request path), versus
    /// a stuck DB outage pushing failed flushes back through `requeue` (the
    /// flush loop). Without saturation here, the very next block recorded
    /// for an entry already at the ceiling wraps silently in release or
    /// panics in debug — on the request path itself.
    #[test]
    fn record_block_at_saturates_pending_occurrences_instead_of_overflowing() {
        let log = BlockLog::new(100);
        let ip: IpAddr = "4.4.4.4".parse().unwrap();

        // Seed a pending entry already sitting at the u32 ceiling, as if
        // `record_block_at` had already been called u32::MAX times for
        // this (ip, reason) pair.
        log.requeue(vec![PendingBlockFlush {
            ip: ip.to_string(),
            reason: BlockEventReason::Tor,
            score: None,
            provider: "tor-list",
            country: None,
            occurrences: u32::MAX,
        }]);

        // One more recorded block for the same pair must not wrap or panic.
        log.record_block_at(ip, BlockReason::TorExit, None, 1_700_000_000);

        let drained = log.drain_pending();
        assert_eq!(drained.len(), 1);
        assert_eq!(
            drained[0].occurrences,
            u32::MAX,
            "must saturate at u32::MAX, not wrap or panic"
        );
    }

    #[test]
    fn checker_records_blocks_in_log() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 95 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(!checker.is_allowed(ip));

        let events = checker.block_log.recent_blocks();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].ip, "8.8.8.8");
        assert_eq!(events[0].score, Some(95));

        let c = checker.block_log.counters();
        assert_eq!(c.reputation, 1);
    }

    #[test]
    fn checker_records_allowed_in_log() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 10 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(checker.is_allowed(ip));

        let c = checker.block_log.counters();
        assert_eq!(c.allowed, 1);
        assert_eq!(c.reputation, 0);
    }

    #[test]
    fn checker_records_tor_block_in_log() {
        let checker = make_checker_with_tor(&["185.220.101.34"]);
        let ip: IpAddr = "185.220.101.34".parse().unwrap();
        assert!(!checker.is_allowed(ip));

        let events = checker.block_log.recent_blocks();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].provider, "tor-list");

        let c = checker.block_log.counters();
        assert_eq!(c.tor, 1);
    }

    #[test]
    fn checker_cache_hit_tracked_in_log() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 10 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        // First call — cache miss
        checker.is_allowed(ip);
        let c1 = checker.block_log.counters();
        assert_eq!(c1.cache_misses, 1);
        assert_eq!(c1.cache_hits, 0);

        // Second call — cache hit
        checker.is_allowed(ip);
        let c2 = checker.block_log.counters();
        assert_eq!(c2.cache_hits, 1);
        assert_eq!(c2.cache_misses, 1);
    }

    // ── Complex scenario tests ──

    /// Simulates AbuseIPDB returning a score — mock checks the same interface.
    struct MockAbuseIpDb {
        threshold_score: u8,
    }
    impl ReputationProvider for MockAbuseIpDb {
        fn name(&self) -> &'static str {
            "abuseipdb"
        }
        fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
            Ok(self.threshold_score)
        }
    }

    /// Simulates CrowdSec returning a score.
    struct MockCrowdSec {
        score: u8,
    }
    impl ReputationProvider for MockCrowdSec {
        fn name(&self) -> &'static str {
            "crowdsec"
        }
        fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
            Ok(self.score)
        }
    }

    /// Simulates a provider that returns different scores per IP.
    struct IpAwareProvider {
        scores: std::collections::HashMap<IpAddr, u8>,
        default_score: u8,
    }
    impl ReputationProvider for IpAwareProvider {
        fn name(&self) -> &'static str {
            "ip-aware"
        }
        fn check(&self, ip: IpAddr) -> Result<u8, ProviderError> {
            Ok(*self.scores.get(&ip).unwrap_or(&self.default_score))
        }
    }

    #[test]
    fn multi_provider_first_wins() {
        // AbuseIPDB says clean (10), CrowdSec says bad (95)
        // First provider wins — AbuseIPDB returns first, IP is allowed
        let checker = make_checker(
            vec![
                Box::new(MockAbuseIpDb {
                    threshold_score: 10,
                }),
                Box::new(MockCrowdSec { score: 95 }),
            ],
            80,
        );
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(checker.is_allowed(ip));
    }

    #[test]
    fn failing_provider_falls_through_to_next() {
        // First provider fails, second returns bad score
        let checker = make_checker(
            vec![
                Box::new(FailingProvider),
                Box::new(MockCrowdSec { score: 95 }),
            ],
            80,
        );
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(!checker.is_allowed(ip));

        let events = checker.block_log.recent_blocks();
        assert_eq!(events[0].provider, "crowdsec");
    }

    #[test]
    fn all_providers_fail_allows_through() {
        // Fail-open: if all providers are down, allow the request
        let checker = make_checker(
            vec![Box::new(FailingProvider), Box::new(FailingProvider)],
            80,
        );
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(checker.is_allowed(ip));

        let c = checker.block_log.counters();
        assert_eq!(c.allowed, 1);
        assert_eq!(c.reputation, 0);
    }

    #[test]
    fn tor_checked_before_reputation() {
        // Tor exit node should be blocked even if reputation would allow
        let list = TorExitList::new();
        {
            let mut set = list.ips.lock().unwrap();
            set.insert("1.2.3.4".parse().unwrap());
        }
        let checker = IpReputationChecker {
            providers: vec![ProviderSlot::new(Box::new(MockProvider { score: 0 }), None)], // clean
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: true,
            block_vpn: false,
            tor_list: Some(Arc::new(list)),
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        let ip: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(!checker.is_allowed(ip));

        // Should be recorded as Tor, not reputation
        let events = checker.block_log.recent_blocks();
        assert_eq!(events[0].reason, BlockEventReason::Tor);
        assert_eq!(events[0].provider, "tor-list");
    }

    #[test]
    fn mixed_traffic_scenario() {
        // Simulate real traffic: clean IPs, bad IPs, Tor exits, private IPs
        let list = TorExitList::new();
        {
            let mut set = list.ips.lock().unwrap();
            set.insert("185.220.101.34".parse().unwrap());
        }

        let mut scores = std::collections::HashMap::new();
        scores.insert("91.132.147.89".parse::<IpAddr>().unwrap(), 97u8);
        scores.insert("45.155.205.11".parse::<IpAddr>().unwrap(), 92u8);
        scores.insert("8.8.8.8".parse::<IpAddr>().unwrap(), 0u8);
        scores.insert("1.1.1.1".parse::<IpAddr>().unwrap(), 5u8);

        let checker = IpReputationChecker {
            providers: vec![ProviderSlot::new(
                Box::new(IpAwareProvider {
                    scores,
                    default_score: 0,
                }),
                None,
            )],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: true,
            block_vpn: false,
            tor_list: Some(Arc::new(list)),
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };

        // Private IP — always allowed, skips everything
        assert!(checker.is_allowed("127.0.0.1".parse().unwrap()));
        assert!(checker.is_allowed("192.168.1.1".parse().unwrap()));

        // Clean public IPs — allowed
        assert!(checker.is_allowed("8.8.8.8".parse().unwrap()));
        assert!(checker.is_allowed("1.1.1.1".parse().unwrap()));

        // Bad reputation — blocked
        assert!(!checker.is_allowed("91.132.147.89".parse().unwrap()));
        assert!(!checker.is_allowed("45.155.205.11".parse().unwrap()));

        // Tor exit — blocked (before reputation check)
        assert!(!checker.is_allowed("185.220.101.34".parse().unwrap()));

        // Verify counters
        let c = checker.block_log.counters();
        assert_eq!(c.allowed, 2); // 8.8.8.8 + 1.1.1.1 (private IPs skip log)
        assert_eq!(c.reputation, 2); // 91.x + 45.x
        assert_eq!(c.tor, 1); // 185.x

        // Verify block log entries sorted by severity
        let events = checker.block_log.recent_blocks();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].score, Some(97)); // highest severity first
        assert_eq!(events[1].score, Some(92));
        assert_eq!(events[2].score, None); // Tor (no score)
    }

    #[test]
    fn repeated_bad_ip_deduplicates_in_log() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 95 })], 80);
        let ip: IpAddr = "1.2.3.4".parse().unwrap();

        // Same bad IP hits 5 times
        for _ in 0..5 {
            assert!(!checker.is_allowed(ip));
        }

        // Only 1 event in log, but 5 hits
        let events = checker.block_log.recent_blocks();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].hits, 5);

        // But counter tracks every block
        let c = checker.block_log.counters();
        assert_eq!(c.reputation, 5);
    }

    #[test]
    fn threshold_boundary_values() {
        // Score exactly at threshold — should block (>=)
        let checker = make_checker(vec![Box::new(MockProvider { score: 80 })], 80);
        assert!(!checker.is_allowed("1.2.3.4".parse().unwrap()));

        // Score one below threshold — should allow
        let checker2 = make_checker(vec![Box::new(MockProvider { score: 79 })], 80);
        assert!(checker2.is_allowed("1.2.3.4".parse().unwrap()));

        // Threshold 0 — blocks everything (score 0 >= 0)
        let checker3 = make_checker(vec![Box::new(MockProvider { score: 0 })], 0);
        assert!(!checker3.is_allowed("1.2.3.4".parse().unwrap()));

        // Threshold 100 — only blocks score 100
        let checker4 = make_checker(vec![Box::new(MockProvider { score: 99 })], 100);
        assert!(checker4.is_allowed("1.2.3.4".parse().unwrap()));

        let checker5 = make_checker(vec![Box::new(MockProvider { score: 100 })], 100);
        assert!(!checker5.is_allowed("1.2.3.4".parse().unwrap()));
    }

    #[test]
    fn cache_prevents_repeated_provider_calls() {
        use std::sync::Arc as StdArc;
        use std::sync::atomic::{AtomicU32, Ordering};

        struct CountingProvider {
            call_count: StdArc<AtomicU32>,
        }
        impl ReputationProvider for CountingProvider {
            fn name(&self) -> &'static str {
                "counting"
            }
            fn check(&self, _ip: IpAddr) -> Result<u8, ProviderError> {
                self.call_count.fetch_add(1, Ordering::SeqCst);
                Ok(10)
            }
        }

        let call_count = StdArc::new(AtomicU32::new(0));
        let checker = make_checker(
            vec![Box::new(CountingProvider {
                call_count: call_count.clone(),
            })],
            80,
        );
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        // 10 checks for same IP
        for _ in 0..10 {
            checker.is_allowed(ip);
        }

        // Provider should only be called once — rest served from cache
        assert_eq!(call_count.load(Ordering::SeqCst), 1);
        let c = checker.block_log.counters();
        assert_eq!(c.cache_misses, 1);
        assert_eq!(c.cache_hits, 9);
    }

    #[test]
    fn no_providers_skips_reputation_check() {
        // Firewall with no providers — only Tor/VPN blocking works
        let checker = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: false,
            tor_list: None,
            vpn_list: None,
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };

        // Any public IP is allowed since no providers to check against
        assert!(checker.is_allowed("1.2.3.4".parse().unwrap()));
        assert!(checker.is_allowed("5.6.7.8".parse().unwrap()));

        let c = checker.block_log.counters();
        assert_eq!(c.allowed, 2);
        assert_eq!(c.cache_misses, 0); // No cache activity since no providers
    }

    // ── VPN list tests ──

    #[test]
    fn parse_vpn_list_basic() {
        let text = "1.0.0.0/24\n2.0.0.0/16\n# comment\n\n3.0.0.0/8\n";
        let ranges = parse_vpn_list(text);
        assert_eq!(ranges.len(), 3);
    }

    #[test]
    fn parse_vpn_list_ignores_invalid() {
        let text = "1.0.0.0/24\nnot-a-cidr\n2.0.0.0/16\n1.2.3.4\n";
        let ranges = parse_vpn_list(text);
        assert_eq!(ranges.len(), 2); // only valid CIDRs
    }

    #[test]
    fn parse_vpn_list_normalizes_network() {
        // 1.0.0.5/24 should normalize to 1.0.0.0/24
        let ranges = parse_vpn_list("1.0.0.5/24\n");
        assert_eq!(ranges.len(), 1);
        let (net, prefix) = ranges[0];
        let expected = u32::from(std::net::Ipv4Addr::new(1, 0, 0, 0));
        assert_eq!(net, expected);
        assert_eq!(prefix, 24);
    }

    #[test]
    fn vpn_list_contains_match() {
        let list = VpnList::new();
        {
            let mut ranges = list.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n198.51.100.0/24\n");
        }
        assert!(list.contains(&"45.85.106.50".parse().unwrap()));
        assert!(list.contains(&"198.51.100.1".parse().unwrap()));
        assert!(!list.contains(&"8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn vpn_list_ignores_ipv6() {
        let list = VpnList::new();
        {
            let mut ranges = list.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n");
        }
        // IPv6 addresses are never in the IPv4 VPN list
        assert!(!list.contains(&"::1".parse().unwrap()));
    }

    /// `parse_vpn_list` is a strict filter: a line survives only if it
    /// splits into an IPv4 address and a `0..=32` prefix. Arbitrary
    /// non-CIDR text — such as an error page body — has no such lines and
    /// yields nothing. This does NOT simulate a real HTTP 404: `ureq`'s
    /// default `http_status_as_error: true` turns a 4xx/5xx status into
    /// `Err` inside `fetch_list`, so this parser is never called with a
    /// 404 body in production. See `VpnList::apply_fetch_result` for what
    /// a zero-entry `Ok` actually means.
    #[test]
    fn parse_vpn_list_empty_when_no_lines_match() {
        let ranges = parse_vpn_list("404: Not Found");
        assert!(ranges.is_empty());
    }

    // ── VPN list refresh: don't let an empty fetch wipe a good list ──

    /// Same regression class as `tor_list_refresh_does_not_overwrite_existing_list_with_empty_result`:
    /// a fetch that "succeeds" but parses to zero ranges must not silently
    /// empty out an already-populated list. Network-free — exercises
    /// `apply_fetch_result` directly rather than `refresh`.
    #[test]
    fn vpn_list_refresh_does_not_overwrite_existing_list_with_empty_result() {
        let list = VpnList::new();
        {
            let mut ranges = list.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n");
        }

        list.apply_fetch_result(Ok(Vec::new()));

        {
            let ranges = list.ranges.lock().unwrap();
            assert_eq!(
                ranges.len(),
                1,
                "a zero-entry fetch result must not clear a previously-populated list"
            );
        }
        assert!(list.contains(&"45.85.106.10".parse().unwrap()));
    }

    #[test]
    fn vpn_blocking_blocks_vpn_ip() {
        let vpn = VpnList::new();
        {
            let mut ranges = vpn.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n");
        }
        let checker = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: true,
            tor_list: None,
            vpn_list: Some(Arc::new(vpn)),
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        assert!(!checker.is_allowed("45.85.106.10".parse().unwrap()));

        let events = checker.block_log.recent_blocks();
        assert_eq!(events[0].reason, BlockEventReason::Vpn);

        let c = checker.block_log.counters();
        assert_eq!(c.vpn, 1);
    }

    #[test]
    fn vpn_blocking_allows_non_vpn() {
        let vpn = VpnList::new();
        {
            let mut ranges = vpn.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n");
        }
        let checker = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: true,
            tor_list: None,
            vpn_list: Some(Arc::new(vpn)),
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        assert!(checker.is_allowed("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn vpn_disabled_allows_vpn_ips() {
        let vpn = VpnList::new();
        {
            let mut ranges = vpn.ranges.lock().unwrap();
            *ranges = parse_vpn_list("45.85.106.0/24\n");
        }
        let checker = IpReputationChecker {
            providers: vec![],
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold: 80,
            skip_private: true,
            block_tor: false,
            block_vpn: false, // disabled
            tor_list: None,
            vpn_list: Some(Arc::new(vpn)),
            geoip: None,
            block_log: Arc::new(BlockLog::new(200)),
        };
        assert!(checker.is_allowed("45.85.106.10".parse().unwrap()));
    }
}
