use http::{HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};

/// Configurable HTTP security headers. All fields are optional:
/// - absent → sensible default is applied
/// - `""` (empty string) → header is disabled
/// - any value → used as-is
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct HeadersConfig {
    pub content_security_policy: Option<String>,
    pub x_frame_options: Option<String>,
    pub cross_origin_opener_policy: Option<String>,
    pub x_content_type_options: Option<String>,
    pub referrer_policy: Option<String>,
    pub permissions_policy: Option<String>,
}

/// Default CSP — no inline scripts needed (all scripts are external files).
/// `style-src 'unsafe-inline'` is required for dynamic inline `style=""`
/// attributes on template elements (cover images, section backgrounds).
/// Injected `<style>` tags (the actual CSS exfiltration vector) are stripped
/// by ammonia's HTML sanitizer before content reaches the reader.
const DEFAULT_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'; frame-src 'self' https://www.youtube-nocookie.com; object-src 'none'; base-uri 'self'; frame-ancestors 'self'";

pub fn resolve_security_headers(
    config: &HeadersConfig,
    base_url: &str,
) -> Vec<(HeaderName, HeaderValue)> {
    let mut headers = Vec::new();

    let pairs: &[(&Option<String>, &str, &str)] = &[
        (
            &config.content_security_policy,
            "content-security-policy",
            DEFAULT_CSP,
        ),
        (&config.x_frame_options, "x-frame-options", "SAMEORIGIN"),
        (
            &config.cross_origin_opener_policy,
            "cross-origin-opener-policy",
            "same-origin",
        ),
        (
            &config.x_content_type_options,
            "x-content-type-options",
            "nosniff",
        ),
        (
            &config.referrer_policy,
            "referrer-policy",
            "strict-origin-when-cross-origin",
        ),
        (
            &config.permissions_policy,
            "permissions-policy",
            "camera=(), microphone=(), geolocation=()",
        ),
    ];

    for (configured, name, default) in pairs {
        let value = match configured {
            None => Some(*default),
            Some(v) if v.is_empty() => None,
            Some(v) => Some(v.as_str()),
        };
        if let Some(v) = value
            && let (Ok(n), Ok(val)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(v),
            )
        {
            headers.push((n, val));
        }
    }

    // Auto-add HSTS when base_url uses HTTPS (1 year, includeSubDomains).
    let is_https = url::Url::parse(base_url)
        .map(|u| u.scheme() == "https")
        .unwrap_or(false);
    if is_https && let Ok(n) = HeaderName::from_bytes(b"strict-transport-security") {
        headers.push((
            n,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        ));
    }

    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsts_added_for_https_base_url() {
        let config = HeadersConfig::default();
        let headers = resolve_security_headers(&config, "https://example.com");
        let hsts = headers
            .iter()
            .find(|(n, _)| n == "strict-transport-security");
        assert!(
            hsts.is_some(),
            "HSTS header must be present for HTTPS base_url"
        );
        assert_eq!(
            hsts.unwrap().1.to_str().unwrap(),
            "max-age=31536000; includeSubDomains"
        );
    }

    #[test]
    fn hsts_not_added_for_http_base_url() {
        let config = HeadersConfig::default();
        let headers = resolve_security_headers(&config, "http://localhost:8080");
        let hsts = headers
            .iter()
            .find(|(n, _)| n == "strict-transport-security");
        assert!(hsts.is_none(), "HSTS must NOT be added for HTTP base_url");
    }

    #[test]
    fn default_headers_present() {
        let config = HeadersConfig::default();
        let headers = resolve_security_headers(&config, "http://localhost");
        let names: Vec<&str> = headers.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"content-security-policy"));
        assert!(names.contains(&"x-frame-options"));
        assert!(names.contains(&"x-content-type-options"));
        assert!(names.contains(&"referrer-policy"));
        assert!(names.contains(&"permissions-policy"));

        let csp = headers
            .iter()
            .find(|(name, _)| name == "content-security-policy")
            .unwrap()
            .1
            .to_str()
            .unwrap();
        assert!(csp.contains("object-src 'none'"));
        assert!(csp.contains("base-uri 'self'"));
        assert!(csp.contains("frame-ancestors 'self'"));
    }

    #[test]
    fn empty_string_disables_header() {
        let config = HeadersConfig {
            x_frame_options: Some(String::new()), // disable
            ..Default::default()
        };
        let headers = resolve_security_headers(&config, "http://localhost");
        let xfo = headers.iter().find(|(n, _)| n == "x-frame-options");
        assert!(xfo.is_none(), "empty string should disable the header");
    }

    #[test]
    fn custom_value_overrides_default() {
        let config = HeadersConfig {
            referrer_policy: Some("no-referrer".to_string()),
            ..Default::default()
        };
        let headers = resolve_security_headers(&config, "http://localhost");
        let rp = headers
            .iter()
            .find(|(n, _)| n == "referrer-policy")
            .unwrap();
        assert_eq!(rp.1.to_str().unwrap(), "no-referrer");
    }
}

#[cfg(test)]
mod video_provider_tests {
    #[test]
    fn embeds_allow_only_the_named_video_provider() {
        let csp = super::DEFAULT_CSP;
        assert!(csp.contains("frame-src 'self' https://www.youtube-nocookie.com;"));
        assert!(csp.contains("script-src 'self';"));
        assert!(!csp.contains("frame-src https:"));
    }
}
