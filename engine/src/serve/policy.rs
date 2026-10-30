//! HTTP cache/header policy and reputation configuration.

use crate::serve::*;

/// The compiled admin document previews inert original files through local blobs.
/// Script and frame sources remain independent of those image/media permissions.
pub(super) fn apply_cms_headers(res: &mut axum::response::Response) {
    let html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"));
    if html {
        res.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; media-src 'self' blob:; font-src 'self'; frame-src 'self' https://www.youtube-nocookie.com; object-src 'none'; base-uri 'self'; frame-ancestors 'self'"
        ));
    }
}

const PARSER_WORKER_CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; worker-src 'none'; object-src 'none'; base-uri 'none'";

/// Only the embedded parser worker can compile WebAssembly. The admin document
/// and other assets retain their existing script policy and JavaScript eval ban.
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

/// Apply the resolved site security headers to `res`, but never overwrite a
/// `Content-Security-Policy` the handler already set. The preview surfaces — the
/// token preview (`/api/preview/*`) and the card / card-style / home-spaces
/// previews — inline untrusted CSS+HTML into a self-contained page and ship their
/// own strict `default-src 'none'` CSP; the site-wide default would weaken it to
/// `script-src 'self'`. Keying on "did the handler set a CSP?" rather than a URL
/// prefix means every CSP-setting route is honored — the prior `/api/preview/`
/// prefix check silently downgraded the card-preview endpoints, whose paths
/// (`/api/themes/.../card-preview`, `.../preview`) don't start with that prefix.
pub(super) fn apply_security_headers(
    res: &mut axum::response::Response,
    hdrs: &[(HeaderName, HeaderValue)],
) {
    let handler_set_csp = res.headers().contains_key(header::CONTENT_SECURITY_POLICY);
    for (name, value) in hdrs {
        if handler_set_csp && name == header::CONTENT_SECURITY_POLICY {
            continue;
        }
        if name.as_str() == "referrer-policy"
            && res
                .headers()
                .get(name)
                .is_some_and(|value| value == "no-referrer")
        {
            continue;
        }
        res.headers_mut().insert(name.clone(), value.clone());
    }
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
) -> Result<Option<sakka_security::ip_reputation::IpReputationConfig>> {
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

    Ok(Some(sakka_security::ip_reputation::IpReputationConfig {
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
/// decision (`sakka-security` has no tokio dependency) — when the Tor or
/// VPN flag just turned on with nothing carried over in `carried`, it
/// performs a synchronous, blocking fetch of that list. This function is
/// the async caller, so it runs the construction on `spawn_blocking` rather
/// than on whichever tokio worker thread is running this future: `config`
/// and `carried` are both owned here, so they move into the closure outright.
pub(crate) async fn build_ip_reputation_checker_with_carried(
    pool: &db::Pool,
    carried: sakka_security::ip_reputation::CarriedState,
) -> Result<Option<sakka_security::ip_reputation::IpReputationChecker>> {
    let config = match build_ip_reputation_config(pool).await? {
        Some(config) => config,
        None => return Ok(None),
    };
    tokio::task::spawn_blocking(move || {
        sakka_security::ip_reputation::IpReputationChecker::new_with_carried(&config, carried)
    })
    .await
    .map_err(|e| anyhow::anyhow!("IP reputation checker build task panicked or was cancelled: {e}"))
}

/// Build the IP-reputation checker with nothing carried over from a prior
/// instance. Used at server startup, where no earlier checker exists yet.
pub(crate) async fn build_ip_reputation_checker(
    pool: &db::Pool,
) -> Result<Option<sakka_security::ip_reputation::IpReputationChecker>> {
    build_ip_reputation_checker_with_carried(pool, Default::default()).await
}
