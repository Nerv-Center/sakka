//! IP reputation configuration, provider, blocklist and dispatch regressions.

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
