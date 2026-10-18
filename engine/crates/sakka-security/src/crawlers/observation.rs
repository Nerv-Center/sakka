//! Bounded, observation-only content collection budgets. Never denies a request.
use super::identity::IdentityVerdict;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Instant,
};

pub const WINDOW_SECONDS: u64 = 600;
pub const MAX_BUCKETS: usize = 2048;
pub const MAX_QUEUED: usize = 128;
pub const MAX_EVENTS_PER_MINUTE: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObservationMode {
    Off,
    Observe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CollectionLimits {
    pub requests: u64,
    pub documents: u64,
    pub bytes: u64,
    pub concurrent: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ObservationConfig {
    pub mode: ObservationMode,
    pub limits: CollectionLimits,
}
impl Default for ObservationConfig {
    fn default() -> Self {
        Self {
            mode: ObservationMode::Observe,
            limits: CollectionLimits {
                requests: 240,
                documents: 60,
                bytes: 20 * 1024 * 1024,
                concurrent: 8,
            },
        }
    }
}
impl ObservationConfig {
    pub fn from_settings(values: &HashMap<String, String>) -> Self {
        let mut config = Self::default();
        if values
            .get("crawler.observation_mode")
            .is_some_and(|v| v == "off")
        {
            config.mode = ObservationMode::Off;
        }
        let number = |key: &str, default, max| {
            values
                .get(key)
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v > 0 && *v <= max)
                .unwrap_or(default)
        };
        config.limits.requests = number(
            "crawler.observation_requests",
            config.limits.requests,
            100_000,
        );
        config.limits.documents = number(
            "crawler.observation_documents",
            config.limits.documents,
            500,
        );
        config.limits.bytes = number("crawler.observation_mib", 20, 1024) * 1024 * 1024;
        config.limits.concurrent = number(
            "crawler.observation_concurrent",
            config.limits.concurrent,
            128,
        );
        config
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BudgetScope {
    Client,
    Account,
    Ip,
    Network,
    Instance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObservationReason {
    Requests,
    Documents,
    Bytes,
    Concurrent,
    UnverifiedCrawler,
    TrackingCapacity,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CollectionCounts {
    pub requests: u64,
    pub documents: u64,
    pub bytes: u64,
    pub concurrent: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CrawlerObservation {
    pub reason: ObservationReason,
    pub scope: BudgetScope,
    pub counts: CollectionCounts,
    pub limits: CollectionLimits,
    pub window_seconds: u64,
    pub identity: IdentityVerdict,
    pub ip: IpAddr,
    pub account_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct ObservationSnapshot {
    pub config: ObservationConfig,
    pub window_seconds: u64,
    pub tracked_buckets: usize,
    pub queued_events: usize,
    pub dropped_events: u64,
    pub untracked_buckets: u64,
    pub observed_responses: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum BucketKey {
    Client(u64),
    Account(i64),
    Ip(IpAddr),
    Network(IpAddr),
    Instance,
}
impl BucketKey {
    fn scope(&self) -> BudgetScope {
        match self {
            Self::Client(_) => BudgetScope::Client,
            Self::Account(_) => BudgetScope::Account,
            Self::Ip(_) => BudgetScope::Ip,
            Self::Network(_) => BudgetScope::Network,
            Self::Instance => BudgetScope::Instance,
        }
    }
    fn multiplier(&self) -> u64 {
        match self {
            Self::Client(_) | Self::Account(_) => 1,
            Self::Ip(_) => 4,
            Self::Network(_) => 16,
            Self::Instance => 128,
        }
    }
    fn tracks_documents(&self) -> bool {
        matches!(self, Self::Client(_) | Self::Account(_) | Self::Ip(_))
    }
}
struct Bucket {
    counts: CollectionCounts,
    documents: std::collections::HashSet<u64>,
    started: Instant,
    last_seen: Instant,
    reported: u8,
}
impl Bucket {
    fn new(now: Instant) -> Self {
        Self {
            counts: CollectionCounts::default(),
            documents: Default::default(),
            started: now,
            last_seen: now,
            reported: 0,
        }
    }
    fn advance(&mut self, now: Instant) {
        if now.saturating_duration_since(self.started).as_secs() >= WINDOW_SECONDS {
            self.counts = CollectionCounts {
                concurrent: self.counts.concurrent,
                ..Default::default()
            };
            self.documents.clear();
            self.reported = 0;
            self.started = now;
        }
        self.last_seen = now;
    }
    fn findings(
        &mut self,
        key: &BucketKey,
        limits: CollectionLimits,
        identity: IdentityVerdict,
        ip: IpAddr,
        account: Option<i64>,
    ) -> Vec<CrawlerObservation> {
        let factor = key.multiplier();
        let limits = CollectionLimits {
            requests: limits.requests * factor,
            documents: if key.tracks_documents() {
                limits.documents * factor
            } else {
                0
            },
            bytes: limits.bytes * factor,
            concurrent: limits.concurrent * factor,
        };
        let checks = [
            (
                ObservationReason::Requests,
                self.counts.requests > limits.requests,
            ),
            (
                ObservationReason::Documents,
                key.tracks_documents() && self.counts.documents > limits.documents,
            ),
            (ObservationReason::Bytes, self.counts.bytes > limits.bytes),
            (
                ObservationReason::Concurrent,
                self.counts.concurrent > limits.concurrent,
            ),
            (
                ObservationReason::UnverifiedCrawler,
                matches!(key, BucketKey::Client(_) | BucketKey::Account(_))
                    && identity.status == super::identity::IdentityStatus::Unverified,
            ),
        ];
        checks
            .into_iter()
            .filter_map(|(reason, exceeded)| {
                let bit = 1 << reason as u8;
                if !exceeded || self.reported & bit != 0 {
                    return None;
                }
                self.reported |= bit;
                Some(CrawlerObservation {
                    reason,
                    scope: key.scope(),
                    counts: self.counts,
                    limits,
                    window_seconds: WINDOW_SECONDS,
                    identity,
                    ip,
                    account_id: account,
                })
            })
            .collect()
    }
}
struct ObserverState {
    config: ObservationConfig,
    generation: u64,
    buckets: HashMap<BucketKey, Bucket>,
    pending: std::collections::VecDeque<CrawlerObservation>,
    event_window: Option<Instant>,
    event_count: usize,
    last_cleanup: Option<Instant>,
    dropped: u64,
    untracked: u64,
    responses: u64,
}
impl ObserverState {
    fn push(&mut self, event: CrawlerObservation, now: Instant) {
        if self
            .event_window
            .is_none_or(|start| now.saturating_duration_since(start).as_secs() >= 60)
        {
            self.event_window = Some(now);
            self.event_count = 0;
        }
        if self.pending.len() >= MAX_QUEUED || self.event_count >= MAX_EVENTS_PER_MINUTE {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.event_count += 1;
        self.pending.push_back(event);
    }
}
pub struct CollectionObserver {
    state: Mutex<ObserverState>,
}
pub struct CollectionLease {
    observer: Arc<CollectionObserver>,
    keys: Vec<BucketKey>,
    generation: u64,
    ip: IpAddr,
    account: Option<i64>,
    identity: IdentityVerdict,
}
fn fingerprint(value: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}
fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V4(ip) => IpAddr::V4((u32::from(ip) & 0xffffff00).into()),
        IpAddr::V6(ip) => IpAddr::V6((u128::from(ip) & (!0u128 << 64)).into()),
    }
}
impl CollectionObserver {
    pub fn new(config: ObservationConfig) -> Self {
        Self {
            state: Mutex::new(ObserverState {
                config,
                generation: 0,
                buckets: HashMap::new(),
                pending: Default::default(),
                event_window: None,
                event_count: 0,
                last_cleanup: None,
                dropped: 0,
                untracked: 0,
                responses: 0,
            }),
        }
    }
    pub fn configure(&self, config: ObservationConfig) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.config == config {
            return;
        }
        state.config = config;
        state.generation = state.generation.wrapping_add(1);
        state.buckets.clear();
        state.pending.clear();
        state.event_window = None;
        state.event_count = 0;
        state.last_cleanup = None;
    }
    pub fn config(&self) -> ObservationConfig {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).config
    }
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        self: &Arc<Self>,
        ip: IpAddr,
        ua: &str,
        account: Option<i64>,
        document: Option<&str>,
        identity: IdentityVerdict,
        now: Instant,
    ) -> Option<CollectionLease> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.config.mode == ObservationMode::Off {
            return None;
        }
        let limits = state.config.limits;
        let ip = ip.to_canonical();
        if state
            .last_cleanup
            .is_none_or(|t| now.saturating_duration_since(t).as_secs() >= 30)
        {
            state.buckets.retain(|_, b| {
                b.counts.concurrent > 0
                    || now.saturating_duration_since(b.last_seen).as_secs() < WINDOW_SECONDS
            });
            state.last_cleanup = Some(now);
        }
        // Account identity has been authenticated by the server. The anonymous
        // fingerprint is only a bucket hint, never identity or an exemption.
        let client = account.map_or_else(
            || BucketKey::Client(fingerprint((ip, ua))),
            BucketKey::Account,
        );
        let mut keys = Vec::with_capacity(4);
        // Instance first: capacity exhaustion must not lose aggregate coverage.
        for key in [
            BucketKey::Instance,
            BucketKey::Network(network(ip)),
            BucketKey::Ip(ip),
            client,
        ] {
            if !state.buckets.contains_key(&key) && state.buckets.len() >= MAX_BUCKETS {
                state.untracked = state.untracked.saturating_add(1);
                if state.untracked == 1 {
                    state.push(
                        CrawlerObservation {
                            reason: ObservationReason::TrackingCapacity,
                            scope: BudgetScope::Instance,
                            counts: CollectionCounts::default(),
                            limits,
                            window_seconds: WINDOW_SECONDS,
                            identity,
                            ip,
                            account_id: account,
                        },
                        now,
                    );
                }
                continue;
            }
            let bucket = state
                .buckets
                .entry(key.clone())
                .or_insert_with(|| Bucket::new(now));
            bucket.advance(now);
            bucket.counts.requests = bucket.counts.requests.saturating_add(1);
            bucket.counts.concurrent = bucket.counts.concurrent.saturating_add(1);
            // Stop retaining document hashes after the threshold is crossed.
            // Network/instance buckets meter traffic volume, not distinct pages.
            if key.tracks_documents()
                && let Some(document) = document
            {
                let cap = (limits.documents.min(500) * key.multiplier() + 1) as usize;
                if bucket.documents.len() < cap {
                    bucket.documents.insert(fingerprint(document));
                }
                bucket.counts.documents = bucket.documents.len() as u64;
            }
            let events = bucket.findings(&key, limits, identity, ip, account);
            for event in events {
                state.push(event, now);
            }
            keys.push(key);
        }
        state.responses = state.responses.saturating_add(1);
        Some(CollectionLease {
            observer: self.clone(),
            keys,
            generation: state.generation,
            ip,
            account,
            identity,
        })
    }
    pub fn drain(&self, limit: usize) -> Vec<CrawlerObservation> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let count = limit.min(state.pending.len());
        state.pending.drain(..count).collect()
    }
    pub fn record_delivery_failure(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.dropped = state.dropped.saturating_add(1);
    }
    pub fn snapshot(&self) -> ObservationSnapshot {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        ObservationSnapshot {
            config: state.config,
            window_seconds: WINDOW_SECONDS,
            tracked_buckets: state.buckets.len(),
            queued_events: state.pending.len(),
            dropped_events: state.dropped,
            untracked_buckets: state.untracked,
            observed_responses: state.responses,
        }
    }
}
impl CollectionLease {
    pub fn add_bytes(&self, bytes: u64, now: Instant) {
        let mut state = self
            .observer
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.generation != self.generation {
            return;
        }
        let limits = state.config.limits;
        for key in &self.keys {
            if let Some(bucket) = state.buckets.get_mut(key) {
                bucket.advance(now);
                bucket.counts.bytes = bucket.counts.bytes.saturating_add(bytes);
                let events = bucket.findings(key, limits, self.identity, self.ip, self.account);
                for event in events {
                    state.push(event, now);
                }
            }
        }
    }
}
impl Drop for CollectionLease {
    fn drop(&mut self) {
        let mut state = self
            .observer
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.generation != self.generation {
            return;
        }
        for key in &self.keys {
            if let Some(bucket) = state.buckets.get_mut(key) {
                bucket.counts.concurrent = bucket.counts.concurrent.saturating_sub(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::identity::{IdentityStatus, SearchProvider};
    use super::*;
    use std::time::Duration;
    fn identity() -> IdentityVerdict {
        IdentityVerdict {
            status: IdentityStatus::NotSearch,
            provider: None,
        }
    }
    fn observer() -> Arc<CollectionObserver> {
        Arc::new(CollectionObserver::new(ObservationConfig::default()))
    }
    fn read(
        o: &Arc<CollectionObserver>,
        ip: &str,
        ua: &str,
        account: Option<i64>,
        doc: &str,
        now: Instant,
    ) -> CollectionLease {
        o.begin(ip.parse().unwrap(), ua, account, Some(doc), identity(), now)
            .expect("observation lease")
    }
    #[test]
    fn repeated_document_counts_reads_but_not_distinct_documents() {
        let o = observer();
        let now = Instant::now();
        for _ in 0..241 {
            drop(read(&o, "192.0.2.1", "browser", None, "/one", now));
        }
        let events = o.drain(128);
        let event = events
            .iter()
            .find(|e| e.reason == ObservationReason::Requests && e.scope == BudgetScope::Client)
            .unwrap();
        assert_eq!(event.counts.requests, 241);
        assert_eq!(event.counts.documents, 1);
        assert!(
            !events
                .iter()
                .any(|e| e.reason == ObservationReason::Documents)
        );
    }
    #[test]
    fn distinct_document_threshold_and_window_expiry() {
        let o = observer();
        let now = Instant::now();
        for n in 0..61 {
            drop(read(
                &o,
                "192.0.2.1",
                "browser",
                None,
                &format!("/{n}"),
                now,
            ));
        }
        assert!(
            o.drain(128)
                .iter()
                .any(|e| e.reason == ObservationReason::Documents)
        );
        drop(read(
            &o,
            "192.0.2.1",
            "browser",
            None,
            "/new",
            now + Duration::from_secs(601),
        ));
        assert!(o.drain(128).is_empty());
    }
    #[test]
    fn account_budget_survives_ip_rotation_and_ip_budget_survives_ua_rotation() {
        let o = observer();
        let now = Instant::now();
        for n in 0..61 {
            drop(read(
                &o,
                &format!("192.0.2.{}", n + 1),
                "browser",
                Some(7),
                &format!("/{n}"),
                now,
            ));
        }
        assert!(
            o.drain(128).iter().any(
                |e| e.scope == BudgetScope::Account && e.reason == ObservationReason::Documents
            )
        );
        let o = observer();
        for n in 0..241 {
            drop(read(
                &o,
                "192.0.2.1",
                &format!("ua{n}"),
                None,
                &format!("/{n}"),
                now,
            ));
        }
        assert!(
            o.drain(128)
                .iter()
                .any(|e| e.scope == BudgetScope::Ip && e.reason == ObservationReason::Documents)
        );
    }
    #[test]
    fn streamed_bytes_and_concurrency_are_observed_and_drop_releases_slot() {
        let o = observer();
        let now = Instant::now();
        let mut leases = Vec::new();
        for _ in 0..9 {
            leases.push(read(&o, "192.0.2.1", "browser", None, "/one", now));
        }
        assert!(
            o.drain(128)
                .iter()
                .any(|e| e.reason == ObservationReason::Concurrent)
        );
        leases[0].add_bytes(21 * 1024 * 1024, now);
        assert!(
            o.drain(128)
                .iter()
                .any(|e| e.reason == ObservationReason::Bytes)
        );
        drop(leases);
        let later = now + Duration::from_secs(601);
        let _lease = read(&o, "192.0.2.1", "browser", None, "/one", later);
        assert!(
            o.drain(128).is_empty(),
            "all prior streams released their slots"
        );
    }
    #[test]
    fn missing_verification_is_not_reported_as_impersonation() {
        let o = observer();
        let now = Instant::now();
        for status in [
            IdentityStatus::Unavailable,
            IdentityStatus::Unsupported,
            IdentityStatus::Verified,
        ] {
            drop(o.begin(
                "192.0.2.1".parse().unwrap(),
                "Googlebot",
                None,
                Some("/"),
                IdentityVerdict {
                    status,
                    provider: Some(SearchProvider::Google),
                },
                now,
            ));
        }
        assert!(o.drain(128).is_empty());
        for _ in 0..5 {
            drop(o.begin(
                "192.0.2.1".parse().unwrap(),
                "Googlebot",
                None,
                Some("/"),
                IdentityVerdict {
                    status: IdentityStatus::Unverified,
                    provider: Some(SearchProvider::Google),
                },
                now,
            ));
        }
        let events = o.drain(128);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.reason == ObservationReason::UnverifiedCrawler)
                .count(),
            1
        );
    }
    #[test]
    fn tracking_and_event_queue_are_bounded_under_identity_churn() {
        let o = observer();
        let now = Instant::now();
        for n in 0..5000u32 {
            let ip = IpAddr::V4(std::net::Ipv4Addr::from(0xc0000000 + n));
            drop(o.begin(
                ip,
                "Googlebot",
                None,
                Some("/"),
                IdentityVerdict {
                    status: IdentityStatus::Unverified,
                    provider: Some(SearchProvider::Google),
                },
                now,
            ));
        }
        let stats = o.snapshot();
        assert!(stats.tracked_buckets <= MAX_BUCKETS);
        assert!(stats.queued_events <= MAX_EVENTS_PER_MINUTE);
        assert!(stats.untracked_buckets > 0);
        assert!(stats.dropped_events > 0);
    }
    #[test]
    fn off_mode_and_reconfiguration_do_not_leak_old_inflight_state() {
        let o = observer();
        let now = Instant::now();
        let old = read(&o, "192.0.2.1", "browser", None, "/one", now);
        let config = ObservationConfig {
            mode: ObservationMode::Off,
            ..ObservationConfig::default()
        };
        o.configure(config);
        assert!(
            o.begin(
                "192.0.2.1".parse().unwrap(),
                "browser",
                None,
                Some("/"),
                identity(),
                now
            )
            .is_none()
        );
        old.add_bytes(100_000_000, now);
        drop(old);
        assert!(o.drain(128).is_empty());
        assert_eq!(o.snapshot().tracked_buckets, 0);
    }
}
