//! Real client IP resolution behind trusted reverse proxies.
//!
//! The firewall and audit log must act on the **client's** IP, not the TCP
//! peer. When Sakka runs behind a reverse proxy — the usual TLS-termination
//! setup — every request's peer address is the proxy. A naive peer-IP read then
//! makes the firewall act on the proxy: it blocks nobody (every request shares
//! one IP) or, when the proxy is on loopback, bypasses the firewall entirely via
//! the loopback shortcut. The real client lives in `X-Forwarded-For`.
//!
//! But `X-Forwarded-For` is attacker-controlled, so it may be honoured **only**
//! when the immediate peer is a configured trusted proxy. A direct, possibly
//! hostile, client cannot spoof its address simply by sending the header. The
//! trust list is deployment config (`trusted_proxies` in `sakka.toml`), set once
//! at startup and immutable for the life of the process.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::OnceLock;

use axum::http::HeaderMap;

use sakka_db::firewall::{cidr_match, parse_ip_list};

/// The `X-Forwarded-For` header name (lowercased for `HeaderMap` lookup).
const X_FORWARDED_FOR: &str = "x-forwarded-for";

/// A parsed set of trusted reverse-proxy addresses (exact IPs + CIDR ranges).
#[derive(Debug, Default)]
pub struct TrustedProxies {
    exact: HashSet<IpAddr>,
    cidrs: Vec<(IpAddr, u32)>,
}

impl TrustedProxies {
    /// Parse the `trusted_proxies` config (a list of `"1.2.3.4"` /
    /// `"10.0.0.0/8"` strings). Unparseable entries are dropped.
    pub fn from_strings(rows: &[String]) -> Self {
        let (exact, cidrs) = parse_ip_list(rows);
        Self { exact, cidrs }
    }

    /// Whether `addr` is one of the trusted proxies.
    pub fn contains(&self, addr: IpAddr) -> bool {
        self.exact.contains(&addr)
            || self
                .cidrs
                .iter()
                .any(|&(net, prefix)| cidr_match(net, prefix, addr))
    }

    /// Whether no proxies are trusted — the default. In this mode
    /// `X-Forwarded-For` is never honoured and the peer is always the client.
    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.cidrs.is_empty()
    }

    /// Resolve the real client IP from the TCP `peer` and the request's
    /// `X-Forwarded-For` value (the raw header string, or `None`).
    ///
    /// Security model:
    /// - If the peer is **not** a trusted proxy, the peer *is* the client. A
    ///   direct connection cannot spoof its IP by sending `X-Forwarded-For`, so
    ///   the header is ignored entirely.
    /// - If the peer **is** a trusted proxy, the real client is the right-most
    ///   `X-Forwarded-For` entry that is not itself a trusted proxy — the
    ///   address the outermost trusted proxy actually observed. Each proxy
    ///   *appends* the peer it saw, so walking from the right past trusted hops
    ///   lands on the genuine client and defeats any entries a hostile client
    ///   prepended.
    /// - With no usable `X-Forwarded-For` (absent, empty, or all hops trusted),
    ///   fall back to the peer.
    pub fn real_client_ip(&self, peer: IpAddr, xff: Option<&str>) -> IpAddr {
        if !self.contains(peer) {
            return peer;
        }
        if let Some(xff) = xff {
            for part in xff.rsplit(',') {
                if let Ok(ip) = part.trim().parse::<IpAddr>() {
                    if !self.contains(ip) {
                        return ip;
                    }
                }
            }
        }
        peer
    }
}

/// Process-wide trusted-proxy set, installed once from config at startup.
static TRUSTED_PROXIES: OnceLock<TrustedProxies> = OnceLock::new();

/// Install the trusted-proxy set. Called once during server startup; a second
/// call is ignored (the first wins) — the set is immutable for the process.
pub fn set_trusted_proxies(tp: TrustedProxies) {
    let _ = TRUSTED_PROXIES.set(tp);
}

/// The installed trusted-proxy set, or an empty set ("trust nothing") when
/// unset — the safe default for tests and no-proxy deployments.
fn trusted() -> &'static TrustedProxies {
    static EMPTY: OnceLock<TrustedProxies> = OnceLock::new();
    TRUSTED_PROXIES
        .get()
        .unwrap_or_else(|| EMPTY.get_or_init(TrustedProxies::default))
}

/// Resolve the real client IP for a request from its TCP `peer` and headers,
/// using the process trusted-proxy set. This is what the request middleware
/// calls; the trust decision lives in [`TrustedProxies::real_client_ip`].
pub fn resolve(peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    let xff = headers.get(X_FORWARDED_FOR).and_then(|v| v.to_str().ok());
    trusted().real_client_ip(peer, xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    fn tp(rows: &[&str]) -> TrustedProxies {
        TrustedProxies::from_strings(&rows.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    /// THE BUG. A direct (untrusted) client sets `X-Forwarded-For` to spoof a
    /// different IP. Before the fix the firewall acted on the peer regardless,
    /// but more importantly any future XFF read must NOT trust this: the peer is
    /// the client and the header is ignored.
    #[test]
    fn untrusted_peer_ignores_spoofed_xff() {
        let proxies = tp(&["10.0.0.1"]);
        let real = proxies.real_client_ip(ip("203.0.113.9"), Some("1.2.3.4"));
        assert_eq!(
            real,
            ip("203.0.113.9"),
            "spoofed XFF from an untrusted peer must be ignored"
        );
    }

    /// Default config (no trusted proxies): `X-Forwarded-For` is never honoured,
    /// so the firewall keeps acting on the real peer — the secure default for a
    /// directly-exposed single binary.
    #[test]
    fn empty_set_always_uses_peer() {
        let proxies = TrustedProxies::default();
        assert!(proxies.is_empty());
        assert_eq!(
            proxies.real_client_ip(ip("203.0.113.9"), Some("1.2.3.4")),
            ip("203.0.113.9")
        );
    }

    /// Behind a trusted proxy that appends the client (nginx
    /// `$proxy_add_x_forwarded_for`), the real client is recovered from XFF.
    #[test]
    fn trusted_proxy_derives_real_client() {
        let proxies = tp(&["10.0.0.1"]);
        let real = proxies.real_client_ip(ip("10.0.0.1"), Some("203.0.113.9"));
        assert_eq!(real, ip("203.0.113.9"));
    }

    /// A multi-hop proxy chain: walk right-to-left past trusted hops to the
    /// genuine client. peer = app-proxy (trusted), XFF = "client, edge-proxy".
    #[test]
    fn trusted_chain_skips_trusted_hops() {
        let proxies = tp(&["10.0.0.0/8"]);
        let real = proxies.real_client_ip(ip("10.0.0.1"), Some("203.0.113.9, 10.0.0.2"));
        assert_eq!(
            real,
            ip("203.0.113.9"),
            "walk past trusted hops to the real client"
        );
    }

    /// A hostile client prepends a fake hop; the trusted proxy appends the real
    /// one to the right. The right-most untrusted entry wins, so the spoof is
    /// defeated.
    #[test]
    fn client_prepended_spoof_is_defeated() {
        let proxies = tp(&["10.0.0.1"]);
        let real = proxies.real_client_ip(ip("10.0.0.1"), Some("9.9.9.9, 203.0.113.9"));
        assert_eq!(
            real,
            ip("203.0.113.9"),
            "rightmost untrusted hop wins, not the client's fake"
        );
    }

    /// Trusted peer but no `X-Forwarded-For` — fall back to the peer.
    #[test]
    fn trusted_proxy_no_xff_falls_back_to_peer() {
        let proxies = tp(&["10.0.0.1"]);
        assert_eq!(proxies.real_client_ip(ip("10.0.0.1"), None), ip("10.0.0.1"));
    }

    /// Every XFF hop is itself a trusted proxy — fall back to the peer rather
    /// than returning a proxy address as the "client".
    #[test]
    fn all_hops_trusted_falls_back_to_peer() {
        let proxies = tp(&["10.0.0.0/8"]);
        assert_eq!(
            proxies.real_client_ip(ip("10.0.0.1"), Some("10.0.0.2, 10.0.0.3")),
            ip("10.0.0.1"),
        );
    }

    /// Malformed XFF entries are skipped, landing on the first valid untrusted
    /// address from the right.
    #[test]
    fn garbage_xff_entries_are_skipped() {
        let proxies = tp(&["10.0.0.1"]);
        let real = proxies.real_client_ip(ip("10.0.0.1"), Some("203.0.113.9, not-an-ip"));
        assert_eq!(real, ip("203.0.113.9"));
    }

    /// A CIDR trust range matches proxies within it.
    #[test]
    fn cidr_trusted_range() {
        let proxies = tp(&["172.16.0.0/12"]);
        assert!(proxies.contains(ip("172.16.5.5")));
        assert_eq!(
            proxies.real_client_ip(ip("172.16.5.5"), Some("203.0.113.9")),
            ip("203.0.113.9")
        );
    }

    /// IPv6 peer + client resolve the same way.
    #[test]
    fn ipv6_peer_and_client() {
        let proxies = tp(&["::1"]);
        assert_eq!(
            proxies.real_client_ip(ip("::1"), Some("2001:db8::42")),
            ip("2001:db8::42")
        );
    }

    /// The header-driven entry point reads `X-Forwarded-For` and applies the
    /// same trust rule. Without an installed set (tests), it returns the peer.
    #[test]
    fn resolve_without_installed_set_returns_peer() {
        let mut headers = HeaderMap::new();
        headers.insert(X_FORWARDED_FOR, "1.2.3.4".parse().unwrap());
        assert_eq!(resolve(ip("203.0.113.9"), &headers), ip("203.0.113.9"));
    }
}
