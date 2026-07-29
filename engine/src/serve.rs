use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Result};
use axum::extract::Request;
use axum::http::{header, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::Router;
use rust_embed::Embed;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use std::collections::HashMap;

use zeroize::Zeroizing;

use crate::api;
use crate::api::packages::PackageCache;
use crate::builder;
use sakka_content::config::SiteConfig;
use sakka_db as db;
use sakka_media as media;
use sakka_media::MediaBackend;
use sakka_security::crawlers::{self, CrawlerFlags, CrawlerPolicy};
use sakka_security::login_backoff::LoginBackoff;
use sakka_security::rate_limit::{RateLimiter, TokenBucket};

#[derive(Embed)]
#[folder = "../web/dist/"]
struct CmsAssets;

/// Maximum number of simultaneously active LSP WebSocket connections.
/// Each connection spawns a tinymist child process, so this caps resource usage.
const MAX_LSP_CONNECTIONS: usize = 5;

/// Maximum concurrent media conversion tasks (image variants + video
/// thumbnails). Each is CPU-heavy in `spawn_blocking`, so capping
/// prevents exhausting tokio's blocking thread pool under upload bursts.
const MAX_CONVERSION_TASKS: usize = 4;

/// Maximum concurrent Typst preview compilations. Each runs in `spawn_blocking`
/// with a 30s budget; capping concurrency bounds total CPU so a burst of
/// previews can't starve the blocking pool.
const MAX_CONCURRENT_PREVIEWS: usize = 4;

/// Per-user preview budget: a burst of 60 compiles, refilled at 3/second. The
/// editor debounces previews to ~2.5/second, so legitimate editing never
/// throttles, while a script hammering the endpoint is capped per user.
const PREVIEW_BURST: u32 = 60;
const PREVIEW_REFILL_PER_SEC: f64 = 3.0;

// ── Rate limiting & backoff defaults ────────────────────────────────────────
// Per-route rate limits (general / write) are configured as tower_governor
// layers in `api::router`. Only the auth-tier limit is kept here, as a
// programmatic inner check on the API-token verify slow path.
const RATE_LIMIT_AUTH: (u32, u64)     = (10, 15 * 60);   // 10 req / 15 min
pub(crate) const BACKOFF_MAX_DELAY_SECS: u64 = 300;
const BACKOFF_EXPIRY_SECS: u64        = 1800;             // 30 min
const BACKOFF_MAX_ENTRIES: usize      = 10_000;
const COMMIT_QUEUE_WINDOW_MS: u64     = 300;
const IP_REP_DEFAULT_THRESHOLD: u8    = 80;
const IP_REP_CACHE_TTL_SECS: u64     = 3600;

/// Resolved OIDC / OAuth2 provider ready for use in request handlers.
/// Computed once at startup from `sakka.toml` and cached for the server lifetime.
#[derive(Clone)]
pub struct OidcProviderMeta {
    pub name:         String,
    pub display_name: String,
    pub client_id:    String,
    pub client_secret: Zeroizing<String>,
    pub auth_url:     String,
    pub token_url:    String,
    pub userinfo_url: String,
    pub scopes:       Vec<String>,
    /// OIDC issuer URL for id_token `iss` validation. Present when loaded
    /// via discovery; absent for manually-configured OAuth2 providers.
    pub issuer:       Option<String>,
}

/// State stored per in-flight OIDC authorization request.
pub struct OidcFlowState {
    pub provider_name: String,
    /// PKCE code verifier (random bytes, base64url-encoded, no padding).
    pub pkce_verifier: Zeroizing<String>,
    /// Absolute redirect_uri used in the authorization request.
    pub redirect_uri:  String,
    /// Random nonce sent in the auth request, verified in the id_token.
    pub nonce:         String,
}

/// Cached crawler policy + honeypot blocklist. Refreshed every 60 s by the
/// cleanup loop so public requests never hit the DB for these checks.
pub struct CrawlerCache {
    pub flags: CrawlerFlags,
    pub honeypot_ips: std::collections::HashSet<String>,
}

impl CrawlerCache {
    pub async fn load(pool: &db::Pool) -> Self {
        let policy_str = db::settings::crawler_policy(pool).await;
        let policy = CrawlerPolicy::from_str_lossy(&policy_str);
        let flags = if policy == CrawlerPolicy::Custom {
            let settings = db::settings::crawler_custom_flags(pool).await;
            CrawlerFlags::from_db_settings(&settings)
        } else {
            CrawlerFlags::from_policy(policy)
        };
        let honeypot_ips = db::honeypot::blocked_ip_set(pool)
            .await
            .unwrap_or_default();
        CrawlerCache { flags, honeypot_ips }
    }
}

/// In-memory session cache — avoids 2 DB queries per authenticated
/// request (session lookup + user lookup). Entries have a 5-minute TTL
/// and are explicitly invalidated on logout and role changes.
pub struct SessionCache {
    entries: tokio::sync::RwLock<std::collections::HashMap<String, CachedSession>>,
}

struct CachedSession {
    user: crate::api::auth::AuthUser,
    cached_at: std::time::Instant,
}

impl SessionCache {
    const TTL: std::time::Duration = std::time::Duration::from_secs(300);

    pub fn new() -> Self {
        Self { entries: tokio::sync::RwLock::new(std::collections::HashMap::new()) }
    }

    /// Look up a session by token hash. Returns `None` if missing or expired.
    pub async fn get(&self, token_hash: &str) -> Option<crate::api::auth::AuthUser> {
        let map = self.entries.read().await;
        let entry = map.get(token_hash)?;
        if entry.cached_at.elapsed() > Self::TTL {
            return None;
        }
        Some(entry.user.clone())
    }

    /// Cache a session after a successful DB lookup.
    pub async fn insert(&self, token_hash: String, user: crate::api::auth::AuthUser) {
        let mut map = self.entries.write().await;
        map.insert(token_hash, CachedSession { user, cached_at: std::time::Instant::now() });
    }

    /// Remove a specific session (called on logout).
    pub async fn invalidate(&self, token_hash: &str) {
        self.entries.write().await.remove(token_hash);
    }

    /// Remove all cached sessions for a user (called on role change).
    pub async fn invalidate_user(&self, user_id: i64) {
        self.entries.write().await.retain(|_, e| e.user.id != user_id);
    }

    /// Evict expired entries (called by the periodic cleanup loop).
    pub async fn sweep_expired(&self) {
        self.entries.write().await.retain(|_, e| e.cached_at.elapsed() <= Self::TTL);
    }
}

pub struct AppState {
    pub project_dir: PathBuf,
    pub output_dir: PathBuf,
    pub api_token_hash: Option<String>,
    /// Whether the server runs in local development mode (`[server] dev_mode`).
    /// Off in production. Gates dev-only relaxations such as the inflated rate-
    /// limit burst the e2e suite needs; the production limiter is unchanged.
    pub dev_mode: bool,
    /// Federation-style host for identity strings ("user@<instance_host>").
    /// Falls back to "localhost" at consumer sites when None.
    pub instance_host: Option<String>,
    /// HMAC secret for signing share tokens (per-post access links).
    /// Derived from `api_token_hash` when configured, otherwise
    /// auto-generated at startup (unique per process, lost on restart).
    pub share_secret: String,
    /// Whether the site is served over HTTPS (derived from `base_url`).
    /// Controls the `Secure` flag on session cookies.
    pub is_https: bool,
    pub media_backends: HashMap<String, Arc<dyn MediaBackend>>,
    pub default_backend: String,
    /// When BOTH are set (env `BAITAI_HUB_URL` + `BAITAI_SUBMIT_KEY`), baitai
    /// jobs are submitted to the standalone hub over HTTP instead of the in-tree
    /// queue, and caps are minted ABSOLUTE against `public_base_url`. Unset (the
    /// default) → the in-tree queue + relative caps (current behavior, unchanged).
    pub baitai_hub_url: Option<String>,
    pub baitai_submit_key: Option<String>,
    /// An `admin`-role hub key (env `BAITAI_ADMIN_KEY`). When set together with
    /// `baitai_hub_url`, Sakka's admin queue endpoints proxy the hub (list /
    /// retry / cancel / live events) instead of reading the in-tree queue. Held
    /// server-side only — the hub is never exposed to the browser.
    pub baitai_admin_key: Option<String>,
    /// Sakka's externally-reachable base URL (from `config.base_url`), used to
    /// mint absolute media-cap URLs when submitting to a remote hub.
    pub public_base_url: String,
    /// Inner CPU-exhaustion guard for the API-token verify path.
    /// Per-IP, 10 attempts / 15 min. Kept as a programmatic check (not a
    /// middleware layer) because the limit only applies inside the
    /// `auth_middleware` slow path, after the fast-path session cache has
    /// missed. Outer per-route rate limits are tower_governor layers
    /// configured in `api::router`.
    pub auth_rate_limiter: RateLimiter,
    /// Per-username exponential backoff for failed login attempts.
    /// Slows brute-force regardless of source IP (complements per-IP rate limiter).
    pub login_backoff: Arc<LoginBackoff>,
    pub package_cache: Arc<PackageCache>,
    pub pool: db::Pool,
    /// In-memory session cache — serves authenticated requests from memory
    /// instead of 2 DB queries per request. 5-minute TTL, invalidated on
    /// logout and role changes.
    pub session_cache: Arc<SessionCache>,
    /// Bounds the number of concurrent tinymist LSP child processes.
    pub lsp_semaphore: Arc<tokio::sync::Semaphore>,
    /// Bounds concurrent media conversion tasks (image variant generation
    /// + video thumbnail extraction) to avoid blocking pool exhaustion.
    pub conversion_semaphore: Arc<tokio::sync::Semaphore>,
    /// Bounds concurrent Typst preview compilations (the 30s timeout caps each
    /// one; this caps how many run at once so a burst can't exhaust the pool).
    pub preview_semaphore: Arc<tokio::sync::Semaphore>,
    /// Per-user token bucket for the preview compiler — one author may
    /// flurry-edit but cannot monopolise the shared compile budget.
    pub preview_rate_limiter: TokenBucket<i64>,
    /// Per-API-key rate limit for the baitai worker plane, keyed by the token id.
    /// Baitai limits by API key, blind to which user/space holds it (see
    /// `api::baitai_handler` for the tuning) — keeps baitai a standalone service,
    /// not a Sakka appendage.
    pub baitai_api_limiter: TokenBucket<i64>,
    /// Short-lived single-use tickets for LSP WebSocket auth.
    ///
    /// Storing the raw session token in the WebSocket URL is unsafe (it appears
    /// in proxy logs, browser history, Referer headers). Instead the CMS
    /// requests a ticket via POST /api/auth/lsp-ticket, which issues a 60-second
    /// single-use token. The LSP endpoint redeems it and then discards it.
    ///
    /// Map key: sha256(raw_ticket); value: LspTicket (expiry + the space the
    /// ticket authorizes — the WS handler scopes tinymist's root to it).
    pub lsp_tickets: Arc<tokio::sync::Mutex<std::collections::HashMap<String, crate::api::lsp::LspTicket>>>,
    /// WebAuthn relying-party instance (RP ID + origin derived from `base_url`).
    pub webauthn: Arc<webauthn_rs::prelude::Webauthn>,
    /// In-flight passkey registration ceremonies.
    /// Key = random state_id; value = (PasskeyRegistration, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub webauthn_reg_states:  Arc<tokio::sync::Mutex<std::collections::HashMap<String, (webauthn_rs::prelude::PasskeyRegistration, std::time::Instant)>>>,
    /// In-flight passkey authentication ceremonies.
    /// Key = random state_id; value = (DiscoverableAuthentication, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub webauthn_auth_states: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (webauthn_rs::prelude::DiscoverableAuthentication, std::time::Instant)>>>,
    /// Resolved OIDC provider metadata. Empty when no providers are configured.
    pub oidc_providers: Vec<OidcProviderMeta>,
    /// In-flight OIDC authorization state entries.
    /// Key = `state` parameter; value = (OidcFlowState, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub oidc_states: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (OidcFlowState, std::time::Instant)>>>,
    /// Short-lived exchange codes after OIDC callback.
    /// Key = 64-char code; value = (raw_session_token, user_id, creation Instant).
    /// Single-use: removed on first successful exchange. Evicted after 60 s.
    pub oidc_exchange_codes: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (Zeroizing<String>, i64, std::time::Instant)>>>,
    /// In-flight MFA verification states after a successful password login for TOTP-enrolled users.
    /// Key = random 48-char token; value = (user_id, creation Instant). TTL: 5 minutes.
    /// The frontend redeems this token alongside a TOTP code to obtain a full session.
    pub mfa_pending: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (i64, std::time::Instant)>>>,
    /// Pending TOTP secrets during the setup wizard (not yet confirmed by the user).
    /// Key = user_id; value = (base32_secret, creation Instant). TTL: 10 minutes.
    pub totp_pending: Arc<tokio::sync::Mutex<std::collections::HashMap<i64, (Zeroizing<String>, std::time::Instant)>>>,
    /// Short-lived single-use HTML preview pages for the theme editor.
    /// Key = sha256(raw_token); value = (html_string, creation Instant). TTL: 60 s.
    /// Same pattern as lsp_tickets — POST stores, GET serves and deletes.
    pub preview_store: Arc<tokio::sync::Mutex<std::collections::HashMap<String, (String, std::time::Instant)>>>,
    /// IP reputation checker (optional — only active when configured with API keys).
    /// Lock-wrapped so a settings change can swap the checker at runtime
    /// without a server restart. Consumers MUST clone the `Option<Arc<_>>`
    /// out and drop the read guard before doing anything else with it —
    /// never hold the lock across `is_allowed` or a provider query. Those
    /// are plain blocking calls (not `async fn` — `sakka-security` has no
    /// tokio dependency), so a caller on the async request path must also
    /// run them via `tokio::task::spawn_blocking`, same as any other
    /// blocking work, rather than calling them inline.
    pub ip_reputation: Arc<tokio::sync::RwLock<Option<Arc<sakka_security::ip_reputation::IpReputationChecker>>>>,
    /// Serializes the read -> build -> swap sequence in
    /// `settings_scoped.rs::rebuild_ip_reputation` so two concurrent
    /// settings writes that each trigger a hot-apply rebuild can't
    /// interleave. Without this, a checker built from an OLDER database
    /// read could finish its swap into `ip_reputation` AFTER a checker
    /// built from a NEWER read, permanently discarding whichever setting
    /// committed in between until some unrelated later rebuild happens to
    /// run. Held only for the rebuild's own read/build/swap — never across
    /// `apply_patch` or the HTTP handler itself.
    pub ip_reputation_rebuild: Arc<tokio::sync::Mutex<()>>,
    /// Set by every `rebuild_ip_reputation` caller before it tries to
    /// acquire `ip_reputation_rebuild`, and consumed (swapped back to
    /// `false`) by whichever task currently holds that mutex, once per loop
    /// pass, before it releases the mutex. See `rebuild_ip_reputation` for
    /// the full coalescing loop this drives. Closes a cancellation gap: a
    /// caller commits its DB write, then can have its own future dropped
    /// while still queued on the mutex (client disconnect, proxy timeout) —
    /// because the flag it set survives that drop, whichever task does hold
    /// the mutex loops once more and rebuilds from a database that already
    /// contains the cancelled caller's change, instead of that change
    /// waiting for some later, unrelated rebuild to happen to run. Also
    /// coalesces: several callers whose requests land while the mutex is
    /// busy collapse into exactly one extra rebuild, not one each.
    pub rebuild_requested: Arc<std::sync::atomic::AtomicBool>,
    /// Cached crawler flags — refreshed every 60 s by the cleanup loop.
    /// Avoids 2 DB queries per public request (crawler_policy + honeypot check).
    pub crawler_cache: Arc<tokio::sync::RwLock<CrawlerCache>>,
    /// Firewall database (allow/blocklist) — separate from the main content DB.
    pub firewall_pool: db::Pool,
    /// In-memory snapshot of firewall allow/blocklist rules, refreshed every
    /// 60 s. Eliminates 2-4 DB queries per API request for firewall checks.
    pub firewall_cache: Arc<tokio::sync::RwLock<sakka_db::firewall::FirewallSnapshot>>,
    /// Coalescing git commit queue — batches rapid commits within a 300ms
    /// window into a single git commit. Prevents 4 parallel API saves from
    /// serializing on the git lock (4 commits → 1 commit).
    pub commit_queue: sakka_git::CommitQueue,
    pub build_queue: Arc<crate::builder::BuildQueue>,
    /// Broadcasts baitai job-state changes to connected admin SSE clients
    /// (`GET /api/admin/baitai/events`). Handlers fire after a successful DB
    /// mutation; with no admin watching, sends are dropped (the queue reconciles
    /// on connect via the initial list fetch).
    pub baitai_events: tokio::sync::broadcast::Sender<baitai_types::BaitaiEvent>,
}

impl AppState {
    /// Get a backend by name, falling back to the default.
    pub fn backend(&self, name: &str) -> Option<&Arc<dyn MediaBackend>> {
        self.media_backends.get(name)
    }

    /// Get the default media backend.
    pub fn default_media_backend(&self) -> &Arc<dyn MediaBackend> {
        self.media_backends.get(&self.default_backend)
            .expect("default media backend must exist")
    }
}

/// Build an `AppState` with in-memory defaults for tests. Pass a migrated `pool`
/// (keep your own handle for seeding) and a temp `project_dir`, then override
/// only the fields a given test cares about via struct-update syntax:
///
/// ```ignore
/// let pool = sakka_db::init_in_memory().await.unwrap();
/// let state = Arc::new(AppState {
///     api_token_hash: Some(hash),   // this test enforces auth
///     ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
/// });
/// ```
///
/// This is the single place to update when `AppState` gains a field — every
/// test construction site inheriting via `..test_app_state(..)` picks it up
/// automatically, instead of the field having to be added to ~20 call sites.
#[cfg(test)]
pub(crate) async fn test_app_state(project_dir: &std::path::Path, pool: db::Pool) -> AppState {
    let media_backends = media::create_backends(
        &sakka_content::config::MediaConfig::default(),
        project_dir,
    )
    .expect("test media backends");
    let firewall_pool = db::firewall::init_in_memory().await.expect("test firewall db");
    let output_dir = project_dir.join("public");
    // Bind anything that needs `pool` before the literal moves it.
    let build_queue = builder::BuildQueue::new(project_dir.to_path_buf(), output_dir.clone(), pool.clone());
    let commit_queue = sakka_git::CommitQueue::spawn(project_dir.to_path_buf(), Duration::from_millis(10));
    let webauthn = {
        let origin = url::Url::parse("http://localhost:8080").expect("test origin");
        Arc::new(
            webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                .expect("webauthn builder")
                .rp_name("Sakka Test")
                .build()
                .expect("webauthn build"),
        )
    };

    AppState {
        project_dir: project_dir.to_path_buf(),
        output_dir,
        api_token_hash: None,
        dev_mode: false,
        instance_host: None,
        share_secret: "test-share-secret".to_string(),
        is_https: false,
        media_backends,
        default_backend: "local".to_string(),
        baitai_hub_url: None,
        baitai_submit_key: None,
        baitai_admin_key: None,
        public_base_url: "http://localhost".to_string(),
        auth_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
        login_backoff: Arc::new(LoginBackoff::new(
            Duration::from_secs(60),
            Duration::from_secs(1800),
            100,
        )),
        package_cache: Arc::new(PackageCache::new()),
        session_cache: Arc::new(SessionCache::new()),
        pool,
        lsp_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        preview_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        preview_rate_limiter: TokenBucket::new(64, 8.0),
        baitai_api_limiter: TokenBucket::new(
            crate::api::baitai_handler::BAITAI_API_BURST,
            crate::api::baitai_handler::BAITAI_API_REFILL_PER_SEC,
        ),
        lsp_tickets: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        webauthn,
        webauthn_reg_states: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        oidc_providers: Vec::new(),
        oidc_states: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        mfa_pending: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        totp_pending: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        preview_store: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        ip_reputation: Arc::new(tokio::sync::RwLock::new(None)),
        ip_reputation_rebuild: Arc::new(tokio::sync::Mutex::new(())),
        rebuild_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        crawler_cache: Arc::new(tokio::sync::RwLock::new(CrawlerCache {
            flags: CrawlerFlags::from_policy(CrawlerPolicy::Standard),
            honeypot_ips: Default::default(),
        })),
        firewall_pool,
        firewall_cache: Arc::new(tokio::sync::RwLock::new(
            db::firewall::FirewallSnapshot::empty(),
        )),
        commit_queue,
        build_queue,
        baitai_events: tokio::sync::broadcast::channel(256).0,
    }
}

/// Cache-Control for a `/static/` or `/media/` asset. Some assets have a stable
/// URL but mutable, rebuild-driven content, so they must revalidate — otherwise
/// the 1-year immutable cache pins stale content forever. This covers:
/// - Theme CSS (edited at the source + rebuilt).
/// - The generated config scripts `bg-config.js` / `deco-config.js` / `custom.js`,
///   regenerated whenever an admin changes a background, decoration, or custom
///   snippet; an immutable cache would otherwise hide those changes from every
///   returning visitor.
///
/// Hashed build assets (`/static/assets/…`), fonts, and media keep the immutable
/// fast path because their URL changes when their content does.
fn static_cache_control(path: &str) -> &'static str {
    let is_static = path.starts_with("/static/") && !path.starts_with("/static/assets/");
    let mutable_theme_css = is_static && path.ends_with(".css");
    let mutable_config_js = is_static
        && (path.ends_with("/bg-config.js")
            || path.ends_with("/deco-config.js")
            || path.ends_with("/custom.js"));
    if mutable_theme_css || mutable_config_js {
        "public, no-cache"
    } else {
        "public, max-age=31536000, immutable"
    }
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
fn apply_security_headers(res: &mut axum::response::Response, hdrs: &[(HeaderName, HeaderValue)]) {
    let handler_set_csp = res.headers().contains_key(header::CONTENT_SECURITY_POLICY);
    for (name, value) in hdrs {
        if handler_set_csp && name == header::CONTENT_SECURITY_POLICY {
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
        Ok(load_setting(pool, key).await?.map(|v| v == "true").unwrap_or(false))
    }
    async fn load_csv(pool: &db::Pool, key: &str) -> Result<Vec<String>> {
        Ok(load_setting(pool, key).await?
            .map(|v| v.split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect())
            .unwrap_or_default())
    }

    if !load_bool(pool, s::IP_REPUTATION_ENABLED).await? {
        return Ok(None);
    }

    Ok(Some(sakka_security::ip_reputation::IpReputationConfig {
        enabled: true,
        block_threshold: load_setting(pool, s::IP_REPUTATION_THRESHOLD).await?
            .and_then(|v| v.parse().ok()).unwrap_or(IP_REP_DEFAULT_THRESHOLD),
        cache_ttl_secs: IP_REP_CACHE_TTL_SECS,
        abuseipdb_key:    load_setting(pool, s::IP_REPUTATION_ABUSEIPDB_KEY).await?,
        crowdsec_url:     load_setting(pool, s::IP_REPUTATION_CROWDSEC_URL).await?,
        crowdsec_key:     load_setting(pool, s::IP_REPUTATION_CROWDSEC_KEY).await?,
        getipintel_email: load_setting(pool, s::IP_REPUTATION_GETIPINTEL_EMAIL).await?,
        // A malformed value reads as "unset", which lands on the
        // provider's documented free tier — the same conservative fallback
        // an empty field gets. Guessing a larger number from a typo is the
        // one outcome that could get this instance refused.
        abuseipdb_daily_quota: load_setting(pool, s::IP_REPUTATION_ABUSEIPDB_DAILY_QUOTA).await?
            .and_then(|v| v.parse().ok()),
        getipintel_minute_quota: load_setting(pool, s::IP_REPUTATION_GETIPINTEL_MINUTE_QUOTA).await?
            .and_then(|v| v.parse().ok()),
        skip_private: true,
        block_tor: load_bool(pool, s::IP_REPUTATION_BLOCK_TOR).await?,
        block_vpn: load_bool(pool, s::IP_REPUTATION_BLOCK_VPN).await?,
        geoip_path:              load_setting(pool, "geoip.mmdb_path").await?,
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
pub(crate) async fn build_ip_reputation_checker(pool: &db::Pool) -> Result<Option<sakka_security::ip_reputation::IpReputationChecker>> {
    build_ip_reputation_checker_with_carried(pool, Default::default()).await
}

pub fn run(project_dir: PathBuf, output_dir: PathBuf, port: u16, bind: &str, watch: bool) -> Result<()> {
    // Initialise structured logging. RUST_LOG controls verbosity (e.g.
    // RUST_LOG=info or RUST_LOG=sakka=debug,tower_http=warn).
    // Defaults to INFO when RUST_LOG is unset.
    tracing_subscriber::fmt()
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async move {
        let config = SiteConfig::load(&project_dir)?;

        // Install the media-subprocess confinement policy before anything can
        // spawn an encoder. run_with_timeout reads this process-wide value; in
        // 'enforced' mode on a kernel without landlock it will refuse render
        // jobs rather than run untrusted media tools unconfined.
        media::convert::confine::set_sandbox_mode(config.media.sandbox);

        // Fail-closed: a missing api_token_hash means the auth middleware
        // would inject __dev__ admin for unauthenticated requests. Refuse to
        // start unless the operator has explicitly opted in via
        // [server].dev_mode = true. This prevents a forgotten
        // `sakka token generate` from silently exposing admin on the network.
        if let Err(msg) = check_dev_mode_consent(
            config.api_token_hash.is_some(),
            config.server.dev_mode,
        ) {
            bail!("{msg}");
        }

        // Warn if base_url uses HTTP on a non-localhost host. Session tokens,
        // passkeys, and API tokens are sent over the wire — HTTP exposes them
        // to MITM interception. This doesn't block startup (development use),
        // but makes the risk visible.
        if let Ok(u) = url::Url::parse(&config.base_url) {
            let is_http = u.scheme() == "http";
            let is_local = u.host_str().is_none_or(|h| {
                h == "localhost" || h == "127.0.0.1" || h == "::1"
            });
            if is_http && !is_local {
                tracing::warn!(
                    "base_url '{}' uses HTTP — session tokens and passkeys are \
                     vulnerable to interception. Use HTTPS in production \
                     (reverse proxy with TLS recommended).",
                    config.base_url
                );
            }
        }

        // Install the trusted-proxy set for real-client-IP resolution. Behind a
        // reverse proxy the firewall and audit log must act on the client from
        // X-Forwarded-For (only when the peer is a trusted proxy), not the
        // proxy's own address.
        let trusted_proxies =
            crate::api::client_ip::TrustedProxies::from_strings(&config.trusted_proxies);
        if trusted_proxies.is_empty() {
            // A TLS-terminating proxy in front (the usual reason base_url is
            // https) means every request's peer is the proxy — so an empty
            // trusted_proxies list makes the IP firewall act on the proxy, not
            // the client: it blocks nobody, or (proxy on loopback) is bypassed.
            if config.base_url.starts_with("https://") {
                tracing::warn!(
                    "trusted_proxies is empty but base_url is HTTPS — if a reverse \
                     proxy terminates TLS, the IP firewall sees only the proxy and \
                     cannot block clients. Set trusted_proxies in sakka.toml to the \
                     proxy address(es)."
                );
            }
        } else {
            // A very broad trusted range (a whole /8, or 0.0.0.0/0) trusts far
            // more than the reverse proxy: any host inside it can then forge
            // X-Forwarded-For to spoof its client IP past the firewall / audit
            // log. Warn so the operator narrows it to the specific proxy address.
            for entry in &config.trusted_proxies {
                let e = entry.trim();
                let broad = matches!(e, "0.0.0.0/0" | "::/0")
                    || e.split_once('/')
                        .and_then(|(_, p)| p.parse::<u32>().ok())
                        .is_some_and(|prefix| if e.contains(':') { prefix < 16 } else { prefix < 8 });
                if broad {
                    tracing::warn!(
                        entry = %e,
                        "trusted_proxies contains a very broad range — any host inside it can \
                         forge X-Forwarded-For to spoof its client IP past the firewall. Trust \
                         only the specific reverse-proxy address(es)."
                    );
                }
            }
            tracing::info!(
                "trusted_proxies configured ({} entr{}); real client IP resolved \
                 from X-Forwarded-For for those peers.",
                config.trusted_proxies.len(),
                if config.trusted_proxies.len() == 1 { "y" } else { "ies" },
            );
        }
        crate::api::client_ip::set_trusted_proxies(trusted_proxies);

        let media_backends = media::create_backends(&config.media, &project_dir)?;
        let default_backend = config.media.default_backend_name().to_string();
        // Global ceiling (bytes) on the regenerable variant cache. 0 = unlimited.
        // Enforced by the hourly cleanup loop below (local backend only).
        let variant_cache_max_bytes = config.media.variant_cache_max_bytes;

        // Initialise SQLite index. Runs migrations on first start; no-op on subsequent starts.
        let pool = db::init(&project_dir).await?;

        // Seed mutable site settings into DB on first startup (idempotent).
        if let Err(e) = db::settings::seed_site_settings(
            &pool,
            &config.title,
            config.description.as_deref(),
            config.default_theme.as_deref(),
            config.locale.as_deref(),
            config.date_format.as_deref(),
            config.posts_per_page,
        ).await {
            tracing::warn!("Failed to seed site settings into DB (non-fatal): {}", e);
        }

        // Migrate contacts page from settings keys to pages table (idempotent).
        match db::pages::migrate_contacts_to_pages(&pool).await {
            Ok(true) => tracing::info!("Migrated contacts page to standalone pages system"),
            Ok(false) => {}
            Err(e) => tracing::warn!("Contacts migration failed (non-fatal): {e}"),
        }

        // Migrate space themes from spaces.theme column to theme_assignments (idempotent).
        match db::theme_assignments::migrate_space_themes(&pool).await {
            Ok(true) => tracing::info!("Migrated space themes to theme_assignments"),
            Ok(false) => {}
            Err(e) => tracing::warn!("Space theme migration failed (non-fatal): {e}"),
        }

        let content_dir = project_dir.join("content");

        // Ingest space/category TOML config into DB on first boot (idempotent).
        match db::spaces::ingest_from_filesystem(&pool, &content_dir).await {
            Ok((s, c)) if s > 0 || c > 0 => {
                tracing::info!("Ingested {s} spaces and {c} categories from TOML into DB");
            }
            Err(e) => tracing::warn!("Space/category TOML ingestion failed (non-fatal): {e}"),
            _ => {}
        }

        db::posts::sync_from_dir(&pool, &content_dir).await?;

        // Migrate themes/default/ → themes/vanilla-base/ if the old name exists.
        // The DB migration renames the slug but can't touch the filesystem.
        {
            let old_dir = project_dir.join("themes").join("default");
            let new_dir = project_dir.join("themes").join("vanilla-base");
            if old_dir.exists() && !new_dir.exists() {
                if let Err(e) = std::fs::rename(&old_dir, &new_dir) {
                    tracing::warn!("Failed to rename themes/default → vanilla-base: {}", e);
                } else {
                    tracing::info!("Renamed themes/default → themes/vanilla-base");
                }
            }
        }

        // Restore the built-in theme from the embedded scaffold on every startup.
        // The built-in theme is immutable — always matches the binary version.
        if let Err(e) = crate::commands::restore_default_theme(&project_dir) {
            tracing::warn!("Failed to restore built-in theme (non-fatal): {}", e);
        }

        // Likewise restore the built-in addon packages, so newly-shipped or
        // bug-fixed built-ins reach existing sites on upgrade. User-authored
        // addons are left untouched.
        if let Err(e) = crate::commands::restore_builtin_addons(&project_dir) {
            tracing::warn!("Failed to restore built-in addons (non-fatal): {}", e);
        }

        // Write sakka.typ stub so tinymist can resolve `#import "sakka.typ"`.
        // Uses the LSP-specific stub (no html.elem calls) so tinymist can
        // fully analyze function signatures for type checking and diagnostics.
        // The real implementation (with html.elem) is injected at compile time.
        let stub_path = project_dir.join("sakka.typ");
        if let Err(e) = std::fs::write(
            &stub_path,
            sakka_content::compiler::typst_compiler::SAKKA_HELPERS_LSP,
        ) {
            tracing::warn!("Failed to write sakka.typ stub (non-fatal): {}", e);
        }

        // Run initial build (uses DB overrides after seeding above).
        tracing::info!("Building site...");
        // Release builds precompress + minify the static output on startup so
        // production serves compressed assets; debug (dev) builds skip the cost
        // for fast iteration. Incremental rebuilds then keep the precompressed
        // variants fresh via the refresh in the injectors + custom-asset writers.
        match builder::build_async(
            project_dir.clone(), output_dir.clone(), !cfg!(debug_assertions), pool.clone(),
        ).await {
            Ok(report) => {
                for ex in &report.theme_exclusions {
                    tracing::warn!("Startup build: theme '{}' excluded ({})", ex.theme, ex.reason);
                }
            }
            Err(e) => tracing::error!("Build failed: {}", e),
        }

        // One-time migration: import legacy .manifest.json into the media table.
        // Idempotent — skips when the table already contains rows.
        let manifest_path = project_dir.join("media").join(".manifest.json");
        if let Err(e) = db::media::sync_from_manifest(&pool, &manifest_path).await {
            tracing::warn!("media manifest migration failed (non-fatal): {}", e);
        }

        // Pre-warm the dummy argon2id hash used for timing-safe login. This
        // triggers the LazyLock computation now rather than on the first
        // login request for a non-existent user.
        let _ = &*crate::api::auth::DUMMY_HASH;

        // Build the WebAuthn instance. RP ID and origin are derived from
        // `base_url` in sakka.toml — no extra config field required.
        //
        // base_url unset → fall back to localhost (development / CI).
        // base_url set but unusable (IP literal, unparseable, no host) → bail.
        // The W3C WebAuthn spec requires the RP ID to be an effective domain,
        // which excludes IP literals; silently falling back to "localhost"
        // would brick passkey enrolment for every non-loopback caller without
        // any startup signal to the operator.
        let webauthn = Arc::new({
            let maybe = url::Url::parse(&config.base_url).ok().and_then(|u| {
                let host = u.host_str()?.to_string();
                webauthn_rs::prelude::WebauthnBuilder::new(&host, &u)
                    .ok()?
                    .rp_name(&config.title)
                    .build()
                    .ok()
            });
            match maybe {
                Some(wa) => wa,
                None if config.base_url.is_empty() => {
                    tracing::info!(
                        "base_url is unset; passkey registration will use localhost \
                         as RP (development mode). Set base_url to a hostname for \
                         production deployments."
                    );
                    let origin = url::Url::parse(&format!("http://localhost:{port}")).unwrap();
                    let loopback = url::Url::parse(&format!("http://127.0.0.1:{port}")).unwrap();
                    // Dev mode: accept both localhost and 127.0.0.1, on any port
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .allow_any_port(true)
                        .append_allowed_origin(&loopback)
                        .rp_name(&config.title)
                        .build()
                        .unwrap()
                }
                None => {
                    bail!(
                        "base_url '{}' is not usable for WebAuthn. The RP ID must be \
                         a hostname per the W3C spec (IP literals like 192.168.x.y are \
                         rejected). Set base_url to a hostname — e.g. \
                         http://sakka.lan:4444 with `192.168.x.y sakka.lan` in /etc/hosts \
                         on each LAN client, or https://sakka.example.com behind a \
                         reverse proxy — and restart.",
                        config.base_url
                    );
                }
            }
        });

        // Resolve OIDC provider metadata at startup. For providers with
        // `issuer_url`, fetch the discovery document via ureq (sync HTTP,
        // wrapped in spawn_blocking). Providers that fail to resolve are
        // logged and skipped — the server starts normally regardless.
        let oidc_providers: Vec<OidcProviderMeta> = {
            let mut resolved = Vec::new();
            for p in &config.oidc {
                let client_secret = match &p.client_secret {
                    Some(s) => Zeroizing::new(s.clone()),
                    None => {
                        tracing::warn!(
                            "OIDC provider '{}': no client_secret configured, skipping",
                            p.name
                        );
                        continue;
                    }
                };
                let scopes = p.scopes.clone().unwrap_or_else(|| {
                    vec![
                        "openid".to_string(),
                        "profile".to_string(),
                        "email".to_string(),
                    ]
                });

                let meta = if let Some(ref issuer) = p.issuer_url {
                    let discovery_url = format!(
                        "{}/.well-known/openid-configuration",
                        issuer.trim_end_matches('/')
                    );
                    let result = tokio::task::spawn_blocking({
                        let url = discovery_url.clone();
                        move || {
                            ureq::get(&url)
                                .call()
                                .map_err(|e| e.to_string())
                                .and_then(|r| {
                                    r.into_body()
                                        .read_to_string()
                                        .map_err(|e| e.to_string())
                                })
                        }
                    })
                    .await;

                    match result {
                        Ok(Ok(body)) => {
                            match serde_json::from_str::<serde_json::Value>(&body) {
                                Ok(doc) => {
                                    let get =
                                        |key: &str| doc[key].as_str().map(str::to_string);
                                    match (
                                        get("authorization_endpoint"),
                                        get("token_endpoint"),
                                        get("userinfo_endpoint"),
                                    ) {
                                        (Some(a), Some(t), Some(u)) => {
                                            tracing::info!(
                                                "OIDC provider '{}' loaded via discovery",
                                                p.name
                                            );
                                            Some(OidcProviderMeta {
                                                name: p.name.clone(),
                                                display_name: p.display_name.clone(),
                                                client_id: p.client_id.clone(),
                                                client_secret,
                                                auth_url: a,
                                                token_url: t,
                                                userinfo_url: u,
                                                scopes,
                                                issuer: p.issuer_url.clone(),
                                            })
                                        }
                                        _ => {
                                            tracing::warn!(
                                                "OIDC provider '{}': discovery doc missing required endpoints",
                                                p.name
                                            );
                                            None
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "OIDC provider '{}': failed to parse discovery doc: {}",
                                        p.name,
                                        e
                                    );
                                    None
                                }
                            }
                        }
                        _ => {
                            tracing::warn!(
                                "OIDC provider '{}': discovery request failed",
                                p.name
                            );
                            None
                        }
                    }
                } else if let (Some(a), Some(t), Some(u)) = (
                    p.auth_url.clone(),
                    p.token_url.clone(),
                    p.userinfo_url.clone(),
                ) {
                    tracing::info!("OIDC provider '{}' loaded from config", p.name);
                    Some(OidcProviderMeta {
                        name: p.name.clone(),
                        display_name: p.display_name.clone(),
                        client_id: p.client_id.clone(),
                        client_secret,
                        auth_url: a,
                        token_url: t,
                        userinfo_url: u,
                        scopes,
                        issuer: None, // manual config — no issuer for id_token validation
                    })
                } else {
                    tracing::warn!(
                        "OIDC provider '{}': needs issuer_url or all of \
                         auth_url/token_url/userinfo_url, skipping",
                        p.name
                    );
                    None
                };

                if let Some(m) = meta {
                    resolved.push(m);
                }
            }
            resolved
        };

        // Initialize firewall database (separate from content DB)
        let firewall_pool = sakka_db::firewall::init(&project_dir).await?;

        // Share token secret: derive from api_token_hash if set, otherwise
        // generate a random 32-byte hex string. The random fallback is unique
        // per process — share links won't survive a server restart, but this
        // is far safer than a hardcoded default any attacker can look up.
        let share_secret = match &config.api_token_hash {
            Some(hash) => hash.clone(),
            None => {
                let secret = sakka_auth::generate_token();
                tracing::warn!(
                    "No api_token configured — share token secret is ephemeral. \
                     Share links will break on server restart. Configure an API \
                     token in sakka.toml for persistent share links."
                );
                secret
            }
        };

        let state = Arc::new(AppState {
            project_dir: project_dir.clone(),
            output_dir: output_dir.clone(),
            api_token_hash: config.api_token_hash,
            dev_mode: config.server.dev_mode,
            instance_host: config.instance_host.clone(),
            share_secret,
            is_https: config.base_url.starts_with("https://"),
            media_backends,
            default_backend,
            // Opt-in: when both are set, baitai jobs go to the standalone hub.
            baitai_hub_url: std::env::var("BAITAI_HUB_URL").ok().filter(|s| !s.is_empty()),
            baitai_submit_key: std::env::var("BAITAI_SUBMIT_KEY").ok().filter(|s| !s.is_empty()),
            baitai_admin_key: std::env::var("BAITAI_ADMIN_KEY").ok().filter(|s| !s.is_empty()),
            public_base_url: config.base_url.clone(),
            auth_rate_limiter: RateLimiter::new(RATE_LIMIT_AUTH.0, std::time::Duration::from_secs(RATE_LIMIT_AUTH.1)),
            login_backoff: Arc::new(LoginBackoff::new(
                std::time::Duration::from_secs(BACKOFF_MAX_DELAY_SECS),
                std::time::Duration::from_secs(BACKOFF_EXPIRY_SECS),
                BACKOFF_MAX_ENTRIES,
            )),
            package_cache: Arc::new(PackageCache::new()),
            pool: pool.clone(),
            session_cache: Arc::new(SessionCache::new()),
            lsp_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_LSP_CONNECTIONS)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_CONVERSION_TASKS)),
            preview_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_PREVIEWS)),
            preview_rate_limiter: TokenBucket::new(PREVIEW_BURST, PREVIEW_REFILL_PER_SEC),
            baitai_api_limiter: TokenBucket::new(
                crate::api::baitai_handler::BAITAI_API_BURST,
                crate::api::baitai_handler::BAITAI_API_REFILL_PER_SEC,
            ),
            lsp_tickets: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn,
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers,
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       Arc::new(tokio::sync::RwLock::new(None)), // Loaded from DB below
            ip_reputation_rebuild: Arc::new(tokio::sync::Mutex::new(())),
            rebuild_requested:   Arc::new(std::sync::atomic::AtomicBool::new(false)),
            firewall_pool: firewall_pool.clone(),
            crawler_cache: Arc::new(tokio::sync::RwLock::new(
                CrawlerCache { flags: CrawlerFlags::from_policy(CrawlerPolicy::Standard), honeypot_ips: Default::default() }
            )),
            firewall_cache: Arc::new(tokio::sync::RwLock::new(
                db::firewall::FirewallSnapshot::empty()
            )),
            commit_queue: sakka_git::CommitQueue::spawn(
                project_dir.clone(),
                std::time::Duration::from_millis(COMMIT_QUEUE_WINDOW_MS),
            ),
            build_queue: crate::builder::BuildQueue::new(
                project_dir.clone(),
                output_dir.clone(),
                pool.clone(),
            ),
            baitai_events: tokio::sync::broadcast::channel(256).0,
        });

        // When a standalone hub is configured for the admin queue, relay its live
        // job-state SSE into this instance's event channel so the admin UI shows
        // hub progress in real time (the browser never talks to the hub directly).
        #[cfg(feature = "serve")]
        if let (Some(hub_url), Some(admin_key)) =
            (state.baitai_hub_url.clone(), state.baitai_admin_key.clone())
        {
            crate::api::baitai_client::spawn_admin_event_relay(
                hub_url,
                admin_key,
                state.baitai_events.clone(),
            );
            tracing::info!("baitai: proxying admin queue to hub at {}", state.baitai_hub_url.as_deref().unwrap_or_default());
        }

        // Load initial crawler cache from DB
        {
            let cache = CrawlerCache::load(&pool).await;
            *state.crawler_cache.write().await = cache;
        }

        // Load initial firewall snapshot from DB
        {
            match db::firewall::FirewallSnapshot::load(&firewall_pool).await {
                Ok(snapshot) => *state.firewall_cache.write().await = snapshot,
                Err(e) => tracing::warn!("Failed to load firewall snapshot (non-fatal): {e}"),
            }
        }

        // Load IP reputation config from DB settings. The field is lock-wrapped
        // so a later settings change can swap the checker at runtime — this
        // startup population uses the same write path, not a special case. A
        // settings-read error here just leaves no checker installed (there is
        // no prior one to fall back to at startup) — unlike the
        // settings-triggered rebuild later, which keeps the outgoing checker
        // on the same kind of error instead of going dark.
        let ip_reputation_checker = match build_ip_reputation_checker(&pool).await {
            Ok(checker) => checker.map(Arc::new),
            Err(e) => {
                tracing::warn!("Failed to load IP reputation settings at startup (starting without it): {e}");
                None
            }
        };
        if ip_reputation_checker.is_some() {
            println!("IP reputation checking enabled");
        }
        *state.ip_reputation.write().await = ip_reputation_checker;

        // Set up file watcher
        if watch {
            let proj = project_dir.clone();
            let out = output_dir.clone();
            let watcher_pool = pool.clone();
            let handle = tokio::runtime::Handle::current();
            std::thread::spawn(move || {
                if let Err(e) = crate::watcher::watch_and_rebuild(&proj, &out, watcher_pool, handle) {
                    tracing::error!("File watcher error: {}", e);
                }
            });
        }

        // Scheduled post checker: every 60s, publish due scheduled posts
        {
            let proj = project_dir.clone();
            let out = output_dir.clone();
            let sched_pool = pool.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(60));
                interval.tick().await; // skip immediate first tick
                loop {
                    interval.tick().await;
                    let proj2 = proj.clone();
                    let count = tokio::task::spawn_blocking(move || crate::watcher::clear_due_publish_at(&proj2))
                        .await
                        .ok()
                        .flatten();
                    if let Some(count) = count {
                        sakka_git::try_commit_async(
                            proj.clone(),
                            format!("Publish {} scheduled post(s)", count),
                        ).await;
                        tracing::info!("Published {} scheduled post(s), rebuilding...", count);
                        match builder::build_async(proj.clone(), out.clone(), false, sched_pool.clone()).await {
                            Ok(report) => {
                                tracing::info!("Scheduled rebuild complete.");
                                for ex in &report.theme_exclusions {
                                    tracing::warn!("Scheduled rebuild: theme '{}' excluded ({})", ex.theme, ex.reason);
                                }
                                let content_dir = proj.join("content");
                                if let Err(e) = db::posts::sync_from_dir(&sched_pool, &content_dir).await {
                                    tracing::warn!("DB sync after scheduled rebuild failed: {}", e);
                                }
                            }
                            Err(e) => tracing::error!("Scheduled rebuild failed: {}", e),
                        }
                    }
                }
            });
        }

        // Hourly cleanup of expired/stale data.
        {
            let cleanup_pool = pool.clone();
            // Variant-cache eviction inputs. `media_backends` values are Arcs, so
            // this clone is cheap; the ceiling is a plain u64 (0 = unlimited).
            let variant_backends = state.media_backends.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(3600));
                interval.tick().await; // skip immediate first tick
                loop {
                    interval.tick().await;
                    if let Err(e) = db::sessions::delete_expired(&cleanup_pool).await {
                        tracing::warn!("Session cleanup error: {e}");
                    }
                    if let Err(e) = db::invitations::delete_expired(&cleanup_pool).await {
                        tracing::warn!("Invitation cleanup error: {e}");
                    }
                    if let Err(e) = db::api_tokens::delete_expired(&cleanup_pool).await {
                        tracing::warn!("API token cleanup error: {e}");
                    }
                    // Honeypot retention: drop entries not seen in 30 days.
                    if let Err(e) = db::honeypot::delete_older_than(&cleanup_pool, 30).await {
                        tracing::warn!("Honeypot cleanup error: {e}");
                    }
                    // Variant-cache retention: cap the regenerable .variants/
                    // outputs so they can't fill the disk unbounded. 0 = unlimited
                    // (skip). Only the local backend evicts; S3 backends no-op.
                    if variant_cache_max_bytes > 0 {
                        for (name, backend) in variant_backends.iter() {
                            match backend.enforce_variant_budget(variant_cache_max_bytes).await {
                                Ok(r) if r.evicted_files > 0 => tracing::info!(
                                    "Variant cache '{name}': evicted {} file(s) ({} bytes); \
                                     was {} bytes, ceiling {} bytes",
                                    r.evicted_files, r.evicted_bytes, r.total_before, variant_cache_max_bytes,
                                ),
                                Ok(_) => {}
                                Err(e) => tracing::warn!("Variant cache eviction error on '{name}': {e}"),
                            }
                        }
                    }
                }
            });
        }

        // Every 10 minutes: evict stale in-memory state entries.
        // - WebAuthn challenges: 5-minute TTL
        // - OIDC flow states: 5-minute TTL
        // - OIDC exchange codes: 60-second TTL
        // - MFA pending states: 5-minute TTL
        // - TOTP setup pending: 10-minute TTL
        // - Login backoff: 30-minute expiry
        {
            let reg_states     = state.webauthn_reg_states.clone();
            let auth_states    = state.webauthn_auth_states.clone();
            let oidc_states    = state.oidc_states.clone();
            let exchange_codes = state.oidc_exchange_codes.clone();
            let mfa_pending    = state.mfa_pending.clone();
            let totp_pending   = state.totp_pending.clone();
            let preview_store  = state.preview_store.clone();
            let session_cache  = state.session_cache.clone();
            let login_backoff  = state.login_backoff.clone();
            // Clone the lock handle, not its contents — the checker can be
            // swapped by a settings change between ticks, so it's re-read
            // fresh inside the loop rather than captured once here.
            let ip_reputation  = state.ip_reputation.clone();
            let cleanup_pool   = pool.clone();
            let cleanup_fw_pool = state.firewall_pool.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(600));
                interval.tick().await; // skip immediate first tick
                loop {
                    interval.tick().await;
                    let now = std::time::Instant::now();
                    let cutoff_5m  = now.checked_sub(Duration::from_secs(300)).unwrap_or(now);
                    let cutoff_10m = now.checked_sub(Duration::from_secs(600)).unwrap_or(now);
                    let cutoff_60s = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
                    reg_states.lock().await.retain(|_, (_, ts)| *ts > cutoff_5m);
                    auth_states.lock().await.retain(|_, (_, ts)| *ts > cutoff_5m);
                    oidc_states.lock().await.retain(|_, (_, ts)| *ts > cutoff_5m);
                    exchange_codes.lock().await.retain(|_, (_, _, ts)| *ts > cutoff_60s);
                    mfa_pending.lock().await.retain(|_, (_, ts)| *ts > cutoff_5m);
                    totp_pending.lock().await.retain(|_, (_, ts)| *ts > cutoff_10m);
                    preview_store.lock().await.retain(|_, (_, ts)| *ts > cutoff_60s);
                    session_cache.sweep_expired().await;
                    login_backoff.sweep_expired();
                    // Refresh block lists (each internally rate-limited). Re-read
                    // the checker on every tick — clone out, drop the guard,
                    // then use it — so a runtime swap takes effect immediately.
                    let checker = ip_reputation.read().await.clone();
                    if let Some(checker) = checker {
                        // `refresh_lists` is a plain blocking call (`sakka-security`
                        // has no tokio dependency) — most ticks are a fast no-op
                        // because each list rate-limits itself internally (Tor:
                        // hourly, VPN: every 6h), but when a window is open this
                        // is a real synchronous HTTP fetch. Run it on the blocking
                        // pool so it can't stall this task's tokio worker thread;
                        // `checker` is an `Arc`, so it moves into the closure
                        // outright. A panic just skips this tick — the lists keep
                        // whatever they already had, and the next tick tries again.
                        if let Err(e) = tokio::task::spawn_blocking(move || checker.refresh_lists()).await {
                            tracing::warn!("IP reputation list refresh task panicked: {e}");
                        }
                    }

                    // Retention cleanup: audit log (90 days), connection log (30 days)
                    // Runs every 10 minutes but only deletes old data — cheap no-op
                    // when nothing qualifies.
                    let _ = sakka_db::audit::delete_older_than(&cleanup_pool, 90).await;
                    let _ = sakka_db::firewall::delete_log_older_than(&cleanup_fw_pool, 30).await;
                }
            });

            // Refresh crawler cache: instant on PG (LISTEN/NOTIFY), 60s poll on SQLite
            {
                let cache = state.crawler_cache.clone();
                let cache_pool = pool.clone();
                #[cfg(feature = "postgres")]
                tokio::spawn(async move {
                    let channels = &[
                        db::notify::channels::SETTINGS,
                        db::notify::channels::HONEYPOT,
                    ];
                    match db::notify::subscribe(&cache_pool, channels).await {
                        Ok(mut listener) => loop {
                            match listener.recv().await {
                                Ok(_) => {
                                    let fresh = CrawlerCache::load(&cache_pool).await;
                                    *cache.write().await = fresh;
                                }
                                Err(e) => {
                                    tracing::warn!("Crawler cache LISTEN error: {e}, retrying in 5s");
                                    tokio::time::sleep(Duration::from_secs(5)).await;
                                }
                            }
                        },
                        Err(e) => {
                            tracing::error!("PG LISTEN failed for crawler cache, falling back to polling: {e}");
                            let mut interval = tokio::time::interval(Duration::from_secs(60));
                            interval.tick().await;
                            loop {
                                interval.tick().await;
                                let fresh = CrawlerCache::load(&cache_pool).await;
                                *cache.write().await = fresh;
                            }
                        }
                    }
                });
                #[cfg(feature = "sqlite")]
                tokio::spawn(async move {
                    let mut interval = tokio::time::interval(Duration::from_secs(60));
                    interval.tick().await;
                    loop {
                        interval.tick().await;
                        let fresh = CrawlerCache::load(&cache_pool).await;
                        *cache.write().await = fresh;
                    }
                });
            }

            // Refresh firewall cache: instant on PG (LISTEN/NOTIFY), 60s poll on SQLite
            {
                let fw_cache = state.firewall_cache.clone();
                let fw_pool = state.firewall_pool.clone();
                #[cfg(feature = "postgres")]
                tokio::spawn(async move {
                    let channels = &[db::notify::channels::FIREWALL];
                    match db::notify::subscribe(&fw_pool, channels).await {
                        Ok(mut listener) => loop {
                            match listener.recv().await {
                                Ok(_) => {
                                    match db::firewall::FirewallSnapshot::load(&fw_pool).await {
                                        Ok(fresh) => *fw_cache.write().await = fresh,
                                        Err(e) => tracing::warn!("Firewall cache refresh failed: {e}"),
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("Firewall cache LISTEN error: {e}, retrying in 5s");
                                    tokio::time::sleep(Duration::from_secs(5)).await;
                                }
                            }
                        },
                        Err(e) => {
                            tracing::error!("PG LISTEN failed for firewall cache, falling back to polling: {e}");
                            let mut interval = tokio::time::interval(Duration::from_secs(60));
                            interval.tick().await;
                            loop {
                                interval.tick().await;
                                match db::firewall::FirewallSnapshot::load(&fw_pool).await {
                                    Ok(fresh) => *fw_cache.write().await = fresh,
                                    Err(e) => tracing::warn!("Firewall cache refresh failed: {e}"),
                                }
                            }
                        }
                    }
                });
                #[cfg(feature = "sqlite")]
                tokio::spawn(async move {
                    let mut interval = tokio::time::interval(Duration::from_secs(60));
                    interval.tick().await;
                    loop {
                        interval.tick().await;
                        match db::firewall::FirewallSnapshot::load(&fw_pool).await {
                            Ok(fresh) => *fw_cache.write().await = fresh,
                            Err(e) => tracing::warn!("Firewall cache refresh failed: {e}"),
                        }
                    }
                });
            }

            // Flush pending block-occurrence deltas to the firewall DB every
            // 30s. Draining (not snapshotting) means each occurrence is
            // drained exactly once, as a per-(ip, reason) delta, regardless
            // of how many ticks its dashboard event survives afterward. A
            // drained entry whose write fails is re-queued (`BlockLog::
            // requeue`) instead of dropped, so a DB hiccup delays a flush
            // rather than losing it.
            // Clone the lock handle, not its contents — re-read fresh each
            // tick so a runtime checker swap (and its fresh block log) takes
            // effect immediately instead of only after this task is restarted.
            let flush_checker = state.ip_reputation.clone();
            let flush_pool = state.firewall_pool.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(30));
                interval.tick().await; // skip immediate first tick
                loop {
                    interval.tick().await;
                    let checker = flush_checker.read().await.clone();
                    if let Some(checker) = checker {
                        let mut failed = Vec::new();
                        for pending in checker.block_log.drain_pending() {
                            let result = sakka_db::firewall::log_block(
                                &flush_pool,
                                &pending.ip,
                                pending.reason.as_str(),
                                pending.score.map(|s| s as i64),
                                pending.provider,
                                pending.country.as_deref(),
                                pending.occurrences,
                            )
                            .await;
                            if result.is_err() {
                                failed.push(pending);
                            }
                        }
                        if !failed.is_empty() {
                            tracing::warn!(
                                "firewall flush: {} block-event write(s) failed, re-queued for next tick",
                                failed.len()
                            );
                            checker.block_log.requeue(failed);
                        }
                    }
                }
            });
        }

        let has_token = state.api_token_hash.is_some();
        let robots_state = state.clone();
        let media_state = state.clone();
        let crawler_cache = state.crawler_cache.clone();
        // The firewall + general rate limit wrap the whole app (see
        // `apply_global_limits` below), so keep a handle to the state after
        // `router()` consumes it.
        let global_limit_state = state.clone();
        let api_routes = api::router(state);

        // Serve static files, falling back to 404.html for missing paths
        let fallback = ServeDir::new(&output_dir)
            .precompressed_br()
            .precompressed_gzip()
            .not_found_service(ServeFile::new(output_dir.join("404.html")));

        // Serve media files directly from media/ directory
        let media_dir = project_dir.join("media");
        let _ = std::fs::create_dir_all(&media_dir);

        // CMS SPA: serve embedded web assets at /_kanri/

        let security_headers = Arc::new(sakka_security::security_headers::resolve_security_headers(
            &sakka_security::security_headers::HeadersConfig {
                content_security_policy: config.headers.content_security_policy.clone(),
                x_frame_options: config.headers.x_frame_options.clone(),
                cross_origin_opener_policy: config.headers.cross_origin_opener_policy.clone(),
                x_content_type_options: config.headers.x_content_type_options.clone(),
                referrer_policy: config.headers.referrer_policy.clone(),
                permissions_policy: config.headers.permissions_policy.clone(),
            },
            &config.base_url,
        ));
        // Dynamic robots.txt + honeypot trap routes (read crawler policy from DB)
        let crawler_routes = Router::new()
            .route("/robots.txt", axum::routing::get(serve_robots_txt))
            .route(crawlers::HONEYPOT_PATH, axum::routing::get(honeypot_trap))
            .with_state(robots_state);

        let app = Router::new()
            .nest("/api", api_routes)
            .merge(crawler_routes)
            .route("/media/{*path}", axum::routing::get(serve_media).with_state(media_state))
            .route("/_kanri", axum::routing::get(serve_cms))
            .route("/_kanri/", axum::routing::get(serve_cms))
            .route("/_kanri/{*path}", axum::routing::get(serve_cms))
            // Public invite landing page — served as SPA with URL rewrite
            .route("/invite/{token}", axum::routing::get(serve_cms))
            .fallback_service(fallback)
            .layer(
                CorsLayer::new()
                    .allow_origin({
                        let trimmed = config.base_url.trim_end_matches('/');
                        if trimmed.is_empty() {
                            // Dev mode: no base_url configured — allow the Vite dev server origin
                            AllowOrigin::list([
                                HeaderValue::from_str(&format!("http://{}:{}", bind, port))
                                    .unwrap_or_else(|_| HeaderValue::from_static("http://localhost")),
                                HeaderValue::from_static("http://localhost:5173"),
                            ])
                        } else {
                            AllowOrigin::exact(
                                HeaderValue::from_str(trimmed)
                                    .unwrap_or_else(|_| {
                                        HeaderValue::from_str(&format!("http://{}:{}", bind, port))
                                            .unwrap_or_else(|_| HeaderValue::from_static("http://localhost"))
                                    }),
                            )
                        }
                    })
                    .allow_methods(AllowMethods::list([
                        Method::GET,
                        Method::POST,
                        Method::PUT,
                        Method::DELETE,
                        Method::OPTIONS,
                    ]))
                    .allow_headers(AllowHeaders::list([
                        header::CONTENT_TYPE,
                        header::AUTHORIZATION,
                    ]))
                    .allow_credentials(true),
            )
            .layer(axum::middleware::from_fn(move |req: Request, next: Next| {
                let hdrs = security_headers.clone();
                let path = req.uri().path().to_owned();
                async move {
                    let mut res = next.run(req).await;
                    let is_preview = path.starts_with("/api/preview/");
                    apply_security_headers(&mut res, &hdrs);
                    // Cache control by path type:
                    // - Static assets + media: immutable, 1-year max-age (rebuilt on `sakka build`)
                    // - Reader HTML pages: short cache with revalidation (changes on rebuild)
                    // - API / CMS: no caching (handled by auth middleware)
                    // Only apply the default when the handler hasn't already set its own
                    // Cache-Control (e.g. serve_media sets private,no-store for private files).
                    if path.starts_with("/static/") || path.starts_with("/media/") {
                        if !res.headers().contains_key(header::CACHE_CONTROL) {
                            res.headers_mut().insert(
                                header::CACHE_CONTROL,
                                HeaderValue::from_static(static_cache_control(&path)),
                            );
                        }
                    } else if !path.starts_with("/api/") && !path.starts_with("/_kanri") && !is_preview {
                        if !res.headers().contains_key(header::CACHE_CONTROL) {
                            res.headers_mut().insert(
                                header::CACHE_CONTROL,
                                HeaderValue::from_static("public, max-age=3600, must-revalidate"),
                            );
                        }
                    }
                    res
                }
            }))
            .layer(axum::middleware::from_fn(move |connect_info: axum::extract::ConnectInfo<std::net::SocketAddr>, req: Request, next: Next| {
                let cache = crawler_cache.clone();
                async move {
                    // Read cached crawler flags (refreshed every 60s — zero DB queries)
                    let cc = cache.read().await;
                    let flags = cc.flags;

                    // Skip bot checks for API and CMS routes
                    let path = req.uri().path().to_owned();
                    let is_public = !path.starts_with("/api/") && !path.starts_with("/_kanri");

                    if is_public {
                        // Resolve the real client IP (XFF-aware, same as the
                        // firewall) so the honeypot blocklist matches on the
                        // genuine client, not the reverse proxy in front of it.
                        let ip = crate::api::client_ip::resolve(connect_info.0.ip(), req.headers()).to_string();

                        // 1. Check honeypot blocklist (cached in-memory HashSet)
                        if crawlers::honeypot_active(&flags) && cc.honeypot_ips.contains(&ip) {
                            tracing::debug!(ip = %ip, "blocked by honeypot");
                            drop(cc); // release read lock before async work
                            if crawlers::should_tarpit(&flags) {
                                return tarpit_response(&path).await;
                            }
                            return StatusCode::FORBIDDEN.into_response();
                        }

                        // 2. Check UA against known bot patterns
                        let ua = req.headers()
                            .get(header::USER_AGENT)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");

                        if crawlers::should_block(&flags, ua) {
                            tracing::debug!(ua, "blocked bot");
                            drop(cc);
                            if crawlers::should_tarpit(&flags) {
                                return tarpit_response(&path).await;
                            }
                            return StatusCode::FORBIDDEN.into_response();
                        }

                        // 3. JS challenge: serve a tiny page that sets a cookie via JS.
                        //    Blocks scrapers that don't execute JavaScript.
                        if crawlers::js_challenge_active(&flags) && !crawlers::js_challenge_exempt(&path) {
                            let has_cookie = req.headers()
                                .get(header::COOKIE)
                                .and_then(|v| v.to_str().ok())
                                .is_some_and(|c| c.contains(crawlers::JS_CHALLENGE_COOKIE));

                            if !has_cookie {
                                tracing::debug!(path = %path, "serving JS challenge");
                                drop(cc);
                                let html = crawlers::js_challenge_page(&path);
                                return (
                                    StatusCode::OK,
                                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                                    html,
                                ).into_response();
                            }
                        }
                    }

                    // Drop the read lock before calling downstream handlers
                    drop(cc);

                    let mut res = next.run(req).await;

                    // Add X-Robots-Tag header to public pages
                    if is_public
                        && let Some(tag) = crawlers::x_robots_tag(&flags)
                            && let Ok(val) = HeaderValue::from_str(tag) {
                                res.headers_mut().insert(
                                    HeaderName::from_static("x-robots-tag"),
                                    val,
                                );
                            }

                    res
                }
            }))
            .layer(CompressionLayer::new())
            .layer(TimeoutLayer::with_status_code(StatusCode::GATEWAY_TIMEOUT, Duration::from_secs(30)))
            .layer(TraceLayer::new_for_http());

        // Wrap the whole app (public reader + /media + /api) with the IP firewall
        // + reputation and the general per-IP rate limit, so a blocklisted or
        // geo-blocked IP is denied the public surface too, not only /api. These
        // sit outermost so a blocked IP is rejected before any other work.
        let app = api::apply_global_limits(app, global_limit_state);

        // When no api_token_hash is configured, the auth middleware injects a
        // synthetic `__dev__` admin user for unauthenticated requests
        // (see api/mod.rs auth_middleware). That fallback is fine on a
        // loopback bind, but exposing it on a public interface would silently
        // grant admin access to anyone on the network. Downgrade to 127.0.0.1
        // and shout about it; the operator can fix it by running
        // `sakka token generate`.
        let (effective_bind, downgraded) = downgrade_bind_for_dev(bind, has_token);
        if !has_token {
            tracing::warn!("DEV MODE: no api_token_hash configured in sakka.toml.");
            tracing::warn!("DEV MODE: unauthenticated requests are treated as __dev__ admin.");
            tracing::warn!("DEV MODE: run `sakka token generate` before exposing this instance.");
        }
        if downgraded {
            tracing::warn!(
                "Refusing to bind '{}' without an api_token_hash — listening on \
                 127.0.0.1:{} only. Generate a token to enable the requested bind.",
                bind, port
            );
        }
        let addr = format!("{}:{}", effective_bind, port);
        tracing::info!("Serving at http://{}:{}/", effective_bind, port);
        tracing::info!("CMS at http://{}:{}/_kanri/", effective_bind, port);
        tracing::info!("API at http://{}:{}/api/", effective_bind, port);
        if !has_token {
            tracing::warn!("No API token configured. All write endpoints are open.");
            tracing::warn!("Run `sakka token generate` to secure your instance.");
        }
        if watch {
            tracing::info!("Watching for changes...");
        }

        // Apply Landlock sandbox — restrict filesystem and network access
        // to only what the server needs. Gracefully degrades on older kernels.
        #[cfg(target_os = "linux")]
        if let Err(e) = crate::sandbox::apply(&project_dir, port) {
            tracing::warn!("Landlock sandbox setup failed: {e} — continuing without sandbox");
        }

        let listener = tokio::net::TcpListener::bind(&addr).await?;
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown_signal())
        .await?;

        Ok(())
    })
}

/// Wait for a shutdown signal (Ctrl+C or SIGTERM on Unix).
/// Once received, axum drains in-flight requests before stopping.
async fn shutdown_signal() {
    use tokio::signal;

    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }

    tracing::info!("Shutdown signal received, draining in-flight requests...");
}

/// Dynamic robots.txt — generated from the `crawler.policy` DB setting.
async fn serve_robots_txt(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    let flags = resolve_crawler_flags(&state.pool).await;

    let base_url = SiteConfig::load(&state.project_dir)
        .map(|c| c.base_url)
        .unwrap_or_default();
    let base_url = base_url.trim_end_matches('/');

    let body = crawlers::generate_robots_txt(&flags, base_url);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
}

/// Resolve crawler flags from DB, handling preset vs custom policies.
async fn resolve_crawler_flags(pool: &db::Pool) -> CrawlerFlags {
    let policy_str = db::settings::crawler_policy(pool).await;
    let policy = CrawlerPolicy::from_str_lossy(&policy_str);
    if policy == CrawlerPolicy::Custom {
        let settings = db::settings::crawler_custom_flags(pool).await;
        CrawlerFlags::from_db_settings(&settings)
    } else {
        CrawlerFlags::from_policy(policy)
    }
}

/// Serve media files with content negotiation for optimized image variants.
///
/// When the browser sends `Accept: image/jxl`, serve the JPEG XL variant if
/// it exists.  Fall back to WebP if `Accept: image/webp`, then to the original.
/// Non-image files are served directly.  All image responses include
/// `Vary: Accept` so caches store each variant separately.
///
/// Cache-Control invariant: private files that pass the auth gate receive
/// `Cache-Control: private, no-store` so CDNs and reverse proxies cannot
/// cache the bytes and serve them to subsequent anonymous requesters.
/// Public-file responses carry no Cache-Control header here — the outer
/// middleware applies its `public, max-age=31536000, immutable` default.
async fn serve_media(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Path(path): axum::extract::Path<String>,
    req: Request,
) -> impl IntoResponse {
    use tokio::fs;

    let media_dir = state.project_dir.join("media");

    // Sanitize: reject path traversal
    if path.contains("..") || path.contains('\0') {
        return StatusCode::BAD_REQUEST.into_response();
    }

    // Direct access to the variants subdirectory is never needed by clients —
    // content negotiation serves variants via the canonical path. Blocking
    // direct .variants/ access closes a gate bypass: variant files have no
    // media row, so without this check the privacy gate would fall through.
    if path.split('/').any(|component| component == ".variants") {
        return StatusCode::NOT_FOUND.into_response();
    }

    let file_path = media_dir.join(&path);

    // Resolve symlinks and verify the result stays inside media_dir.
    // canonicalize() fails if the file doesn't exist — only check when it does.
    if let (Ok(canonical), Ok(canonical_media)) = (file_path.canonicalize(), media_dir.canonicalize()) {
        if !canonical.starts_with(&canonical_media) {
            return StatusCode::BAD_REQUEST.into_response();
        }
    }

    // Privacy gate: resolve variant paths back to their canonical original,
    // look up the media row, and block unauthorized access to private files.
    // Runs before any file I/O so no content leaks on a gate hit.
    // is_private_response is set when the gate passes for a private file so
    // that the response carries Cache-Control: private, no-store.
    let mut is_private_response = false;
    let candidates = media::canonical_filename_for_variant(&path);
    for candidate in &candidates {
        if let Ok(Some(row)) = sakka_db::media::find(&state.pool, candidate).await {
            if row.is_private {
                let auth_user = crate::api::posts::try_extract_auth(&state, req.headers()).await;
                if !can_view_private_media(&state, auth_user.as_ref(), candidate, &row).await {
                    // 404, not 403 — no existence oracle.
                    return StatusCode::NOT_FOUND.into_response();
                }
                is_private_response = true;
            }
            break; // found the canonical row; gate passed
        }
    }

    // Parse Accept header for content negotiation
    let accept = req.headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    // Content negotiation: serve the best format the browser accepts.
    // Priority: AVIF > WebP > JXL > original (AVIF has best compression
    // with broadest modern browser support; JXL has none).
    if media::convert::is_image_convertible(&path) {
        let variants = media::convert::image_variant_paths(&path);

        let candidates: &[(&str, &str, &str)] = &[
            ("image/avif", &variants.avif, "image/avif"),
            ("image/webp", &variants.webp, "image/webp"),
            ("image/jxl",  &variants.jxl,  "image/jxl"),
        ];

        for (accept_mime, variant_path, content_type) in candidates {
            if accept.contains(accept_mime) {
                let full_path = media_dir.join(variant_path);
                if let Ok(data) = fs::read(&full_path).await {
                    let mut res = data.into_response();
                    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
                    res.headers_mut().insert(header::VARY, HeaderValue::from_static("Accept"));
                    if is_private_response {
                        res.headers_mut().insert(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static("private, no-store"),
                        );
                    }
                    return res;
                }
            }
        }
    }

    // Serve original file
    match fs::read(&file_path).await {
        Ok(data) => {
            let content_type = mime_guess::from_path(&file_path)
                .first_or_octet_stream()
                .to_string();
            let ct = HeaderValue::from_str(&content_type)
                .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
            let mut res = (StatusCode::OK, data).into_response();
            res.headers_mut().insert(header::CONTENT_TYPE, ct);
            if media::convert::is_image_convertible(&path) {
                res.headers_mut().insert(header::VARY, HeaderValue::from_static("Accept"));
            }
            if is_private_response {
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, no-store"),
                );
            }
            res
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Check whether `auth_user` can fetch a private media file.
///
/// Decision table:
/// - File scoped to a private space → reader/author/editor/space-admin suffices.
/// - File scoped to a public space (manually marked private) → author/editor/space-admin only.
/// - Unscoped file → uploader only.
pub(crate) async fn can_view_private_media(
    state:     &AppState,
    auth_user: Option<&crate::api::auth::AuthUser>,
    filename:  &str,
    row:       &sakka_db::media::MediaRow,
) -> bool {
    let Some(space_slug) = media::scoped_prefix(filename) else {
        // Unscoped: only the original uploader may fetch.
        return matches!(
            (auth_user, row.uploaded_by),
            (Some(u), Some(uid)) if u.id == uid,
        );
    };
    let space = match sakka_db::spaces::get(&state.pool, space_slug).await.ok().flatten() {
        Some(s) => s,
        None    => return false,
    };
    let Some(u) = auth_user else { return false; };

    if space.visibility == "private" {
        sakka_db::permissions::has_any_role_in_space(&state.pool, u.id, space_slug)
            .await.unwrap_or(false)
    } else {
        sakka_db::permissions::has_write_role_in_space(&state.pool, u.id, space_slug)
            .await.unwrap_or(false)
    }
}

/// Honeypot trap: any client hitting this is a confirmed bot.
/// Humans never see this link (it's invisible via CSS).
/// Only records + blocks when honeypot is active.
/// Otherwise returns an innocuous JSON response (the path looks
/// like a real well-known endpoint, so it won't raise suspicion).
async fn honeypot_trap(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
    req: Request,
) -> impl IntoResponse {
    let flags = resolve_crawler_flags(&state.pool).await;

    if !crawlers::honeypot_active(&flags) {
        // Innocuous response — don't reveal this is a trap
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"user_agent":["prefetch"]}"#.to_string(),
        ).into_response();
    }

    // Record the resolved client IP (XFF-aware), not the proxy peer, so the
    // auto-block later matches the real client in the honeypot check.
    let ip = crate::api::client_ip::resolve(addr.ip(), req.headers()).to_string();
    let ua = req.headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    tracing::warn!(ip = %ip, ua = %ua, "honeypot trap triggered — IP auto-blocked");

    // Record in DB (persistent across restarts)
    let _ = db::honeypot::record_hit(&state.pool, &ip, &ua).await;

    // Audit log
    let detail = format!("honeypot: ip={ip} ua={ua}");
    let _ = db::audit::log(
        &state.pool, None,
        "crawler.honeypot_hit",
        None, None, Some(&detail), None,
    ).await;

    StatusCode::FORBIDDEN.into_response()
}

/// Tarpit: delay then serve garbage HTML with links to more fake pages.
/// Ties up the bot's connection for several seconds, then feeds it an
/// infinite-maze page full of nonsense text and links to more nonsense.
async fn tarpit_response(path: &str) -> axum::response::Response {
    // Hold the connection open for 5–15 seconds (varies by path to
    // prevent bots from learning a fixed timeout pattern)
    let seed: u64 = path.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
    let delay_secs = 5 + (seed % 11); // 5–15 seconds
    tokio::time::sleep(Duration::from_secs(delay_secs)).await;

    let html = crawlers::tarpit_chunk(path);

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    ).into_response()
}

async fn serve_cms(uri: Uri) -> impl IntoResponse {
    let raw = uri.path()
        .strip_prefix("/_kanri")
        .or_else(|| uri.path().strip_prefix("/invite"))
        .unwrap_or(uri.path());
    let path = raw.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    // Hashed assets (assets/*) can be cached forever; index.html must not be cached
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    match CmsAssets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime.as_ref()),
                    (header::CACHE_CONTROL, cache),
                ],
                content.data,
            )
                .into_response()
        }
        None => {
            // SPA fallback: serve index.html for client-side routing
            match CmsAssets::get("index.html") {
                Some(content) => (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, "text/html"),
                        (header::CACHE_CONTROL, "no-cache"),
                    ],
                    content.data,
                )
                    .into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
    }
}

/// Returns true when `bind` resolves to a loopback address (127.0.0.1, ::1,
/// 127.x.y.z, or the literal "localhost"). Used to decide whether the
/// no-token __dev__ admin fallback is safe to expose at the bind address.
fn is_loopback_bind(bind: &str) -> bool {
    if bind == "localhost" {
        return true;
    }
    bind.parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Bail message shown when neither api_token_hash nor [server].dev_mode is set.
/// Public so the unit test can match against it.
const DEV_MODE_CONSENT_BAIL: &str =
    "sakka.toml is missing api_token_hash AND [server].dev_mode is not enabled.\n\n\
     An API token is required to start the server. Choose one:\n\
     \n\
     1. Production: run `sakka token generate` to configure an API token, \
     then copy the hash into sakka.toml under api_token_hash = \"…\"\n\
     \n\
     2. Development: add to sakka.toml to opt into the __dev__ admin \
     fallback (loopback-only, see warnings on startup):\n\
     \n\
         [server]\n\
         dev_mode = true\n";

/// Fail-closed gate: refuse to start when no token is configured AND the
/// operator has not explicitly opted into dev mode. This prevents a fresh
/// deploy that forgot to run `sakka token generate` from silently falling
/// back to `__dev__` admin and exposing it (loopback or otherwise).
fn check_dev_mode_consent(has_token: bool, dev_mode: bool) -> Result<(), &'static str> {
    if !has_token && !dev_mode {
        Err(DEV_MODE_CONSENT_BAIL)
    } else {
        Ok(())
    }
}

/// Decide the effective bind address for the server.
///
/// When `has_token` is false, the auth middleware injects an `__dev__` admin
/// user for unauthenticated requests. That behaviour must not reach the
/// network, so a non-loopback `bind` is downgraded to `127.0.0.1` and the
/// caller is expected to log a warning. Returns `(effective_bind, downgraded)`
/// so the caller can decide whether to emit a warning.
fn downgrade_bind_for_dev(bind: &str, has_token: bool) -> (String, bool) {
    if has_token || is_loopback_bind(bind) {
        return (bind.to_string(), false);
    }
    ("127.0.0.1".to_string(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site_default_headers() -> Vec<(HeaderName, HeaderValue)> {
        // A stand-in for the resolved site headers: the weaker, script-allowing CSP.
        vec![(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'self'; script-src 'self'"),
        )]
    }

    #[test]
    fn security_headers_preserve_a_handler_set_csp() {
        // A preview handler set the strict CSP; the site-default layer must NOT
        // clobber it. This is the regression guard for the bug where the preview
        // CSP was only preserved for `/api/preview/` and the card-preview routes
        // (`/api/themes/.../card-preview`) were silently downgraded in production.
        let mut res = axum::response::Response::new(axum::body::Body::empty());
        res.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; style-src 'self' 'unsafe-inline'"),
        );
        apply_security_headers(&mut res, &site_default_headers());
        assert_eq!(
            res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "default-src 'none'; style-src 'self' 'unsafe-inline'",
            "a handler-set CSP must survive the security-headers layer",
        );
    }

    #[test]
    fn security_headers_apply_site_default_when_handler_set_none() {
        // The common case: a handler that sets no CSP gets the site default.
        let mut res = axum::response::Response::new(axum::body::Body::empty());
        apply_security_headers(&mut res, &site_default_headers());
        assert_eq!(
            res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "default-src 'self'; script-src 'self'",
        );
    }

    #[test]
    fn theme_css_revalidates_but_hashed_assets_stay_immutable() {
        // Theme CSS has a stable URL but mutable content — it must revalidate, or
        // the immutable cache pins a stale stylesheet (the "theme edits don't
        // appear on the rendered site" trap).
        assert_eq!(static_cache_control("/static/style.css"), "public, no-cache");
        assert_eq!(static_cache_control("/static/contact-icons.css"), "public, no-cache");
        assert_eq!(
            static_cache_control("/static/themes/terminal/style.css"),
            "public, no-cache",
        );
        // Generated config scripts are regenerated from the DB on every admin
        // change — they have stable URLs but mutable content, so they must
        // revalidate or a background/decoration/custom-JS change never reaches a
        // returning visitor (the bug that made saved backgrounds fail to render).
        assert_eq!(static_cache_control("/static/bg-config.js"), "public, no-cache");
        assert_eq!(static_cache_control("/static/deco-config.js"), "public, no-cache");
        assert_eq!(static_cache_control("/static/custom.js"), "public, no-cache");
        // Static theme JS that only changes on engine upgrade keeps immutable.
        assert_eq!(
            static_cache_control("/static/backgrounds.js"),
            "public, max-age=31536000, immutable",
        );
        // Hashed build assets + fonts + media keep the immutable fast path.
        assert_eq!(
            static_cache_control("/static/assets/index-abc123.css"),
            "public, max-age=31536000, immutable",
        );
        assert_eq!(
            static_cache_control("/static/fonts/inter-variable.woff2"),
            "public, max-age=31536000, immutable",
        );
        assert_eq!(
            static_cache_control("/media/photo.jpg"),
            "public, max-age=31536000, immutable",
        );
    }

    #[test]
    fn loopback_bind_recognised() {
        assert!(is_loopback_bind("127.0.0.1"));
        assert!(is_loopback_bind("127.0.0.5"));
        assert!(is_loopback_bind("::1"));
        assert!(is_loopback_bind("localhost"));
    }

    #[test]
    fn non_loopback_bind_recognised() {
        assert!(!is_loopback_bind("0.0.0.0"));
        assert!(!is_loopback_bind("::"));
        assert!(!is_loopback_bind("192.168.1.10"));
        assert!(!is_loopback_bind("10.0.0.1"));
        assert!(!is_loopback_bind("example.com"));
    }

    #[test]
    fn token_present_skips_downgrade() {
        // With a token configured, the operator owns the exposure — leave bind alone.
        assert_eq!(
            downgrade_bind_for_dev("0.0.0.0", true),
            ("0.0.0.0".to_string(), false),
        );
        assert_eq!(
            downgrade_bind_for_dev("192.168.1.10", true),
            ("192.168.1.10".to_string(), false),
        );
    }

    #[test]
    fn loopback_bind_skips_downgrade_when_no_token() {
        // Loopback + no token is still "dev mode" but isn't a network exposure.
        assert_eq!(
            downgrade_bind_for_dev("127.0.0.1", false),
            ("127.0.0.1".to_string(), false),
        );
        assert_eq!(
            downgrade_bind_for_dev("localhost", false),
            ("localhost".to_string(), false),
        );
        assert_eq!(
            downgrade_bind_for_dev("::1", false),
            ("::1".to_string(), false),
        );
    }

    #[test]
    fn dev_mode_consent_blocks_when_no_token_and_no_dev_mode() {
        // Fail-closed: a fresh deploy that forgot `sakka token generate` and
        // never opted into dev mode must not be allowed to start.
        let err = check_dev_mode_consent(false, false)
            .expect_err("must refuse to start");
        assert!(err.contains("api_token_hash"));
        assert!(err.contains("dev_mode"));
        assert!(err.contains("sakka token generate"));
    }

    #[test]
    fn dev_mode_consent_passes_with_token() {
        // Token configured → no dev fallback needed; any dev_mode value is fine.
        assert!(check_dev_mode_consent(true, false).is_ok());
        assert!(check_dev_mode_consent(true, true).is_ok());
    }

    #[test]
    fn dev_mode_consent_passes_with_explicit_dev_mode() {
        // Operator opted in → __dev__ fallback allowed; bind guard still
        // downgrades any non-loopback bind to 127.0.0.1.
        assert!(check_dev_mode_consent(false, true).is_ok());
    }

    #[test]
    fn non_loopback_bind_without_token_is_downgraded() {
        // Regression: the silent __dev__ admin fallback must never bind a
        // public interface. Operators who forget `sakka token generate` get
        // a localhost bind + WARN, not an open admin API on the LAN/WAN.
        assert_eq!(
            downgrade_bind_for_dev("0.0.0.0", false),
            ("127.0.0.1".to_string(), true),
        );
        assert_eq!(
            downgrade_bind_for_dev("::", false),
            ("127.0.0.1".to_string(), true),
        );
        assert_eq!(
            downgrade_bind_for_dev("192.168.1.10", false),
            ("127.0.0.1".to_string(), true),
        );
        assert_eq!(
            downgrade_bind_for_dev("10.0.0.1", false),
            ("127.0.0.1".to_string(), true),
        );
    }
}

#[cfg(test)]
mod serve_media_gate_tests {
    use super::*;
    use axum::response::IntoResponse;
    use axum::http::StatusCode;
    use tempfile::TempDir;

    fn anon_request() -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .uri("/")
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn public_media_serves_to_anon() {
        let tmp = TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let media_dir = tmp.path().join("media");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("public.png"), b"png-bytes").unwrap();
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "public.png".into(),
            content_type: "image/png".into(),
            size:         9,
            sha256:       "deadbeef".into(),
            uploaded_at:  1000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        }).await.unwrap();

        let res = serve_media(
            axum::extract::State(state),
            axum::extract::Path("public.png".to_string()),
            anon_request(),
        ).await.into_response();
        assert_eq!(res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn private_media_404s_for_anon() {
        let tmp = TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let space_row = sakka_db::spaces::SpaceRow {
            slug:             "secret".into(),
            name:             "Secret".into(),
            description:      None,
            theme:            None,
            space_type:       "wiki".into(),
            layout:           None,
            cover:            None,
            cover_remix_id:   None,
            visibility:       "private".into(),
            default_visibility: None,
            default_license:  None,
            sort_order:       0,
            backend_name:     None,
            git_remote:       None,
            sections_json:    None,
            cover_video:      None,
            card_label:       None,
            accent_color:     None,
            card_source:      None,
            card_animation:   None,
        };
        sakka_db::spaces::insert(&state.pool, &space_row).await.unwrap();

        let media_dir = tmp.path().join("media").join("secret");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("hidden.png"), b"png-bytes").unwrap();
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "secret/hidden.png".into(),
            content_type: "image/png".into(),
            size:         10,
            sha256:       "deadbeef".into(),
            uploaded_at:  1000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   true,
            probe_json:   None,
        }).await.unwrap();

        let res = serve_media(
            axum::extract::State(state),
            axum::extract::Path("secret/hidden.png".to_string()),
            anon_request(),
        ).await.into_response();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn private_variant_direct_access_404s_for_anon() {
        let tmp = TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let space_row = sakka_db::spaces::SpaceRow {
            slug:             "secret".into(),
            name:             "Secret".into(),
            description:      None,
            theme:            None,
            space_type:       "wiki".into(),
            layout:           None,
            cover:            None,
            cover_remix_id:   None,
            visibility:       "private".into(),
            default_visibility: None,
            default_license:  None,
            sort_order:       0,
            backend_name:     None,
            git_remote:       None,
            sections_json:    None,
            cover_video:      None,
            card_label:       None,
            accent_color:     None,
            card_source:      None,
            card_animation:   None,
        };
        sakka_db::spaces::insert(&state.pool, &space_row).await.unwrap();

        // Original is_private file in a private space.
        let media_dir = tmp.path().join("media").join("secret");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("hidden.png"), b"png-bytes").unwrap();
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "secret/hidden.png".into(),
            content_type: "image/png".into(),
            size:         9,
            sha256:       "deadbeef".into(),
            uploaded_at:  1000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   true,
            probe_json:   None,
        }).await.unwrap();

        // Variant file written to disk (simulating the convert pipeline output).
        let variants_dir = media_dir.join(".variants");
        std::fs::create_dir_all(&variants_dir).unwrap();
        std::fs::write(variants_dir.join("hidden.png.webp"), b"webp-bytes").unwrap();

        // Anonymous direct request for the variant must 404 — closes the bypass.
        let res = serve_media(
            axum::extract::State(state),
            axum::extract::Path("secret/.variants/hidden.png.webp".to_string()),
            anon_request(),
        ).await.into_response();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    /// A private `.webp`/`.avif` ORIGINAL (not a derived variant) carries its own
    /// `is_private` media row. Before the fix the serve gate resolved the request
    /// to `.png`/`.jpg` candidates only, missed the real `.webp` row, and served
    /// the private bytes to anyone. The gate must look up the literal path too.
    #[tokio::test]
    async fn private_webp_original_404s_for_anon() {
        let tmp = TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let space_row = sakka_db::spaces::SpaceRow {
            slug:             "secret".into(),
            name:             "Secret".into(),
            description:      None,
            theme:            None,
            space_type:       "wiki".into(),
            layout:           None,
            cover:            None,
            cover_remix_id:   None,
            visibility:       "private".into(),
            default_visibility: None,
            default_license:  None,
            sort_order:       0,
            backend_name:     None,
            git_remote:       None,
            sections_json:    None,
            cover_video:      None,
            card_label:       None,
            accent_color:     None,
            card_source:      None,
            card_animation:   None,
        };
        sakka_db::spaces::insert(&state.pool, &space_row).await.unwrap();

        // A `.webp` uploaded as an ORIGINAL (its own row), not a derived variant.
        let media_dir = tmp.path().join("media").join("secret");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("hidden.webp"), b"webp-bytes").unwrap();
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "secret/hidden.webp".into(),
            content_type: "image/webp".into(),
            size:         10,
            sha256:       "deadbeef".into(),
            uploaded_at:  1000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   true,
            probe_json:   None,
        }).await.unwrap();

        // Anonymous request for the private original must 404, not serve bytes.
        let res = serve_media(
            axum::extract::State(state),
            axum::extract::Path("secret/hidden.webp".to_string()),
            anon_request(),
        ).await.into_response();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    /// Build a GET request carrying a `sakka_session` cookie for `user_id`.
    ///
    /// Creates a real DB session so `try_extract_auth` resolves the user.
    async fn authed_request(state: &Arc<AppState>, user_id: i64) -> axum::http::Request<axum::body::Body> {
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, user_id, 604_800)
            .await
            .expect("create session");
        axum::http::Request::builder()
            .uri("/")
            .header("cookie", format!("sakka_session={token}"))
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn private_media_response_has_no_store_cache_control() {
        let tmp = TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;

        // Space with visibility=private so has_any_role_in_space suffices.
        let space_row = sakka_db::spaces::SpaceRow {
            slug:               "vault".into(),
            name:               "Vault".into(),
            description:        None,
            theme:              None,
            space_type:         "wiki".into(),
            layout:             None,
            cover:              None,
            cover_remix_id:     None,
            visibility:         "private".into(),
            default_visibility: None,
            default_license:    None,
            sort_order:         0,
            backend_name:       None,
            git_remote:         None,
            sections_json:      None,
            cover_video:        None,
            card_label:         None,
            accent_color:       None,
            card_source:        None,
            card_animation:     None,
        };
        sakka_db::spaces::insert(&state.pool, &space_row).await.unwrap();

        let hash = sakka_auth::hash_password("pw").expect("hash");
        let user_id = sakka_db::users::create(&state.pool, "alice", &hash, sakka_db::users::Role::User)
            .await.unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "vault", "author").await.unwrap();

        // File on disk + private media row.
        let media_dir = tmp.path().join("media").join("vault");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("secret.bin"), b"bytes").unwrap();
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "vault/secret.bin".into(),
            content_type: "application/octet-stream".into(),
            size:         5,
            sha256:       "deadbeef".into(),
            uploaded_at:  1000,
            uploaded_by:  Some(user_id),
            backend:      "local".into(),
            is_private:   true,
            probe_json:   None,
        }).await.unwrap();

        let req = authed_request(&state, user_id).await;
        let res = serve_media(
            axum::extract::State(state),
            axum::extract::Path("vault/secret.bin".to_string()),
            req,
        ).await.into_response();

        assert_eq!(res.status(), StatusCode::OK);
        let cc = res.headers()
            .get(axum::http::header::CACHE_CONTROL)
            .expect("Cache-Control must be present for a private-file response")
            .to_str().unwrap();
        assert!(
            cc.contains("private") && cc.contains("no-store"),
            "expected 'private, no-store' for private-file response; got {cc:?}",
        );
    }

    #[tokio::test]
    async fn public_media_response_has_no_cache_control_header() {
        // Public files must NOT receive Cache-Control inside serve_media so that
        // the outer middleware can apply its public, immutable default.
        let tmp = TempDir::new().unwrap();
        let state = crate::api::posts::tests::make_state(tmp.path()).await;
        let media_dir = tmp.path().join("media");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("public.bin"), b"bytes").unwrap();
        sakka_db::media::upsert(&state.pool, &sakka_db::media::MediaRow {
            filename:     "public.bin".into(),
            content_type: "application/octet-stream".into(),
            size:         5,
            sha256:       "deadbeef".into(),
            uploaded_at:  1000,
            uploaded_by:  None,
            backend:      "local".into(),
            is_private:   false,
            probe_json:   None,
        }).await.unwrap();

        let res = serve_media(
            axum::extract::State(state),
            axum::extract::Path("public.bin".to_string()),
            anon_request(),
        ).await.into_response();

        assert_eq!(res.status(), StatusCode::OK);
        assert!(
            res.headers().get(axum::http::header::CACHE_CONTROL).is_none(),
            "serve_media must not set Cache-Control on public-file responses; \
             the outer middleware applies its immutable default. got {:?}",
            res.headers().get(axum::http::header::CACHE_CONTROL),
        );
    }
}

