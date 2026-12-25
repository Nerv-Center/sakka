//! Sakka's client-IP entry points backed by instance-owned shared resolution.
pub use kiban::proxy::TrustedProxies;

use axum::http::HeaderMap;
use std::net::IpAddr;

/// The client address of a request from the TCP `peer`, or the unspecified
/// address when a proxy passed the request on without saying who the client
/// is. The network boundary applies the same rule, so both agree on which
/// requests are local.
pub fn resolve(peer: IpAddr, headers: &HeaderMap, trusted: &TrustedProxies) -> IpAddr {
    super::network_boundary::known_client(kiban::proxy::resolve(peer, headers, trusted), headers)
}

#[cfg(test)]
mod tests {
    use super::*;
    const X_FORWARDED_FOR: &str = "x-forwarded-for";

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

    #[test]
    fn repeated_xff_lines_use_the_proxy_observed_client() {
        let proxies = tp(&["127.0.0.1"]);
        let mut headers = HeaderMap::new();
        headers.append(X_FORWARDED_FOR, "127.0.0.1".parse().unwrap());
        headers.append(X_FORWARDED_FOR, "203.0.113.77".parse().unwrap());
        let resolved = resolve(ip("127.0.0.1"), &headers, &proxies);
        eprintln!("duplicate XFF resolved client: {resolved}");
        assert_eq!(resolved, ip("203.0.113.77"));
        assert!(!crate::api::is_local_bypass(ip("127.0.0.1"), resolved));
    }

    #[test]
    fn ipv4_mapped_client_keeps_its_ipv4_firewall_identity() {
        let proxies = tp(&["127.0.0.1"]);
        let mut headers = HeaderMap::new();
        headers.insert(X_FORWARDED_FOR, "::ffff:203.0.113.77".parse().unwrap());
        let resolved = resolve(ip("127.0.0.1"), &headers, &proxies);
        eprintln!("mapped IPv4 resolved client: {resolved}");
        assert_eq!(resolved, ip("203.0.113.77"));
        let blocked =
            sakka_db::firewall::FirewallSnapshot::from_lists(&[], &["203.0.113.77".into()]);
        assert!(blocked.is_blocked(&resolved.to_string()));
        assert_eq!(
            proxies.real_client_ip(ip("::ffff:203.0.113.77"), None),
            ip("203.0.113.77"),
        );
        assert!(proxies.contains(ip("::ffff:127.0.0.1")));
    }

    #[test]
    fn xff_client_port_keeps_the_proxy_observed_ip() {
        let proxies = tp(&["127.0.0.1"]);
        let mut headers = HeaderMap::new();
        headers.insert(X_FORWARDED_FOR, "203.0.113.77:49152".parse().unwrap());
        let resolved = resolve(ip("127.0.0.1"), &headers, &proxies);
        eprintln!("XFF with client port resolved to: {resolved}");
        assert_eq!(resolved, ip("203.0.113.77"));

        headers.insert(X_FORWARDED_FOR, "[2001:db8::42]:49152".parse().unwrap());
        assert_eq!(
            resolve(ip("127.0.0.1"), &headers, &proxies),
            ip("2001:db8::42"),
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

    /// The entry the proxy wrote is no address, so the client is unknown. The
    /// entries to its left came from the client and are not believed.
    #[test]
    fn an_entry_that_is_no_address_ends_the_walk() {
        let proxies = tp(&["10.0.0.1"]);
        for line in [
            "203.0.113.9, not-an-ip",
            "203.0.113.9, unknown",
            "203.0.113.9,",
        ] {
            assert_eq!(
                proxies.real_client_ip(ip("10.0.0.1"), Some(line)),
                ip("10.0.0.1"),
                "{line}"
            );
        }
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
    /// same trust rule. With no trusted proxies, it returns the peer.
    #[test]
    fn resolve_with_empty_configuration_returns_peer() {
        let mut headers = HeaderMap::new();
        headers.insert(X_FORWARDED_FOR, "1.2.3.4".parse().unwrap());
        assert_eq!(
            resolve(ip("203.0.113.9"), &headers, &TrustedProxies::default()),
            ip("203.0.113.9")
        );
    }

    /// A proxy on localhost passed the request on, so loopback is not where
    /// the client is. Any other address stands, whoever sent the header.
    #[test]
    fn a_loopback_client_behind_a_proxy_is_unknown() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        for proxies in [tp(&[]), tp(&["127.0.0.1", "::1"])] {
            for loopback in ["127.0.0.1", "127.8.8.8", "::1"] {
                assert_eq!(
                    resolve(ip(loopback), &headers, &proxies),
                    ip("0.0.0.0"),
                    "{loopback}"
                );
                assert_eq!(
                    resolve(ip(loopback), &HeaderMap::new(), &proxies),
                    ip(loopback)
                );
            }
            assert_eq!(
                resolve(ip("192.168.1.80"), &headers, &proxies),
                ip("192.168.1.80")
            );
        }
        // The proxy on 10.0.0.1 has a client on its own machine.
        headers.insert(X_FORWARDED_FOR, "127.0.0.1".parse().unwrap());
        assert_eq!(
            resolve(ip("10.0.0.1"), &headers, &tp(&["10.0.0.1"])),
            ip("0.0.0.0")
        );
    }
}
