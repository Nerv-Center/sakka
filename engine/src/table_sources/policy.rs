//! Validates public HTTPS destinations before any socket is opened.
//! A resolved address is pinned per request; mixed public/private answers fail.

use sakka_content::source_error::SourceError;
use std::net::{IpAddr, SocketAddr};
use url::Url;

fn invalid() -> SourceError {
    SourceError::Invalid("Source must use an approved public HTTPS destination".into())
}
pub(crate) fn endpoint(value: &str) -> Result<Url, SourceError> {
    if value
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(invalid());
    }
    let url = Url::parse(value).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) if allowed_ip(ip.into()) => (),
        Some(url::Host::Ipv6(ip)) if allowed_ip(ip.into()) => (),
        Some(url::Host::Domain(host)) if !host.is_empty() => (),
        _ => return Err(invalid()),
    }
    Ok(url)
}
// Ordinary public unicast only. Special protocol/translation ranges are excluded
// conservatively even where a registry assigns a globally reachable exception.
// Registries: https://www.iana.org/assignments/iana-ipv4-special-registry/
// and https://www.iana.org/assignments/iana-ipv6-special-registry/.
fn allowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192
                    && ((b == 0 && (c == 0 || c == 2)) || (b == 88 && c == 99) || b == 168))
                || (a == 198 && ((b == 18 || b == 19) || (b == 51 && c == 100)))
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            let segments = ip.segments();
            segments[0] & 0xe000 == 0x2000
                && !(segments[0] == 0x2001 && segments[1] & 0xfe00 == 0)
                && !(segments[0] == 0x2001 && segments[1] == 0x0db8)
                && segments[0] != 0x2002
                && !(segments[0] == 0x3fff && segments[1] & 0xf000 == 0)
        }
    }
}
pub(super) fn destination(url: &Url, answers: &[IpAddr]) -> Result<SocketAddr, SourceError> {
    if answers.is_empty() || answers.len() > 16 || answers.iter().any(|ip| !allowed_ip(*ip)) {
        return Err(invalid());
    }
    let literal = match url.host() {
        Some(url::Host::Ipv4(ip)) => Some(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => Some(IpAddr::V6(ip)),
        Some(url::Host::Domain(_)) => None,
        None => return Err(invalid()),
    };
    if literal.is_some_and(|expected| answers.iter().any(|actual| *actual != expected)) {
        return Err(invalid());
    }
    Ok(SocketAddr::new(answers[0], 443))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ip(value: &str) -> IpAddr {
        value.parse().unwrap()
    }
    #[test]
    fn endpoints_require_explicit_public_https_without_credentials() {
        for url in [
            "http://example.com/a.csv",
            "https://user:password@example.com/a",
            "https://user@example.com/a",
            "https://example.com:444/a",
            "https://example.com/a#secret",
            " https://example.com/a",
            "https://example.com/\nsecret",
            "https://example.com\\private",
            "https://127.1/a",
            "https://2130706433/a",
            "https://[::1]/a",
            "https://169.254.169.254/a",
        ] {
            assert!(endpoint(url).is_err(), "{url:?}");
        }
        for url in [
            "https://example.com/a.csv?format=csv",
            "https://example.com:443/a",
            "https://8.8.8.8/data",
            "https://[2606:4700:4700::1111]/data",
        ] {
            assert!(endpoint(url).is_ok(), "{url}");
        }
    }
    #[test]
    fn special_and_translation_addresses_are_never_fetch_destinations() {
        for value in [
            "0.0.0.0",
            "0.12.34.56",
            "10.2.3.4",
            "100.64.0.1",
            "100.127.255.254",
            "127.255.1.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.254",
            "192.0.0.8",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.0.1",
            "198.18.0.1",
            "198.19.255.254",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "239.255.255.255",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:8.8.8.8",
            "64:ff9b::a00:1",
            "64:ff9b:1::1",
            "100::1",
            "2001::1",
            "2001:2::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "3fff::1",
            "fc00::1",
            "fd00::1",
            "fe80::1",
            "ff02::1",
        ] {
            assert!(!allowed_ip(ip(value)), "{value}");
        }
        for value in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "104.18.0.1",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "2a00:1450:4000::1",
        ] {
            assert!(allowed_ip(ip(value)), "{value}");
        }
    }
    #[test]
    fn all_dns_answers_are_validated_and_the_selected_address_is_pinned() {
        let url = endpoint("https://example.com/data").unwrap();
        assert!(destination(&url, &[]).is_err());
        for answers in [
            vec![ip("8.8.8.8"), ip("127.0.0.1")],
            vec![ip("10.0.0.1"), ip("1.1.1.1")],
            vec![ip("2606:4700:4700::1111"), ip("::ffff:169.254.169.254")],
        ] {
            assert!(destination(&url, &answers).is_err());
        }
        assert_eq!(
            destination(&url, &[ip("8.8.8.8"), ip("1.1.1.1")]).unwrap(),
            "8.8.8.8:443".parse().unwrap()
        );
        assert!(destination(&url, &vec![ip("8.8.8.8"); 17]).is_err());
        let literal = endpoint("https://8.8.8.8/data").unwrap();
        assert!(destination(&literal, &[ip("1.1.1.1")]).is_err());
        assert_eq!(
            destination(&literal, &[ip("8.8.8.8")]).unwrap().ip(),
            ip("8.8.8.8")
        );
    }
}
