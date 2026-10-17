//! Analytics script injection for Sakka.
//!
//! Generates `<script>` tags for supported analytics providers.
//! This crate is opt-in via `--features analytics` on the main binary.

use serde::Deserialize;

/// Supported analytics providers.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Plausible,
    Umami,
    Fathom,
    Matomo,
    /// Arbitrary script URL — for any provider not explicitly supported.
    Custom,
}

/// Analytics configuration (parsed from `[analytics]` in sakka.toml).
#[derive(Debug, Clone, Deserialize)]
pub struct AnalyticsConfig {
    pub provider: Provider,
    /// Site ID or domain (meaning varies by provider).
    pub site_id: String,
    /// Script URL override. Required for self-hosted instances and `custom` provider.
    /// If omitted, uses the provider's default hosted script URL.
    pub script_url: Option<String>,
    /// Matomo tracker URL (required for Matomo only).
    pub tracker_url: Option<String>,
}

impl AnalyticsConfig {
    /// Generate the HTML `<script>` snippet for this analytics provider.
    ///
    /// Returns an empty string if the config is invalid (e.g. missing required fields).
    pub fn snippet(&self) -> String {
        match self.provider {
            Provider::Plausible => {
                let src = self
                    .script_url
                    .as_deref()
                    .unwrap_or("https://plausible.io/js/script.js");
                format!(
                    r#"<script defer data-domain="{}" src="{}"></script>"#,
                    escape_attr(&self.site_id),
                    escape_attr(src),
                )
            }
            Provider::Umami => {
                let src = self.script_url.as_deref().unwrap_or("");
                if src.is_empty() {
                    return String::new(); // Umami requires self-hosted script URL
                }
                format!(
                    r#"<script defer data-website-id="{}" src="{}"></script>"#,
                    escape_attr(&self.site_id),
                    escape_attr(src),
                )
            }
            Provider::Fathom => {
                let src = self
                    .script_url
                    .as_deref()
                    .unwrap_or("https://cdn.usefathom.com/script.js");
                format!(
                    r#"<script defer data-site="{}" src="{}"></script>"#,
                    escape_attr(&self.site_id),
                    escape_attr(src),
                )
            }
            Provider::Matomo => {
                let tracker = match self.tracker_url.as_deref() {
                    Some(u) if !u.is_empty() => u.trim_end_matches('/'),
                    _ => return String::new(), // Matomo requires tracker URL
                };
                format!(
                    concat!(
                        r#"<script>"#,
                        r#"var _paq=window._paq=window._paq||[];"#,
                        r#"_paq.push(["trackPageView"]);_paq.push(["enableLinkTracking"]);"#,
                        r#"(function(){{var u="{}/";_paq.push(["setTrackerUrl",u+"matomo.php"]);"#,
                        r#"_paq.push(["setSiteId","{}"]);"#,
                        r#"var d=document,g=d.createElement("script"),s=d.getElementsByTagName("script")[0];"#,
                        r#"g.async=true;g.src=u+"matomo.js";s.parentNode.insertBefore(g,s)}})();"#,
                        r#"</script>"#,
                    ),
                    escape_attr(tracker),
                    escape_attr(&self.site_id),
                )
            }
            Provider::Custom => {
                let src = match self.script_url.as_deref() {
                    Some(u) if !u.is_empty() => u,
                    _ => return String::new(),
                };
                format!(r#"<script defer src="{}"></script>"#, escape_attr(src),)
            }
        }
    }
}

/// Inject analytics snippet into HTML by inserting before `</head>`.
///
/// Returns the original HTML unchanged if the snippet is empty.
pub fn inject(html: &str, config: &AnalyticsConfig) -> String {
    let snippet = config.snippet();
    if snippet.is_empty() {
        return html.to_string();
    }
    html.replacen("</head>", &format!("{snippet}\n</head>"), 1)
}

/// Minimal HTML attribute escaping.
fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plausible_default_script() {
        let config = AnalyticsConfig {
            provider: Provider::Plausible,
            site_id: "example.com".into(),
            script_url: None,
            tracker_url: None,
        };
        let snippet = config.snippet();
        assert!(snippet.contains("plausible.io/js/script.js"));
        assert!(snippet.contains(r#"data-domain="example.com""#));
    }

    #[test]
    fn plausible_self_hosted() {
        let config = AnalyticsConfig {
            provider: Provider::Plausible,
            site_id: "example.com".into(),
            script_url: Some("https://stats.example.com/js/script.js".into()),
            tracker_url: None,
        };
        let snippet = config.snippet();
        assert!(snippet.contains("stats.example.com/js/script.js"));
    }

    #[test]
    fn umami_requires_script_url() {
        let config = AnalyticsConfig {
            provider: Provider::Umami,
            site_id: "abc-123".into(),
            script_url: None,
            tracker_url: None,
        };
        assert!(config.snippet().is_empty());
    }

    #[test]
    fn umami_with_script_url() {
        let config = AnalyticsConfig {
            provider: Provider::Umami,
            site_id: "abc-123".into(),
            script_url: Some("https://umami.example.com/script.js".into()),
            tracker_url: None,
        };
        let snippet = config.snippet();
        assert!(snippet.contains(r#"data-website-id="abc-123""#));
        assert!(snippet.contains("umami.example.com/script.js"));
    }

    #[test]
    fn fathom_default() {
        let config = AnalyticsConfig {
            provider: Provider::Fathom,
            site_id: "ABCDEF".into(),
            script_url: None,
            tracker_url: None,
        };
        let snippet = config.snippet();
        assert!(snippet.contains("usefathom.com/script.js"));
        assert!(snippet.contains(r#"data-site="ABCDEF""#));
    }

    #[test]
    fn matomo_requires_tracker_url() {
        let config = AnalyticsConfig {
            provider: Provider::Matomo,
            site_id: "1".into(),
            script_url: None,
            tracker_url: None,
        };
        assert!(config.snippet().is_empty());
    }

    #[test]
    fn matomo_with_tracker() {
        let config = AnalyticsConfig {
            provider: Provider::Matomo,
            site_id: "1".into(),
            script_url: None,
            tracker_url: Some("https://matomo.example.com".into()),
        };
        let snippet = config.snippet();
        assert!(snippet.contains("matomo.example.com"));
        assert!(snippet.contains(r#"setSiteId","1""#));
    }

    #[test]
    fn custom_requires_script_url() {
        let config = AnalyticsConfig {
            provider: Provider::Custom,
            site_id: String::new(),
            script_url: None,
            tracker_url: None,
        };
        assert!(config.snippet().is_empty());
    }

    #[test]
    fn custom_with_url() {
        let config = AnalyticsConfig {
            provider: Provider::Custom,
            site_id: String::new(),
            script_url: Some("https://my-analytics.com/track.js".into()),
            tracker_url: None,
        };
        assert!(config.snippet().contains("my-analytics.com/track.js"));
    }

    #[test]
    fn inject_into_html() {
        let html = "<html><head><title>Test</title></head><body></body></html>";
        let config = AnalyticsConfig {
            provider: Provider::Plausible,
            site_id: "example.com".into(),
            script_url: None,
            tracker_url: None,
        };
        let result = inject(html, &config);
        assert!(result.contains("plausible.io"));
        assert!(result.contains("</head>"));
        // Script should be before </head>
        let script_pos = result.find("plausible.io").unwrap();
        let head_pos = result.find("</head>").unwrap();
        assert!(script_pos < head_pos);
    }

    #[test]
    fn inject_noop_when_empty_snippet() {
        let html = "<html><head></head><body></body></html>";
        let config = AnalyticsConfig {
            provider: Provider::Umami,
            site_id: "x".into(),
            script_url: None, // missing required field
            tracker_url: None,
        };
        let result = inject(html, &config);
        assert_eq!(result, html);
    }

    #[test]
    fn escapes_xss_in_site_id() {
        let config = AnalyticsConfig {
            provider: Provider::Plausible,
            site_id: r#"x" onload="alert(1)"#.into(),
            script_url: None,
            tracker_url: None,
        };
        let snippet = config.snippet();
        assert!(!snippet.contains(r#"onload="alert"#));
        assert!(snippet.contains("&quot;"));
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn escape_attr_never_panics(s in "\\PC{0,200}") {
                let _ = escape_attr(&s);
            }

            #[test]
            fn escape_attr_no_raw_dangerous_chars(s in "\\PC{0,100}") {
                let escaped = escape_attr(&s);
                // After escaping, raw dangerous chars must not appear
                // (they should be entity-encoded)
                // No raw < or > or unescaped "
                prop_assert!(!escaped.contains('<'), "raw < in: {}", escaped);
                prop_assert!(!escaped.contains('>'), "raw > in: {}", escaped);
                prop_assert!(!escaped.contains('"'), "raw \" in: {}", escaped);
            }

            #[test]
            fn escape_attr_idempotent_on_safe_input(s in "[a-zA-Z0-9 _.-]{0,50}") {
                let escaped = escape_attr(&s);
                prop_assert_eq!(&escaped, &s, "safe input should pass through unchanged");
            }

            #[test]
            fn snippet_never_panics(
                site_id in "\\PC{0,50}",
                provider in 0u8..4,
            ) {
                let p = match provider {
                    0 => Provider::Plausible,
                    1 => Provider::Umami,
                    2 => Provider::Fathom,
                    3 => Provider::Matomo,
                    _ => Provider::Custom,
                };
                let config = AnalyticsConfig {
                    provider: p,
                    site_id,
                    script_url: None,
                    tracker_url: None,
                };
                let _ = config.snippet();
            }

            #[test]
            fn snippet_escapes_site_id(site_id in "\\PC{2,30}") {
                let config = AnalyticsConfig {
                    provider: Provider::Plausible,
                    site_id: site_id.clone(),
                    script_url: None,
                    tracker_url: None,
                };
                let snippet = config.snippet();
                let escaped = escape_attr(&site_id);
                // If escaping changed anything, the escaped form must appear in output
                if escaped != site_id {
                    prop_assert!(snippet.contains(&escaped),
                        "escaped site_id '{}' must appear in snippet", escaped);
                }
            }
        }
    }
}
