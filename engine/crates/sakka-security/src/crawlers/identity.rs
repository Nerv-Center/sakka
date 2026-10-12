//! Verified search-crawler identity backed by operator-published IP feeds.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdentityStatus {
    NotSearch,
    Verified,
    Unverified,
    Unavailable,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchProvider {
    Google,
    Bing,
    Apple,
    DuckDuckGo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct IdentityVerdict {
    pub status: IdentityStatus,
    pub provider: Option<SearchProvider>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FeedAvailability {
    Missing,
    Fresh,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProviderIdentityStatus {
    pub provider: SearchProvider,
    pub availability: FeedAvailability,
    pub fresh: bool,
    pub entry_count: usize,
    pub last_success_age_seconds: Option<u64>,
    pub last_failure_age_seconds: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshErrorKind {
    Fetch,
    HttpStatus,
    TooLarge,
    InvalidFeed,
    EmptyFeed,
    TooManyEntries,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshError {
    pub provider: SearchProvider,
    pub kind: RefreshErrorKind,
    pub detail: String,
}

impl fmt::Display for RefreshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} identity feed {:?}: {}",
            self.provider, self.kind, self.detail
        )
    }
}

impl std::error::Error for RefreshError {}

const FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;
const MAX_NETWORKS: usize = 10_000;
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum IpNetwork {
    V4 { network: u32, prefix: u8 },
    V6 { network: u128, prefix: u8 },
}

impl IpNetwork {
    fn parse(value: &str) -> Option<Self> {
        let (address, prefix) = value.split_once('/')?;
        let address: IpAddr = address.parse().ok()?;
        let prefix: u8 = prefix.parse().ok()?;
        match address {
            IpAddr::V4(address) if prefix <= 32 => {
                let raw = u32::from(address);
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                (raw & mask == raw).then_some(Self::V4 {
                    network: raw,
                    prefix,
                })
            }
            IpAddr::V6(address) if prefix <= 128 => {
                let raw = u128::from(address);
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                (raw & mask == raw).then_some(Self::V6 {
                    network: raw,
                    prefix,
                })
            }
            _ => None,
        }
    }

    fn contains(self, address: IpAddr) -> bool {
        match (self, address) {
            (Self::V4 { network, prefix }, IpAddr::V4(address)) => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                u32::from(address) & mask == network
            }
            (Self::V6 { network, prefix }, IpAddr::V6(address)) => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                u128::from(address) & mask == network
            }
            _ => false,
        }
    }
}

#[derive(Debug)]
struct Snapshot {
    networks: Vec<IpNetwork>,
    fetched_at: Instant,
}

#[derive(Debug, Default)]
struct ProviderCache {
    snapshot: Option<Snapshot>,
    last_failure: Option<Instant>,
}

#[derive(Debug, Default)]
struct Cache {
    providers: HashMap<SearchProvider, ProviderCache>,
}

#[derive(Debug, Clone, Default)]
pub struct IdentityStore {
    cache: Arc<RwLock<Cache>>,
}

impl IdentityStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn verify(&self, ua: &str, ip: IpAddr, now: Instant) -> IdentityVerdict {
        // Applebot-Extended is a robots.txt usage-control token, not a crawler.
        // Without this guard the existing substring classifier sees "Applebot".
        if ua.to_ascii_lowercase().contains("applebot-extended") {
            return IdentityVerdict {
                status: IdentityStatus::NotSearch,
                provider: None,
            };
        }
        let Some(bot) = super::classify_ua(ua) else {
            return IdentityVerdict {
                status: IdentityStatus::NotSearch,
                provider: None,
            };
        };
        if bot.category != super::BotCategory::SearchEngine {
            return IdentityVerdict {
                status: IdentityStatus::NotSearch,
                provider: None,
            };
        }
        let Some(provider) = SearchProvider::from_robots_name(bot.robots_name) else {
            return IdentityVerdict {
                status: IdentityStatus::Unsupported,
                provider: None,
            };
        };

        let cache = self
            .cache
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(snapshot) = cache
            .providers
            .get(&provider)
            .and_then(|state| state.snapshot.as_ref())
        else {
            return IdentityVerdict {
                status: IdentityStatus::Unavailable,
                provider: Some(provider),
            };
        };
        if now.saturating_duration_since(snapshot.fetched_at) > FRESH_FOR {
            return IdentityVerdict {
                status: IdentityStatus::Unavailable,
                provider: Some(provider),
            };
        }
        let status = if snapshot.networks.iter().any(|network| network.contains(ip)) {
            IdentityStatus::Verified
        } else {
            IdentityStatus::Unverified
        };
        IdentityVerdict {
            status,
            provider: Some(provider),
        }
    }

    /// Fetch all operator feeds. This blocks and belongs in a background or
    /// `spawn_blocking` task; request verification never performs I/O.
    pub fn refresh(&self, now: Instant) -> Result<(), RefreshError> {
        let mut first_error = None;
        for provider in SearchProvider::ALL {
            let result = match fetch_feed(provider) {
                Ok(body) => self.apply_feed(provider, &body, now),
                Err(error) => {
                    self.record_failure(provider, now);
                    Err(error)
                }
            };
            if let Err(error) = result {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    #[doc(hidden)]
    pub fn apply_feed(
        &self,
        provider: SearchProvider,
        body: &[u8],
        now: Instant,
    ) -> Result<(), RefreshError> {
        let networks = match parse_feed(provider, body) {
            Ok(networks) => networks,
            Err(error) => {
                self.record_failure(provider, now);
                return Err(error);
            }
        };
        let mut cache = self
            .cache
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let state = cache.providers.entry(provider).or_default();
        state.snapshot = Some(Snapshot {
            networks,
            fetched_at: now,
        });
        Ok(())
    }

    pub fn status(&self, provider: SearchProvider, now: Instant) -> ProviderIdentityStatus {
        let cache = self
            .cache
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let state = cache.providers.get(&provider);
        let snapshot = state.and_then(|state| state.snapshot.as_ref());
        let success_age =
            snapshot.map(|snapshot| now.saturating_duration_since(snapshot.fetched_at));
        let fresh = success_age.is_some_and(|age| age <= FRESH_FOR);
        ProviderIdentityStatus {
            provider,
            availability: match snapshot {
                None => FeedAvailability::Missing,
                Some(_) if fresh => FeedAvailability::Fresh,
                Some(_) => FeedAvailability::Expired,
            },
            fresh,
            entry_count: snapshot.map_or(0, |snapshot| snapshot.networks.len()),
            last_success_age_seconds: success_age.map(|age| age.as_secs()),
            last_failure_age_seconds: state
                .and_then(|state| state.last_failure)
                .map(|failure| now.saturating_duration_since(failure).as_secs()),
        }
    }

    pub fn statuses(&self, now: Instant) -> Vec<ProviderIdentityStatus> {
        SearchProvider::ALL
            .into_iter()
            .map(|provider| self.status(provider, now))
            .collect()
    }

    fn record_failure(&self, provider: SearchProvider, now: Instant) {
        self.cache
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .providers
            .entry(provider)
            .or_default()
            .last_failure = Some(now);
    }
}

impl SearchProvider {
    pub const ALL: [Self; 4] = [Self::Google, Self::Bing, Self::Apple, Self::DuckDuckGo];

    fn from_robots_name(name: &str) -> Option<Self> {
        match name {
            "Googlebot" => Some(Self::Google),
            "Bingbot" => Some(Self::Bing),
            "Applebot" => Some(Self::Apple),
            "DuckDuckBot" => Some(Self::DuckDuckGo),
            _ => None,
        }
    }

    fn feed_url(self) -> &'static str {
        match self {
            Self::Google => {
                "https://developers.google.com/static/crawling/ipranges/common-crawlers.json"
            }
            Self::Bing => "https://www.bing.com/toolbox/bingbot.json",
            Self::Apple => "https://search.developer.apple.com/applebot.json",
            Self::DuckDuckGo => "https://duckduckgo.com/duckduckbot.json",
        }
    }
}

#[derive(Deserialize)]
struct FeedDocument {
    #[serde(rename = "creationTime")]
    creation_time: String,
    prefixes: Vec<FeedPrefix>,
}

#[derive(Deserialize)]
struct FeedPrefix {
    #[serde(rename = "ipv4Prefix")]
    ipv4_prefix: Option<String>,
    #[serde(rename = "ipv6Prefix")]
    ipv6_prefix: Option<String>,
}

fn parse_feed(provider: SearchProvider, body: &[u8]) -> Result<Vec<IpNetwork>, RefreshError> {
    let error = |kind, detail: String| RefreshError {
        provider,
        kind,
        detail,
    };
    if body.len() > MAX_FEED_BYTES {
        return Err(error(
            RefreshErrorKind::TooLarge,
            format!("{} bytes exceeds {MAX_FEED_BYTES}", body.len()),
        ));
    }
    let document: FeedDocument = serde_json::from_slice(body)
        .map_err(|cause| error(RefreshErrorKind::InvalidFeed, cause.to_string()))?;
    if document.creation_time.trim().is_empty() {
        return Err(error(
            RefreshErrorKind::InvalidFeed,
            "creationTime was empty".into(),
        ));
    }
    if document.prefixes.is_empty() {
        return Err(error(
            RefreshErrorKind::EmptyFeed,
            "feed contained no prefixes".into(),
        ));
    }
    if document.prefixes.len() > MAX_NETWORKS {
        return Err(error(
            RefreshErrorKind::TooManyEntries,
            format!(
                "{} prefixes exceeds {MAX_NETWORKS}",
                document.prefixes.len()
            ),
        ));
    }
    let mut networks = Vec::with_capacity(document.prefixes.len());
    for prefix in document.prefixes {
        let value = match (prefix.ipv4_prefix, prefix.ipv6_prefix) {
            (Some(value), None) | (None, Some(value)) => value,
            _ => {
                return Err(error(
                    RefreshErrorKind::InvalidFeed,
                    "prefix must contain exactly one IP family".into(),
                ));
            }
        };
        let network = IpNetwork::parse(&value).ok_or_else(|| {
            error(
                RefreshErrorKind::InvalidFeed,
                format!("invalid CIDR: {value}"),
            )
        })?;
        networks.push(network);
    }
    networks.sort_unstable_by_key(|network| match network {
        IpNetwork::V4 { network, prefix } => (0, *network as u128, *prefix),
        IpNetwork::V6 { network, prefix } => (1, *network, *prefix),
    });
    networks.dedup();
    if networks.is_empty() {
        return Err(error(
            RefreshErrorKind::EmptyFeed,
            "feed contained no unique prefixes".into(),
        ));
    }
    Ok(networks)
}

fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(FETCH_TIMEOUT))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

fn fetch_feed(provider: SearchProvider) -> Result<Vec<u8>, RefreshError> {
    let mut response = http_agent()
        .get(provider.feed_url())
        .call()
        .map_err(|cause| RefreshError {
            provider,
            kind: RefreshErrorKind::Fetch,
            detail: cause.to_string(),
        })?;
    if !response.status().is_success() {
        return Err(RefreshError {
            provider,
            kind: RefreshErrorKind::HttpStatus,
            detail: format!("HTTP {}", response.status()),
        });
    }
    let body = response
        .body_mut()
        .with_config()
        .limit((MAX_FEED_BYTES + 1) as u64)
        .read_to_vec()
        .map_err(|cause| RefreshError {
            provider,
            kind: RefreshErrorKind::Fetch,
            detail: cause.to_string(),
        })?;
    if body.len() > MAX_FEED_BYTES {
        return Err(RefreshError {
            provider,
            kind: RefreshErrorKind::TooLarge,
            detail: format!("response exceeded {MAX_FEED_BYTES} bytes"),
        });
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const GOOGLE_FEED: &[u8] = br#"{
        "creationTime":"2026-09-18T14:46:19.000000",
        "prefixes":[
            {"ipv4Prefix":"66.249.64.0/27"},
            {"ipv6Prefix":"2001:4860:4801:10::/64"}
        ]
    }"#;

    fn ip(value: &str) -> IpAddr {
        value.parse().unwrap()
    }

    #[test]
    fn google_claim_is_verified_only_for_a_fresh_matching_range() {
        let now = Instant::now();
        let store = IdentityStore::new();
        store
            .apply_feed(SearchProvider::Google, GOOGLE_FEED, now)
            .unwrap();

        assert_eq!(
            store.verify("Googlebot/2.1", ip("66.249.64.12"), now),
            IdentityVerdict {
                status: IdentityStatus::Verified,
                provider: Some(SearchProvider::Google)
            },
        );
        assert_eq!(
            store.verify("Googlebot/2.1", ip("66.249.65.12"), now),
            IdentityVerdict {
                status: IdentityStatus::Unverified,
                provider: Some(SearchProvider::Google)
            },
        );
    }

    #[test]
    fn missing_or_expired_feed_is_unavailable() {
        let now = Instant::now();
        let store = IdentityStore::new();
        assert_eq!(
            store.verify("bingbot/2.0", ip("157.55.39.1"), now).status,
            IdentityStatus::Unavailable
        );

        store
            .apply_feed(SearchProvider::Google, GOOGLE_FEED, now)
            .unwrap();
        assert_eq!(
            store
                .verify(
                    "Googlebot/2.1",
                    ip("66.249.64.12"),
                    now + Duration::from_secs(86_401)
                )
                .status,
            IdentityStatus::Unavailable,
        );
        assert_eq!(
            store
                .status(SearchProvider::Google, now + Duration::from_secs(86_401))
                .availability,
            FeedAvailability::Expired
        );
    }

    #[test]
    fn ai_or_mixed_ai_search_claims_never_gain_search_trust() {
        let now = Instant::now();
        let store = IdentityStore::new();
        store
            .apply_feed(SearchProvider::Google, GOOGLE_FEED, now)
            .unwrap();

        for ua in [
            "GPTBot/1.0",
            "GPTBot/1.0 Googlebot/2.1",
            "Applebot-Extended/1.0",
        ] {
            assert_eq!(
                store.verify(ua, ip("66.249.64.12"), now),
                IdentityVerdict {
                    status: IdentityStatus::NotSearch,
                    provider: None
                },
            );
        }
    }

    #[test]
    fn unsupported_search_claim_is_explicit() {
        let verdict =
            IdentityStore::new().verify("YandexBot/3.0", ip("203.0.113.1"), Instant::now());
        assert_eq!(
            verdict,
            IdentityVerdict {
                status: IdentityStatus::Unsupported,
                provider: None
            }
        );
    }

    #[test]
    fn each_published_provider_claim_uses_its_own_snapshot() {
        let now = Instant::now();
        let store = IdentityStore::new();
        for (provider, ua, address) in [
            (SearchProvider::Google, "Googlebot/2.1", "66.249.64.1"),
            (SearchProvider::Bing, "bingbot/2.0", "157.55.39.1"),
            (SearchProvider::Apple, "Applebot/0.1", "17.241.208.161"),
            (
                SearchProvider::DuckDuckGo,
                "DuckDuckBot/1.1",
                "104.43.54.127",
            ),
        ] {
            let feed = format!(
                r#"{{"creationTime":"2026-09-18T00:00:00Z","prefixes":[{{"ipv4Prefix":"{address}/32"}}]}}"#
            );
            store.apply_feed(provider, feed.as_bytes(), now).unwrap();
            assert_eq!(
                store.verify(ua, ip(address), now),
                IdentityVerdict {
                    status: IdentityStatus::Verified,
                    provider: Some(provider)
                },
            );
        }
        assert_eq!(
            serde_json::to_string(&SearchProvider::DuckDuckGo).unwrap(),
            r#""duck_duck_go""#
        );
    }

    #[test]
    fn malformed_empty_or_oversize_feed_cannot_erase_good_data() {
        let now = Instant::now();
        let store = IdentityStore::new();
        store
            .apply_feed(SearchProvider::Google, GOOGLE_FEED, now)
            .unwrap();
        for bad in [
            b"not json".as_slice(),
            br#"{"prefixes":[]}"#.as_slice(),
            br#"{"prefixes":[{"ipv4Prefix":"66.249.64.0/27"}]}"#.as_slice(),
        ] {
            assert!(
                store
                    .apply_feed(SearchProvider::Google, bad, now + Duration::from_secs(1))
                    .is_err()
            );
            assert_eq!(
                store
                    .verify(
                        "Googlebot/2.1",
                        ip("66.249.64.12"),
                        now + Duration::from_secs(1)
                    )
                    .status,
                IdentityStatus::Verified
            );
        }
        let oversized = vec![b' '; 2 * 1024 * 1024 + 1];
        assert!(
            store
                .apply_feed(
                    SearchProvider::Google,
                    &oversized,
                    now + Duration::from_secs(2)
                )
                .is_err()
        );
        assert_eq!(
            store
                .verify(
                    "Googlebot/2.1",
                    ip("66.249.64.12"),
                    now + Duration::from_secs(2)
                )
                .status,
            IdentityStatus::Verified
        );
        let status = store.status(SearchProvider::Google, now + Duration::from_secs(2));
        assert_eq!(status.availability, FeedAvailability::Fresh);
        assert_eq!(status.last_success_age_seconds, Some(2));
        assert_eq!(status.last_failure_age_seconds, Some(0));
    }

    #[test]
    fn exact_ipv4_and_ipv6_networks_match_without_family_crossing() {
        let now = Instant::now();
        let store = IdentityStore::new();
        store
            .apply_feed(SearchProvider::Google, GOOGLE_FEED, now)
            .unwrap();
        assert_eq!(
            store.verify("Googlebot", ip("66.249.64.31"), now).status,
            IdentityStatus::Verified
        );
        assert_eq!(
            store.verify("Googlebot", ip("66.249.64.32"), now).status,
            IdentityStatus::Unverified
        );
        assert_eq!(
            store
                .verify("Googlebot", ip("2001:4860:4801:10::cafe"), now)
                .status,
            IdentityStatus::Verified
        );
        assert_eq!(
            store
                .verify("Googlebot", ip("2001:4860:4801:11::1"), now)
                .status,
            IdentityStatus::Unverified
        );
    }

    #[test]
    fn feed_entry_count_and_http_redirects_are_bounded() {
        let now = Instant::now();
        let store = IdentityStore::new();
        let prefixes = (0..=MAX_NETWORKS)
            .map(|_| r#"{"ipv4Prefix":"192.0.2.1/32"}"#)
            .collect::<Vec<_>>()
            .join(",");
        let feed = format!(r#"{{"creationTime":"2026-09-18T00:00:00Z","prefixes":[{prefixes}]}}"#);
        let error = store
            .apply_feed(SearchProvider::Google, feed.as_bytes(), now)
            .unwrap_err();
        assert_eq!(error.kind, RefreshErrorKind::TooManyEntries);

        let config = http_agent().config();
        assert_eq!(config.max_redirects(), 0);
        assert!(config.https_only());
        assert_eq!(config.timeouts().connect, Some(CONNECT_TIMEOUT));
        assert_eq!(config.timeouts().global, Some(FETCH_TIMEOUT));
    }
}
