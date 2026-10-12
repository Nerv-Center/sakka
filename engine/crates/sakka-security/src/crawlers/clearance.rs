//! Signed, short-lived clearance for the lightweight JavaScript check.
//!
//! This is not human verification: a browser or a client processing the
//! challenge can obtain clearance. It prevents invented cookies, client
//! substitution and indefinite replay without storing per-visitor state.
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub const JS_CHALLENGE_COOKIE: &str = "sakka_crawler_clearance";
pub const CLEARANCE_TTL_SECS: u64 = 3600;

fn signature(secret: &[u8], ip: &str, ua: &str, expires: u64) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    // Domain separation permits use of the site's existing signing secret
    // without accepting tokens from another purpose (e.g. share links).
    mac.update(b"sakka:crawler-clearance:v1\0");
    mac.update(&expires.to_be_bytes());
    mac.update(&(ip.len() as u64).to_be_bytes());
    mac.update(ip.as_bytes());
    mac.update(ua.as_bytes());
    mac
}

pub fn clearance_token(secret: &[u8], ip: &str, ua: &str, now: u64) -> String {
    let expires = now.saturating_add(CLEARANCE_TTL_SECS);
    let bytes = signature(secret, ip, ua, expires).finalize().into_bytes();
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("v1.{expires}.{hex}")
}

pub fn valid_clearance_cookie(cookie: &str, secret: &[u8], ip: &str, ua: &str, now: u64) -> bool {
    let mut values = cookie.split(';').filter_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == JS_CHALLENGE_COOKIE).then_some(value)
    });
    let Some(token) = values.next() else {
        return false;
    };
    if values.next().is_some() || token.len() > 100 {
        return false;
    }
    let mut parts = token.split('.');
    if parts.next() != Some("v1") {
        return false;
    }
    let Some(expires) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
        return false;
    };
    if expires <= now || expires > now.saturating_add(CLEARANCE_TTL_SECS) {
        return false;
    }
    let Some(hex) = parts.next() else {
        return false;
    };
    if parts.next().is_some() || hex.len() != 64 {
        return false;
    }
    let mut bytes = [0u8; 32];
    for (i, pair) in hex.as_bytes().chunks_exact(2).enumerate() {
        let nibble = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        let (Some(high), Some(low)) = (nibble(pair[0]), nibble(pair[1])) else {
            return false;
        };
        bytes[i] = (high << 4) | low;
    }
    signature(secret, ip, ua, expires)
        .verify_slice(&bytes)
        .is_ok()
}

/// Reload the existing location instead of interpolating a request path into
/// JavaScript. This preserves query parameters and avoids redirect injection.
pub fn js_challenge_page(token: &str) -> String {
    let cookie = serde_json::to_string(&format!(
        "{JS_CHALLENGE_COOKIE}={token};path=/;SameSite=Lax;max-age={CLEARANCE_TTL_SECS}"
    ))
    .expect("serialize cookie")
    .replace('<', "\\u003c")
    .replace('>', "\\u003e")
    .replace('&', "\\u0026");
    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>Verifying</title></head><body>
<script>document.cookie={cookie}+(location.protocol==="https:"?";Secure":"");location.reload();</script>
<noscript><p>JavaScript is needed to continue.</p></noscript>
</body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const IP: &str = "203.0.113.20";
    const UA: &str = "Mozilla/5.0";
    fn cookie() -> String {
        format!(
            "{JS_CHALLENGE_COOKIE}={}",
            clearance_token(b"secret", IP, UA, 1000)
        )
    }

    #[test]
    fn valid_clearance_is_bound_to_client_key_and_expiry() {
        let cookie = cookie();
        assert!(valid_clearance_cookie(&cookie, b"secret", IP, UA, 1000));
        assert!(valid_clearance_cookie(&cookie, b"secret", IP, UA, 4599));
        assert!(!valid_clearance_cookie(&cookie, b"secret", IP, UA, 4600));
        assert!(!valid_clearance_cookie(&cookie, b"other-key", IP, UA, 1000));
        assert!(!valid_clearance_cookie(
            &cookie,
            b"secret",
            "203.0.113.21",
            UA,
            1000
        ));
        assert!(!valid_clearance_cookie(
            &cookie,
            b"secret",
            IP,
            "GPTBot/1.4",
            1000
        ));
    }

    #[test]
    fn forged_tampered_duplicate_and_malformed_cookies_fail() {
        for cookie in [
            "_sk=1".to_string(),
            "unrelated_sk_suffix=anything".to_string(),
            format!(
                "prefix_{JS_CHALLENGE_COOKIE}={}",
                clearance_token(b"secret", IP, UA, 1000)
            ),
            format!("{JS_CHALLENGE_COOKIE}=0"),
            cookie().replace("4600", "4601"),
            format!("{}; {}", cookie(), cookie()),
            cookie() + "0",
            cookie().replace("v1.", "v2."),
            format!("{JS_CHALLENGE_COOKIE}=v1.4600.{}", "é".repeat(32)),
            format!(
                "{JS_CHALLENGE_COOKIE}=v1.18446744073709551616.{}",
                "a".repeat(64)
            ),
        ] {
            assert!(
                !valid_clearance_cookie(&cookie, b"secret", IP, UA, 1000),
                "{cookie}"
            );
        }
        assert!(valid_clearance_cookie(
            &format!("other=ok;{}; third=value", cookie()),
            b"secret",
            IP,
            UA,
            1000
        ));
    }

    #[test]
    fn challenge_does_not_embed_an_executable_token_or_rewrite_location() {
        let page = js_challenge_page("\"</script><script>alert(1)</script>");
        assert_eq!(page.matches("<script>").count(), 1);
        assert!(page.contains("location.reload()"));
        assert!(!page.contains("location.replace("));
        assert!(page.contains(";Secure"));
    }
}
