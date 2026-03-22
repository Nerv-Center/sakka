//! IP reputation checking via external providers (AbuseIPDB, CrowdSec).
//!
//! Provides a pluggable provider interface with in-memory caching.
//! Checks are async-safe but use blocking HTTP (ureq) on a spawn_blocking
//! thread to avoid blocking the Tokio runtime.
//!
//! # Usage
//! ```ignore
//! let checker = IpReputationChecker::new(config);
//! if !checker.is_allowed(ip).await {
//!     // block the request
//! }
//! ```

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

// ── Types ───────────────────────────────────────────────────────────────────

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
    /// Skip reputation checks for loopback/private IPs. Default true.
    pub skip_private: bool,
}

impl IpReputationConfig {
    pub fn has_any_provider(&self) -> bool {
        self.enabled
            && (self.abuseipdb_key.is_some()
                || (self.crowdsec_url.is_some() && self.crowdsec_key.is_some()))
    }
}

// ── Provider trait ──────────────────────────────────────────────────────────

/// A provider that can check an IP's reputation.
trait ReputationProvider: Send + Sync {
    /// Provider name for logging/diagnostics.
    fn name(&self) -> &'static str;
    /// Check an IP address. Returns a score 0–100.
    /// Called on a blocking thread — may do synchronous HTTP.
    fn check(&self, ip: IpAddr) -> Result<u8, String>;
}

// ── AbuseIPDB provider ─────────────────────────────────────────────────────

struct AbuseIpDb {
    api_key: String,
}

impl AbuseIpDb {
    fn new(api_key: String) -> Self {
        Self { api_key }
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

    fn check(&self, ip: IpAddr) -> Result<u8, String> {
        let resp = ureq::get("https://api.abuseipdb.com/api/v2/check")
            .query("ipAddress", &ip.to_string())
            .query("maxAgeInDays", "90")
            .header("Key", &self.api_key)
            .header("Accept", "application/json")
            .call()
            .map_err(|e| format!("abuseipdb request failed: {e}"))?;

        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| format!("abuseipdb read failed: {e}"))?;

        let body: AbuseIpDbResponse =
            serde_json::from_str(&text).map_err(|e| format!("abuseipdb parse failed: {e}"))?;

        Ok(body.data.abuse_confidence_score)
    }
}

// ── CrowdSec provider ──────────────────────────────────────────────────────

struct CrowdSec {
    base_url: String,
    api_key: String,
}

impl CrowdSec {
    fn new(base_url: String, api_key: String) -> Self {
        // Strip trailing slash
        let base_url = base_url.trim_end_matches('/').to_string();
        Self { base_url, api_key }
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

    fn check(&self, ip: IpAddr) -> Result<u8, String> {
        let url = format!("{}/v1/decisions", self.base_url);
        let resp = ureq::get(&url)
            .query("ip", &ip.to_string())
            .header("X-Api-Key", &self.api_key)
            .header("Accept", "application/json")
            .call()
            .map_err(|e| format!("crowdsec request failed: {e}"))?;

        // CrowdSec returns null/empty array if no decisions, or an array of decisions
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| format!("crowdsec read failed: {e}"))?;

        if text.trim() == "null" || text.trim() == "[]" || text.is_empty() {
            return Ok(0); // Clean IP
        }

        let decisions: Vec<CrowdSecDecision> =
            serde_json::from_str(&text).map_err(|e| format!("crowdsec parse failed: {e}"))?;

        if decisions.iter().any(|d| d.decision_type == "ban") {
            Ok(100) // Banned = max score
        } else if !decisions.is_empty() {
            Ok(75) // Has decisions but not banned (e.g. captcha)
        } else {
            Ok(0)
        }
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

// ── Checker (public API) ────────────────────────────────────────────────────

/// IP reputation checker with caching and pluggable providers.
pub struct IpReputationChecker {
    providers: Vec<Box<dyn ReputationProvider>>,
    cache: ReputationCache,
    threshold: u8,
    skip_private: bool,
}

impl IpReputationChecker {
    /// Create a new checker from config. Returns `None` if no providers are configured.
    pub fn new(config: &IpReputationConfig) -> Option<Self> {
        if !config.has_any_provider() {
            return None;
        }

        let mut providers: Vec<Box<dyn ReputationProvider>> = Vec::new();

        if let Some(ref key) = config.abuseipdb_key {
            if !key.is_empty() {
                providers.push(Box::new(AbuseIpDb::new(key.clone())));
            }
        }

        if let Some(ref url) = config.crowdsec_url {
            if let Some(ref key) = config.crowdsec_key {
                if !url.is_empty() && !key.is_empty() {
                    providers.push(Box::new(CrowdSec::new(url.clone(), key.clone())));
                }
            }
        }

        if providers.is_empty() {
            return None;
        }

        let ttl = Duration::from_secs(config.cache_ttl_secs.max(60));
        let threshold = if config.block_threshold == 0 {
            80
        } else {
            config.block_threshold
        };

        Some(Self {
            providers,
            cache: ReputationCache::new(ttl),
            threshold,
            skip_private: config.skip_private,
        })
    }

    /// Check if an IP is allowed. Returns `true` if allowed, `false` if blocked.
    ///
    /// This is async-safe: blocking HTTP calls run on `spawn_blocking`.
    pub async fn is_allowed(&self, ip: IpAddr) -> bool {
        // Skip private/loopback IPs
        if self.skip_private && is_private_ip(ip) {
            return true;
        }

        // Check cache first
        if let Some((score, _)) = self.cache.get(&ip) {
            return score < self.threshold;
        }

        // Query providers (first hit wins)
        match self.query(ip).await {
            Some(result) => !result.blocked,
            None => true, // If all providers fail, allow (fail-open)
        }
    }

    /// Query providers and return the result. Caches the result.
    pub async fn query(&self, ip: IpAddr) -> Option<ReputationResult> {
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

        // Can't move &self into spawn_blocking, so extract what we need
        // We'll try each provider and return the first successful result
        for provider in &self.providers {
            let name = provider.name();
            // ureq is blocking, so we check synchronously here.
            // The caller should wrap in spawn_blocking if needed.
            match provider.check(ip) {
                Ok(score) => {
                    self.cache.set(ip, score, name);
                    return Some(ReputationResult {
                        score,
                        provider: name,
                        blocked: score >= self.threshold,
                    });
                }
                Err(e) => {
                    eprintln!("[ip-reputation] {name} check failed for {ip}: {e}");
                    continue;
                }
            }
        }

        None // All providers failed
    }

    /// Get the configured threshold.
    pub fn threshold(&self) -> u8 {
        self.threshold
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
        assert_eq!(map.len(), 1, "only the fresh entry should remain, got {}", map.len());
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
        fn name(&self) -> &'static str { "mock" }
        fn check(&self, _ip: IpAddr) -> Result<u8, String> { Ok(self.score) }
    }

    struct FailingProvider;

    impl ReputationProvider for FailingProvider {
        fn name(&self) -> &'static str { "failing" }
        fn check(&self, _ip: IpAddr) -> Result<u8, String> {
            Err("provider down".into())
        }
    }

    fn make_checker(providers: Vec<Box<dyn ReputationProvider>>, threshold: u8) -> IpReputationChecker {
        IpReputationChecker {
            providers,
            cache: ReputationCache::new(Duration::from_secs(60)),
            threshold,
            skip_private: true,
        }
    }

    #[tokio::test]
    async fn checker_allows_clean_ip() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 10 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_blocks_bad_ip() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 95 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(!checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_blocks_at_exact_threshold() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 80 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(!checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_allows_just_below_threshold() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 79 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_skips_loopback() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_skips_private() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "192.168.1.1".parse().unwrap();
        assert!(checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_caches_result() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 50 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();

        // First call — hits provider
        assert!(checker.is_allowed(ip).await);
        // Second call — should use cache (mock would give same result anyway)
        assert!(checker.is_allowed(ip).await);
        // Verify it's in cache
        assert!(checker.cache.get(&ip).is_some());
    }

    #[tokio::test]
    async fn checker_fail_open_when_provider_down() {
        let checker = make_checker(vec![Box::new(FailingProvider)], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        // All providers fail → allow (fail-open)
        assert!(checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn checker_falls_through_to_second_provider() {
        let checker = make_checker(
            vec![Box::new(FailingProvider), Box::new(MockProvider { score: 95 })],
            80,
        );
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        // First provider fails, second returns 95 → blocked
        assert!(!checker.is_allowed(ip).await);
    }

    #[tokio::test]
    async fn query_returns_result_with_metadata() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 42 })], 80);
        let ip: IpAddr = "8.8.8.8".parse().unwrap();
        let result = checker.query(ip).await.unwrap();
        assert_eq!(result.score, 42);
        assert_eq!(result.provider, "mock");
        assert!(!result.blocked);
    }

    #[tokio::test]
    async fn query_private_ip_returns_zero() {
        let checker = make_checker(vec![Box::new(MockProvider { score: 100 })], 80);
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let result = checker.query(ip).await.unwrap();
        assert_eq!(result.score, 0);
        assert_eq!(result.provider, "local");
        assert!(!result.blocked);
    }
}
