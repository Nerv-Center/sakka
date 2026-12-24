//! HTTP cache/header policy and reputation configuration.

use crate::serve::*;

/// The compiled admin document previews inert original files through local blobs.
/// Script and frame sources remain independent of those image/media permissions.
/// `storages` holds the media sources from [`media_sources::for_pages`].
pub(super) fn apply_cms_headers(res: &mut axum::response::Response, storages: &str) {
    if is_html(res) {
        let policy = format!(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:{storages}; media-src 'self' blob:{storages}; font-src 'self'; frame-src 'self' https://www.youtube-nocookie.com; object-src 'none'; base-uri 'self'; frame-ancestors 'self'"
        );
        res.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_str(&policy).expect("sources hold only visible ASCII"),
        );
    }
}

pub(super) fn is_html(res: &axum::response::Response) -> bool {
    res.headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"))
}

/// The content security policy in `resolved` when it is the default, `None`
/// when the operator configured one.
pub(super) fn default_page_policy(
    config: &sakka_content::config::HeadersConfig,
    resolved: &axum::http::HeaderMap,
) -> Option<HeaderValue> {
    match config.content_security_policy {
        Some(_) => None,
        None => resolved.get(header::CONTENT_SECURITY_POLICY).cloned(),
    }
}

const PARSER_WORKER_CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; worker-src 'none'; object-src 'none'; base-uri 'none'";

/// Only the editor's syntax worker script can compile WebAssembly: the parser
/// module in the editor's own instance, and the post file module in the
/// instances the signed-out dialog's Download starts. The admin document and
/// other assets retain their existing script policy and JavaScript eval ban.
pub(super) fn apply_parser_worker_headers(path: &str, res: &mut axum::response::Response) {
    let hash = path
        .strip_prefix("assets/syntax-worker-")
        .and_then(|name| name.strip_suffix(".js"));
    let worker = hash.is_some_and(|hash| {
        !hash.is_empty()
            && hash.len() <= 64
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    });
    let javascript = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| {
            value.as_bytes().starts_with(b"text/javascript")
                || value.as_bytes().starts_with(b"application/javascript")
        });
    if worker && javascript && res.status() == StatusCode::OK {
        res.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(PARSER_WORKER_CSP),
        );
    }
}

/// Mutable theme assets and media revalidate before reuse. Only hashed build
/// assets and fonts keep the immutable cache policy.
pub(super) fn static_cache_control(path: &str) -> &'static str {
    // An owner can make a media file private at the same URL. A shared cache
    // must check the origin again before serving bytes to another visitor.
    if path.starts_with("/media/") {
        return "public, no-cache";
    }
    let theme_asset = path.starts_with("/static/") && !path.starts_with("/static/assets/");
    if theme_asset && (path.ends_with(".css") || path.ends_with(".js")) {
        "public, no-cache"
    } else {
        "public, max-age=31536000, immutable"
    }
}

/// Apply default caching without overriding handler privacy requirements.
pub(super) fn apply_cache_headers(path: &str, res: &mut axum::response::Response) {
    if res.headers().contains_key(header::CACHE_CONTROL) {
        return;
    }
    let policy = if path.starts_with("/static/") || path.starts_with("/media/") {
        static_cache_control(path)
    } else if !path.starts_with("/api/") && !path.starts_with("/_kanri") {
        // Stable page URLs change on publication. Store responses, but require
        // validation before reuse so navigation cannot pin an older generation.
        "public, no-cache"
    } else {
        // API and CMS handlers own their authentication/cache policy.
        return;
    };
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(policy));
}

#[cfg(test)]
pub(super) use kiban::headers::merge_security_headers as apply_security_headers;

/// Resolve the `[headers]` configuration into the headers sent on every
/// response. An invalid configured value is a startup error: dropping it would
/// serve the site without the protection the operator asked for.
pub(super) fn security_header_map(
    config: &sakka_content::config::HeadersConfig,
    base_url: &str,
) -> Result<axum::http::HeaderMap> {
    let headers = mamori::security_headers::resolve_security_headers(
        &mamori::security_headers::HeadersConfig {
            content_security_policy: config.content_security_policy.clone(),
            x_frame_options: config.x_frame_options.clone(),
            cross_origin_opener_policy: config.cross_origin_opener_policy.clone(),
            x_content_type_options: config.x_content_type_options.clone(),
            referrer_policy: config.referrer_policy.clone(),
            permissions_policy: config.permissions_policy.clone(),
        },
        base_url,
    )
    .map_err(|error| {
        anyhow::anyhow!("{error} in the [headers] configuration. Correct it and restart.")
    })?;
    Ok(headers.into_iter().collect())
}

/// Load the IP-reputation config from DB settings, or `None` when the master
/// switch (`security.ip_reputation_enabled`) is off. Split out from
/// `build_ip_reputation_checker_with_carried` so a hot-apply test can inspect
/// the raw values a settings-triggered rebuild reads (e.g.
/// `geoip.blocked_countries`) without needing a GeoIP MMDB fixture just to
/// construct a full checker.
///
/// Returns `Err` on a genuine settings-read failure (e.g. a transient DB
/// error) rather than folding it into "disabled" — a settings-triggered
/// rebuild (`settings_scoped.rs::rebuild_ip_reputation`) must be able to
/// tell "the admin turned this off" apart from "the DB hiccuped", since the
/// latter must never silently swap a live checker out for `None`.
pub(crate) async fn build_ip_reputation_config(
    pool: &db::Pool,
) -> Result<Option<mamori::ip_reputation::IpReputationConfig>> {
    use sakka_db::settings as s;

    /// Load an optional non-empty string setting from the DB.
    async fn load_setting(pool: &db::Pool, key: &str) -> Result<Option<String>> {
        Ok(s::get(pool, key).await?.filter(|v| !v.is_empty()))
    }
    async fn load_bool(pool: &db::Pool, key: &str) -> Result<bool> {
        Ok(load_setting(pool, key)
            .await?
            .map(|v| v == "true")
            .unwrap_or(false))
    }
    async fn load_csv(pool: &db::Pool, key: &str) -> Result<Vec<String>> {
        Ok(load_setting(pool, key)
            .await?
            .map(|v| {
                v.split(',')
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty())
                    .collect()
            })
            .unwrap_or_default())
    }

    if !load_bool(pool, s::IP_REPUTATION_ENABLED).await? {
        return Ok(None);
    }

    Ok(Some(mamori::ip_reputation::IpReputationConfig {
        enabled: true,
        block_threshold: load_setting(pool, s::IP_REPUTATION_THRESHOLD)
            .await?
            .and_then(|v| v.parse().ok())
            .unwrap_or(IP_REP_DEFAULT_THRESHOLD),
        cache_ttl_secs: IP_REP_CACHE_TTL_SECS,
        abuseipdb_key: load_setting(pool, s::IP_REPUTATION_ABUSEIPDB_KEY).await?,
        crowdsec_url: load_setting(pool, s::IP_REPUTATION_CROWDSEC_URL).await?,
        crowdsec_key: load_setting(pool, s::IP_REPUTATION_CROWDSEC_KEY).await?,
        getipintel_email: load_setting(pool, s::IP_REPUTATION_GETIPINTEL_EMAIL).await?,
        // A malformed value reads as "unset", which lands on the
        // provider's documented free tier — the same conservative fallback
        // an empty field gets. Guessing a larger number from a typo is the
        // one outcome that could get this instance refused.
        abuseipdb_daily_quota: load_setting(pool, s::IP_REPUTATION_ABUSEIPDB_DAILY_QUOTA)
            .await?
            .and_then(|v| v.parse().ok()),
        getipintel_minute_quota: load_setting(pool, s::IP_REPUTATION_GETIPINTEL_MINUTE_QUOTA)
            .await?
            .and_then(|v| v.parse().ok()),
        // Sakka's only GetIPIntel allowance is the per-minute one above, and an
        // admin who raises it for a paid plan must not meet a hidden daily cap.
        getipintel_daily_quota: Some(u32::MAX),
        skip_private: true,
        block_tor: load_bool(pool, s::IP_REPUTATION_BLOCK_TOR).await?,
        block_vpn: load_bool(pool, s::IP_REPUTATION_BLOCK_VPN).await?,
        geoip_path: load_setting(pool, "geoip.mmdb_path").await?,
        geoip_blocked_countries: load_csv(pool, "geoip.blocked_countries").await?,
        geoip_allowed_countries: load_csv(pool, "geoip.allowed_countries").await?,
    }))
}

/// Build the IP-reputation checker from DB settings. `carried` holds the
/// outgoing checker's block-history log and its already-loaded Tor/VPN
/// lists — the instance settings PATCH hot-apply path
/// (`settings_scoped.rs::patch_instance_settings`) hands these in so a
/// rebuild triggered by an unrelated reputation key:
/// - keeps the log's counters and hourly ring instead of resetting to zero;
/// - reuses the Tor exit list / X4BNet VPN list instead of re-fetching them
///   synchronously inside the admin's request (only a flag flipping off, or
///   on with nothing carried yet, constructs — and fetches — a fresh one).
///
/// Returns `Ok(None)` when IP-reputation checking is disabled in settings,
/// or when no provider/Tor/VPN/GeoIP protection ends up configured. Returns
/// `Err` only on a genuine settings-read failure — see
/// `build_ip_reputation_config` — or if the blocking construction task
/// below panics or is cancelled.
///
/// `IpReputationChecker::new_with_carried` itself makes no offloading
/// decision (`mamori` has no tokio dependency) — when the Tor or
/// VPN flag just turned on with nothing carried over in `carried`, it
/// performs a synchronous, blocking fetch of that list. This function is
/// the async caller, so it runs the construction on `spawn_blocking` rather
/// than on whichever tokio worker thread is running this future: `config`
/// and `carried` are both owned here, so they move into the closure outright.
pub(crate) async fn build_ip_reputation_checker_with_carried(
    pool: &db::Pool,
    carried: mamori::ip_reputation::CarriedState,
) -> Result<Option<mamori::ip_reputation::IpReputationChecker>> {
    let Some(config) = build_ip_reputation_config(pool).await? else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || {
        mamori::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
    })
    .await
    .map_err(|e| anyhow::anyhow!("IP reputation checker build task panicked or was cancelled: {e}"))
}

/// Build the IP-reputation checker with nothing carried over from a prior
/// instance. Used at server startup, where no earlier checker exists yet.
pub(crate) async fn build_ip_reputation_checker(
    pool: &db::Pool,
) -> Result<Option<mamori::ip_reputation::IpReputationChecker>> {
    build_ip_reputation_checker_with_carried(pool, Default::default()).await
}

#[cfg(test)]
mod tests {
    use super::security_header_map;
    use sakka_content::config::HeadersConfig;

    #[test]
    fn invalid_configured_header_is_a_startup_error_naming_the_header() {
        let config = HeadersConfig {
            content_security_policy: Some("default-src 'self'\r\nX-Injected: secret".into()),
            ..Default::default()
        };
        let error = security_header_map(&config, "https://example.com")
            .expect_err("an invalid header must not be dropped silently");
        let message = error.to_string();
        assert!(message.contains("content-security-policy"), "{message}");
        assert!(message.contains("[headers]"), "{message}");
        assert!(!message.contains("X-Injected"), "{message}");
    }

    #[test]
    fn default_headers_and_hsts_are_unchanged() {
        let headers =
            security_header_map(&HeadersConfig::default(), "https://example.com").unwrap();
        assert_eq!(headers["x-frame-options"], "SAMEORIGIN");
        assert_eq!(headers["cross-origin-opener-policy"], "same-origin");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(
            headers["referrer-policy"],
            "strict-origin-when-cross-origin"
        );
        assert_eq!(
            headers["strict-transport-security"],
            "max-age=31536000; includeSubDomains"
        );
        assert_eq!(
            headers["content-security-policy"],
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'; frame-src 'self' https://www.youtube-nocookie.com; object-src 'none'; base-uri 'self'; frame-ancestors 'self'"
        );
        assert!(headers.contains_key("permissions-policy"));
    }
}
