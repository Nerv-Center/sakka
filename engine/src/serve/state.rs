//! Server state and shared caches; request behavior lives in handlers.

use crate::serve::*;

#[cfg(test)]
mod revocation_tests;
#[cfg(test)]
mod session_expiry_tests;

mod session_cache;
pub use session_cache::SessionCache;
mod session_mutation;

/// Ends when `stopping` turns true, which it does when the server shuts down
/// ([`AppState::stopping`]).
pub(crate) async fn stopped(mut stopping: tokio::sync::watch::Receiver<bool>) {
    if stopping.wait_for(|stop| *stop).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Resolved OIDC / OAuth2 provider ready for use in request handlers.
/// Computed once at startup from `sakka.toml` and cached for the server lifetime.
#[derive(Clone)]
pub struct OidcProviderMeta {
    pub name: String,
    pub display_name: String,
    pub client_id: String,
    pub client_secret: Zeroizing<String>,
    pub auth_url: String,
    pub token_url: String,
    pub userinfo_url: String,
    pub scopes: Vec<String>,
    /// OIDC issuer URL for id_token `iss` validation. Present when loaded
    /// via discovery; absent for manually-configured OAuth2 providers.
    pub issuer: Option<String>,
}

/// State stored per in-flight OIDC authorization request.
pub struct OidcFlowState {
    pub provider_name: String,
    pub access_revision: i64,
    /// Resolved client IP used to bound pending login flows per source.
    pub source_ip: Option<String>,
    /// PKCE code verifier (random bytes, base64url-encoded, no padding).
    pub pkce_verifier: Zeroizing<String>,
    /// Absolute redirect_uri used in the authorization request.
    pub redirect_uri: String,
    /// Random nonce sent in the auth request, verified in the id_token.
    pub nonce: String,
    /// Random value binding this flow (and the exchange code derived
    /// from it) to the browser that started it. Verified at callback and exchange
    /// against its own per-flow HttpOnly cookie so a completion code planted in
    /// another browser cannot be redeemed there (login-CSRF / session swap).
    pub browser_bind: String,
}

/// Pending discoverable passkey login, with source data used only for admission.
/// The finish step validates the credential and state ID without requiring the
/// browser to keep the same network address throughout the ceremony.
pub struct PasskeyAuthState {
    pub auth_state: webauthn_rs::prelude::DiscoverableAuthentication,
    pub access_revision: i64,
    pub created_at: std::time::Instant,
    pub source_ip: Option<String>,
}

/// Pending passkey enrollment with the account that started the ceremony.
pub struct PasskeyRegState {
    pub reg_state: webauthn_rs::prelude::PasskeyRegistration,
    pub created_at: std::time::Instant,
    pub user_id: i64,
}

/// Cached crawler policy + honeypot blocklist, so public requests never hit
/// the DB for these checks. Every admin path that saves a crawler setting
/// reloads it (`AppState::reload_crawler_cache`); the cleanup loop also
/// refreshes it every 60 s.
pub struct CrawlerCache {
    pub flags: CrawlerFlags,
    pub honeypot_ips: std::collections::HashSet<String>,
}

impl CrawlerCache {
    /// The settings `load` reads: the policy, and the rules the custom
    /// policy takes from the database.
    pub const SETTINGS: &'static [&'static str] = &[
        db::settings::CRAWLER_POLICY,
        db::settings::CRAWLER_SEO_INDEX,
        db::settings::CRAWLER_AI_ROBOTS,
        db::settings::CRAWLER_AI_403,
        db::settings::CRAWLER_AI_XROBOTS,
        db::settings::CRAWLER_HONEYPOT,
        db::settings::CRAWLER_TARPIT,
    ];

    /// Reads the policy and the honeypot blocklist from the database.
    pub async fn load(pool: &db::Pool) -> anyhow::Result<Self> {
        let policy_str = db::settings::build::crawler_policy(pool).await?;
        let policy = CrawlerPolicy::from_str_lossy(&policy_str);
        let flags = if policy == CrawlerPolicy::Custom {
            let settings = db::settings::build::crawler_custom_flags(pool).await?;
            CrawlerFlags::from_db_settings(&settings)
        } else {
            CrawlerFlags::from_policy(policy)
        };
        let honeypot_ips = db::honeypot::blocked_ip_set(pool).await?;
        Ok(CrawlerCache {
            flags,
            honeypot_ips,
        })
    }

    /// Reloads `cache` from the database. When the database cannot be read,
    /// keeps the cache as it is and logs the error: falling back to the
    /// standard policy with an empty blocklist would lift Lockdown and the
    /// honeypot bans until the next good read.
    pub async fn refresh(cache: &tokio::sync::RwLock<CrawlerCache>, pool: &db::Pool) {
        match CrawlerCache::load(pool).await {
            Ok(fresh) => *cache.write().await = fresh,
            Err(error) => {
                tracing::warn!(
                    "Crawler cache refresh failed, keeping the current policy: {error:#}"
                );
            }
        }
    }
}

/// Pending first-factor proof bound to the credential verified at issuance.
/// A password reset invalidates this proof even after redemption has started,
/// and the TOTP step rechecks that `first` still exists.
pub struct MfaChallenge {
    pub user_id: i64,
    pub access_revision: i64,
    pub credential_hash: Zeroizing<String>,
    pub first: sakka_db::admission::FirstFactor,
    pub created_at: std::time::Instant,
}

pub struct AppState {
    /// Reverse-proxy trust owned by this server, never shared through a global.
    pub trusted_proxies: Arc<crate::api::client_ip::TrustedProxies>,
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
    /// Backends serving from this project's media folder, from the same
    /// configuration as `media_backends`.
    pub local_media_backends: std::collections::HashSet<String>,
    pub default_backend: String,
    /// The media backend definitions this process loaded at startup. The
    /// media config API reports a saved definition that differs as waiting
    /// for a restart.
    pub startup_media_backends: crate::api::media_config::MediaBackendDefinitions,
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
    /// The one hub read that the open Logs requests share.
    pub(crate) hub_log_jobs: Arc<crate::api::baitai_client::log_jobs::LogJobs>,
    /// Sakka's externally-reachable base URL (from `config.base_url`), used to
    /// mint absolute media-cap URLs when submitting to a remote hub.
    pub public_base_url: String,
    /// SHA-256 digest of the instance API token, once a request has presented
    /// it. Later requests with that token skip the Argon2 check.
    pub instance_token_digest: std::sync::OnceLock<String>,
    /// Per-username exponential backoff for failed login attempts.
    /// Slows brute-force regardless of source IP (complements per-IP rate limiter).
    pub login_backoff: Arc<LoginBackoff>,
    pub package_cache: Arc<PackageCache>,
    pub pool: db::Pool,
    /// In-memory session cache — avoids a user lookup after checking the
    /// shared session table. 5-minute TTL, invalidated on local revocation.
    pub session_cache: Arc<SessionCache>,
    /// Bounds the number of concurrent tinymist LSP child processes.
    pub lsp_semaphore: Arc<tokio::sync::Semaphore>,
    /// Bounds concurrent media conversion tasks (image variant generation
    /// + video thumbnail extraction) to avoid blocking pool exhaustion.
    pub conversion_semaphore: Arc<tokio::sync::Semaphore>,
    /// Bounds worker uploads, whose whole bodies are read into memory.
    pub upload_semaphore: Arc<tokio::sync::Semaphore>,
    /// Bounds the media uploads of people, held from the first byte of the
    /// body to the end of the request.
    pub(crate) upload_slots: Arc<UploadSlots>,
    /// True once the server shuts down. The shutdown waits for open requests,
    /// so event streams and uploads that are still sending end with it
    /// ([`stopped`]), and work on stored files gets a last time limit. A slow
    /// download goes on until the shutdown drops it.
    pub(crate) stopping: tokio::sync::watch::Sender<bool>,
    /// The files being renamed. No post that names one is queued for publication.
    pub(crate) media_renames: Arc<crate::media_renames::MediaRenames>,
    /// Retained by investigation response buffers until their bytes are released.
    pub investigation_semaphore: Arc<tokio::sync::Semaphore>,
    /// Shared by all page renders, including the optional page for a post.
    pub(crate) preview_slots: Arc<PreviewSlots>,
    /// Per-user request rate across page and article previews.
    pub preview_rate_limiter: TokenBucket<i64>,
    /// Compiler pool the article preview admits compiles through. The server
    /// holds the process-wide pool here, so previews and builds share one
    /// budget; each test state gets a pool of its own.
    pub(crate) compiler: crate::compiler_process::supervisor::CompilerService,
    /// Worker pool that decides whether an uploaded SVG is static. The server
    /// holds the process-wide pool here; each test state gets a pool of its own.
    pub(crate) svg_validator: crate::compiler_process::supervisor::CompilerService,
    /// Worker pool that cleans uploaded raster images. The server holds the
    /// process-wide pool here; each test state gets a pool of its own.
    pub(crate) raster_uploads: crate::compiler_process::supervisor::CompilerService,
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
    pub lsp_tickets:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, crate::api::lsp::LspTicket>>>,
    /// WebAuthn relying-party instance (RP ID + origin derived from `base_url`).
    pub webauthn: Arc<webauthn_rs::prelude::Webauthn>,
    /// In-flight passkey registration ceremonies.
    /// Key = random state_id; value = ceremony, creation time, and account ID.
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub webauthn_reg_states:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, PasskeyRegState>>>,
    /// In-flight passkey authentication ceremonies.
    /// Key = random state_id; value = ceremony, creation time, and source IP.
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub webauthn_auth_states:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, PasskeyAuthState>>>,
    /// Resolved OIDC provider metadata. Empty when no providers are configured.
    pub oidc_providers: Vec<OidcProviderMeta>,
    /// In-flight OIDC authorization state entries.
    /// Key = `state` parameter; value = (OidcFlowState, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub oidc_states: Arc<
        tokio::sync::Mutex<std::collections::HashMap<String, (OidcFlowState, std::time::Instant)>>,
    >,
    /// Short-lived exchange codes after OIDC callback, keyed by the 64-char
    /// code. Each holds the identity the provider vouched for; the exchange
    /// admits the session. Single-use: removed on first successful exchange
    /// by the bound browser. Evicted after 60 s.
    pub oidc_exchange_codes:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, crate::api::oidc::OidcExchange>>>,
    /// In-flight MFA verification states after a successful password login for TOTP-enrolled users.
    /// Key = random token; value = credential-bound first-factor proof. TTL: 5 minutes.
    /// The frontend redeems this token alongside a TOTP code to obtain a full session.
    pub mfa_pending: Arc<tokio::sync::Mutex<std::collections::HashMap<String, MfaChallenge>>>,
    /// Pending TOTP secrets during the setup wizard (not yet confirmed by the user).
    /// Key = user_id; value = (base32_secret, creation Instant). TTL: 10 minutes.
    pub totp_pending: Arc<
        tokio::sync::Mutex<std::collections::HashMap<i64, (Zeroizing<String>, std::time::Instant)>>,
    >,
    /// Short-lived HTML previews, keyed by sha256(raw_token), with a 60 s TTL.
    /// Entries remain readable until expiry and carry their script policy.
    pub preview_store: Arc<
        tokio::sync::Mutex<
            std::collections::HashMap<String, crate::api::preview_handler::PreviewEntry>,
        >,
    >,
    /// IP reputation checker (optional — only active when configured with API keys).
    /// Lock-wrapped so a settings change can swap the checker at runtime
    /// without a server restart. Consumers MUST clone the `Option<Arc<_>>`
    /// out and drop the read guard before doing anything else with it —
    /// never hold the lock across `is_allowed` or a provider query. Those
    /// are plain blocking calls (not `async fn` — `mamori` has no
    /// tokio dependency), so a caller on the async request path must also
    /// run them via `tokio::task::spawn_blocking`, same as any other
    /// blocking work, rather than calling them inline.
    pub ip_reputation:
        Arc<tokio::sync::RwLock<Option<Arc<mamori::ip_reputation::IpReputationChecker>>>>,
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
    /// Cached crawler flags — reloaded when a crawler setting is saved and
    /// every 60 s by the cleanup loop. Avoids 2 DB queries per public
    /// request (crawler_policy + honeypot check).
    pub crawler_cache: Arc<tokio::sync::RwLock<CrawlerCache>>,
    /// Bound sleeping tarpit responses globally; saturation returns a cheap 403.
    pub crawler_tarpit_slots: Arc<tokio::sync::Semaphore>,
    pub collection_observer: Arc<mamori::crawlers::observation::CollectionObserver>,
    pub crawler_identity: mamori::crawlers::identity::IdentityStore,
    /// The restart-required settings as this process loaded them at
    /// startup. The settings API reports a stored value that differs as
    /// waiting for a restart.
    pub startup_settings: crate::api::settings_scoped::RestartSettings,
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
    /// The S3 storages that content security policies name.
    pub media_sources: crate::serve::media_sources::MediaSources,
}

impl AppState {
    /// Reloads `crawler_cache` from the database, so a saved crawler setting
    /// applies to the next request instead of after the next 60 s refresh.
    /// Every path that saves one of `CrawlerCache::SETTINGS` calls this. A
    /// failed read keeps the current cache (`CrawlerCache::refresh`).
    pub async fn reload_crawler_cache(&self) {
        CrawlerCache::refresh(&self.crawler_cache, &self.pool).await;
    }

    /// The firewall rules this server decides with, for the network boundary
    /// and for credential admission.
    pub fn firewall_gate(&self) -> sakka_db::firewall::Gate<'_> {
        sakka_db::firewall::Gate::new(&self.firewall_pool, &self.firewall_cache)
    }

    /// Get a backend by name, falling back to the default.
    pub fn backend(&self, name: &str) -> Option<&Arc<dyn MediaBackend>> {
        self.media_backends.get(name)
    }

    /// Get the default media backend.
    pub fn default_media_backend(&self) -> &Arc<dyn MediaBackend> {
        self.media_backends
            .get(&self.default_backend)
            .expect("default media backend must exist")
    }
}

/// Build an `AppState` with in-memory defaults for tests. Pass a migrated `pool`
/// (keep your own handle for seeding) and a temp `project_dir`, then override
/// only the fields a given test cares about via struct-update syntax:
///
/// ```ignore
/// let pool = sakka_db::test_support::pool().await;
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
    let firewall_pool = sakka_db::test_support::firewall_pool().await;
    test_app_state_over(project_dir, pool, firewall_pool)
}

/// [`test_app_state`] over a firewall database the caller already opened.
#[cfg(test)]
pub(crate) fn test_app_state_over(
    project_dir: &std::path::Path,
    pool: db::Pool,
    firewall_pool: db::Pool,
) -> AppState {
    let media_config = sakka_content::config::MediaConfig::default();
    let local_media_backends = media::local_backend_names(&media_config);
    let media_backends =
        media::create_backends(&media_config, project_dir).expect("test media backends");
    let output_dir = project_dir.join("public");
    // Bind anything that needs `pool` before the literal moves it.
    let build_queue =
        builder::BuildQueue::new(project_dir.to_path_buf(), output_dir.clone(), pool.clone());
    let commit_queue = crate::source_git::queue(
        project_dir.to_path_buf(),
        pool.clone(),
        Duration::from_millis(10),
    );
    build_queue.set_commits(commit_queue.clone());
    build_queue.set_local_media_backends(local_media_backends.clone());
    // Started with the `sakka.toml` the settings tests write (`admin_state`),
    // the same base URL as `public_base_url` below.
    let startup_settings = {
        let config: sakka_content::config::SiteConfig =
            toml::from_str("title = \"Test\"\nbase_url = \"http://localhost\"\n")
                .expect("test config");
        crate::api::settings_scoped::RestartSettings::read(&HashMap::new(), &config)
    };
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
        trusted_proxies: Arc::new(crate::api::client_ip::TrustedProxies::default()),
        project_dir: project_dir.to_path_buf(),
        output_dir,
        api_token_hash: None,
        dev_mode: false,
        instance_host: None,
        share_secret: "test-share-secret".to_string(),
        is_https: false,
        media_backends,
        local_media_backends,
        default_backend: "local".to_string(),
        startup_media_backends: crate::api::media_config::MediaBackendDefinitions::read(
            &media_config,
        ),
        baitai_hub_url: None,
        baitai_submit_key: None,
        baitai_admin_key: None,
        hub_log_jobs: Arc::default(),
        public_base_url: "http://localhost".to_string(),
        instance_token_digest: std::sync::OnceLock::new(),
        login_backoff: Arc::new(LoginBackoff::new(
            Duration::from_secs(60),
            Duration::from_secs(1800),
            100,
        )),
        package_cache: Arc::new(PackageCache::offline()),
        session_cache: Arc::new(SessionCache::new()),
        pool,
        lsp_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        upload_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        upload_slots: Arc::default(),
        stopping: tokio::sync::watch::Sender::new(false),
        media_renames: Arc::default(),
        investigation_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
        preview_slots: Arc::default(),
        preview_rate_limiter: TokenBucket::new(64, 8.0),
        compiler: crate::compiler_process::supervisor::CompilerService::standalone(),
        svg_validator: crate::compiler_process::supervisor::CompilerService::standalone_svg(),
        raster_uploads:
            crate::compiler_process::supervisor::CompilerService::standalone_raster_uploads(),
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
        crawler_tarpit_slots: Arc::new(tokio::sync::Semaphore::new(32)),
        collection_observer: Arc::new(mamori::crawlers::observation::CollectionObserver::new(
            Default::default(),
        )),
        crawler_identity: mamori::crawlers::identity::IdentityStore::new(),
        crawler_cache: Arc::new(tokio::sync::RwLock::new(CrawlerCache {
            flags: CrawlerFlags::from_policy(CrawlerPolicy::Standard),
            honeypot_ips: Default::default(),
        })),
        startup_settings,
        firewall_pool,
        firewall_cache: Arc::new(tokio::sync::RwLock::new(
            db::firewall::FirewallSnapshot::empty(),
        )),
        commit_queue,
        build_queue,
        baitai_events: tokio::sync::broadcast::channel(256).0,
        media_sources: Default::default(),
    }
}
