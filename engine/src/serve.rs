use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::extract::Request;
use axum::http::{header, HeaderName, HeaderValue, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::Router;
use rust_embed::Embed;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::api;
use crate::api::packages::PackageCache;
use crate::builder;
use sakka_content::config::{HeadersConfig, SiteConfig};
use sakka_db as db;
use sakka_media as media;
use sakka_media::MediaBackend;
use crate::crawlers::{self, CrawlerPolicy};
use crate::rate_limit::RateLimiter;

#[derive(Embed)]
#[folder = "../web/dist/"]
struct CmsAssets;

/// Maximum number of simultaneously active LSP WebSocket connections.
/// Each connection spawns a tinymist child process, so this caps resource usage.
const MAX_LSP_CONNECTIONS: usize = 5;

/// Resolved OIDC / OAuth2 provider ready for use in request handlers.
/// Computed once at startup from `sakka.toml` and cached for the server lifetime.
#[derive(Clone)]
pub struct OidcProviderMeta {
    pub name:         String,
    pub display_name: String,
    pub client_id:    String,
    pub client_secret: String,
    pub auth_url:     String,
    pub token_url:    String,
    pub userinfo_url: String,
    pub scopes:       Vec<String>,
}

/// State stored per in-flight OIDC authorization request.
pub struct OidcFlowState {
    pub provider_name: String,
    /// PKCE code verifier (random bytes, base64url-encoded, no padding).
    pub pkce_verifier: String,
    /// Absolute redirect_uri used in the authorization request.
    pub redirect_uri:  String,
}

pub struct AppState {
    pub project_dir: PathBuf,
    pub output_dir: PathBuf,
    pub api_token_hash: Option<String>,
    pub media_backend: Arc<dyn MediaBackend>,
    /// General per-IP rate limiter (600 req/min) applied to all routes.
    pub rate_limiter: RateLimiter,
    /// Strict per-IP rate limiter for auth endpoints (10 req/15 min).
    /// Does NOT exempt loopback — auth endpoints are the primary attack surface.
    pub auth_rate_limiter: RateLimiter,
    /// Rate limiter for write/mutation endpoints (60 req/min).
    pub write_rate_limiter: RateLimiter,
    pub package_cache: Arc<PackageCache>,
    pub pool: sqlx::SqlitePool,
    /// Bounds the number of concurrent tinymist LSP child processes.
    pub lsp_semaphore: Arc<tokio::sync::Semaphore>,
    /// Short-lived single-use tickets for LSP WebSocket auth.
    ///
    /// Storing the raw session token in the WebSocket URL is unsafe (it appears
    /// in proxy logs, browser history, Referer headers). Instead the CMS
    /// requests a ticket via POST /api/auth/lsp-ticket, which issues a 60-second
    /// single-use token. The LSP endpoint redeems it and then discards it.
    ///
    /// Map key: sha256(raw_ticket); value: expiry instant.
    pub lsp_tickets: Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    /// WebAuthn relying-party instance (RP ID + origin derived from `base_url`).
    pub webauthn: Arc<webauthn_rs::prelude::Webauthn>,
    /// In-flight passkey registration ceremonies.
    /// Key = random state_id; value = (PasskeyRegistration, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub webauthn_reg_states:  Arc<std::sync::Mutex<std::collections::HashMap<String, (webauthn_rs::prelude::PasskeyRegistration, std::time::Instant)>>>,
    /// In-flight passkey authentication ceremonies.
    /// Key = random state_id; value = (DiscoverableAuthentication, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub webauthn_auth_states: Arc<std::sync::Mutex<std::collections::HashMap<String, (webauthn_rs::prelude::DiscoverableAuthentication, std::time::Instant)>>>,
    /// Resolved OIDC provider metadata. Empty when no providers are configured.
    pub oidc_providers: Vec<OidcProviderMeta>,
    /// In-flight OIDC authorization state entries.
    /// Key = `state` parameter; value = (OidcFlowState, creation Instant).
    /// Evicted after 5 minutes by the periodic cleanup task.
    pub oidc_states: Arc<std::sync::Mutex<std::collections::HashMap<String, (OidcFlowState, std::time::Instant)>>>,
    /// Short-lived exchange codes after OIDC callback.
    /// Key = 64-char code; value = (raw_session_token, user_id, creation Instant).
    /// Single-use: removed on first successful exchange. Evicted after 60 s.
    pub oidc_exchange_codes: Arc<std::sync::Mutex<std::collections::HashMap<String, (String, i64, std::time::Instant)>>>,
    /// In-flight MFA verification states after a successful password login for TOTP-enrolled users.
    /// Key = random 48-char token; value = (user_id, creation Instant). TTL: 5 minutes.
    /// The frontend redeems this token alongside a TOTP code to obtain a full session.
    pub mfa_pending: Arc<std::sync::Mutex<std::collections::HashMap<String, (i64, std::time::Instant)>>>,
    /// Pending TOTP secrets during the setup wizard (not yet confirmed by the user).
    /// Key = user_id; value = (base32_secret, creation Instant). TTL: 10 minutes.
    pub totp_pending: Arc<std::sync::Mutex<std::collections::HashMap<i64, (String, std::time::Instant)>>>,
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

        // Warn if base_url uses HTTP on a non-localhost host. Session tokens,
        // passkeys, and API tokens are sent over the wire — HTTP exposes them
        // to MITM interception. This doesn't block startup (development use),
        // but makes the risk visible.
        if let Ok(u) = url::Url::parse(&config.base_url) {
            let is_http = u.scheme() == "http";
            let is_local = u.host_str().map_or(true, |h| {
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

        let media_backend = media::create_backend(&config.media, &project_dir)?;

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

        let content_dir = project_dir.join("content");
        db::posts::sync_from_dir(&pool, &content_dir).await?;

        // Run initial build (uses DB overrides after seeding above).
        tracing::info!("Building site...");
        if let Err(e) = builder::build_async(
            project_dir.clone(), output_dir.clone(), false, pool.clone(),
        ).await {
            tracing::error!("Build failed: {}", e);
        }

        // One-time migration: import legacy .manifest.json into the media table.
        // Idempotent — skips when the table already contains rows.
        let manifest_path = project_dir.join("media").join(".manifest.json");
        if let Err(e) = db::media::sync_from_manifest(&pool, &manifest_path).await {
            tracing::warn!("media manifest migration failed (non-fatal): {}", e);
        }

        // Pre-warm the dummy bcrypt hash used for timing-safe login. This
        // triggers the LazyLock computation now (~300ms) rather than on the
        // first login request for a non-existent user.
        let _ = &*crate::api::auth::DUMMY_HASH;

        // Build the WebAuthn instance. RP ID and origin are derived from
        // `base_url` in sakka.toml — no extra config field required.
        // Falls back to localhost when base_url is empty or lacks a hostname
        // (typical for development / CI environments).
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
                None => {
                    tracing::warn!(
                        "base_url '{}' is not a valid URL with a hostname; \
                         passkey registration will use localhost as RP (development mode)",
                        config.base_url
                    );
                    let origin = url::Url::parse(&format!("http://localhost:{port}")).unwrap();
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .rp_name(&config.title)
                        .build()
                        .unwrap()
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
                    Some(s) => s.clone(),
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

        let state = Arc::new(AppState {
            project_dir: project_dir.clone(),
            output_dir: output_dir.clone(),
            api_token_hash: config.api_token_hash,
            media_backend,
            rate_limiter: RateLimiter::new(600, std::time::Duration::from_secs(60)),
            auth_rate_limiter: RateLimiter::new(10, std::time::Duration::from_secs(15 * 60)),
            write_rate_limiter: RateLimiter::new(60, std::time::Duration::from_secs(60)),
            package_cache: Arc::new(PackageCache::new()),
            pool: pool.clone(),
            lsp_semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_LSP_CONNECTIONS)),
            lsp_tickets: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn,
            webauthn_reg_states:  Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers,
            oidc_states:         Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        });

        // Set up file watcher
        if watch {
            let proj = project_dir.clone();
            let out = output_dir.clone();
            let watcher_pool = pool.clone();
            let handle = tokio::runtime::Handle::current();
            std::thread::spawn(move || {
                if let Err(e) = watch_and_rebuild(&proj, &out, watcher_pool, handle) {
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
                    let count = tokio::task::spawn_blocking(move || clear_due_publish_at(&proj2))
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
                            Ok(()) => {
                                tracing::info!("Scheduled rebuild complete.");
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

        // Hourly cleanup of expired sessions and invitations.
        {
            let cleanup_pool = pool.clone();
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
                }
            });
        }

        // Every 10 minutes: evict stale in-memory state entries.
        // - WebAuthn challenges: 5-minute TTL
        // - OIDC flow states: 5-minute TTL
        // - OIDC exchange codes: 60-second TTL
        // - MFA pending states: 5-minute TTL
        // - TOTP setup pending: 10-minute TTL
        {
            let reg_states     = state.webauthn_reg_states.clone();
            let auth_states    = state.webauthn_auth_states.clone();
            let oidc_states    = state.oidc_states.clone();
            let exchange_codes = state.oidc_exchange_codes.clone();
            let mfa_pending    = state.mfa_pending.clone();
            let totp_pending   = state.totp_pending.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(600));
                interval.tick().await; // skip immediate first tick
                loop {
                    interval.tick().await;
                    let now = std::time::Instant::now();
                    let cutoff_5m  = now.checked_sub(Duration::from_secs(300)).unwrap_or(now);
                    let cutoff_10m = now.checked_sub(Duration::from_secs(600)).unwrap_or(now);
                    let cutoff_60s = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
                    if let Ok(mut map) = reg_states.lock() {
                        map.retain(|_, (_, ts)| *ts > cutoff_5m);
                    }
                    if let Ok(mut map) = auth_states.lock() {
                        map.retain(|_, (_, ts)| *ts > cutoff_5m);
                    }
                    if let Ok(mut map) = oidc_states.lock() {
                        map.retain(|_, (_, ts)| *ts > cutoff_5m);
                    }
                    if let Ok(mut map) = exchange_codes.lock() {
                        map.retain(|_, (_, _, ts)| *ts > cutoff_60s);
                    }
                    if let Ok(mut map) = mfa_pending.lock() {
                        map.retain(|_, (_, ts)| *ts > cutoff_5m);
                    }
                    if let Ok(mut map) = totp_pending.lock() {
                        map.retain(|_, (_, ts)| *ts > cutoff_10m);
                    }
                }
            });
        }

        let has_token = state.api_token_hash.is_some();
        let robots_state = state.clone();
        let api_routes = api::router(state);

        // Serve static files, falling back to 404.html for missing paths
        let fallback = ServeDir::new(&output_dir)
            .not_found_service(ServeFile::new(output_dir.join("404.html")));

        // Serve media files directly from media/ directory
        let media_dir = project_dir.join("media");
        let _ = std::fs::create_dir_all(&media_dir);

        // CMS SPA: serve embedded web assets at /_kanri/

        let security_headers = Arc::new(resolve_security_headers(&config.headers, &config.base_url));
        let crawler_pool = pool.clone();

        // Dynamic robots.txt + honeypot trap routes (read crawler policy from DB)
        let crawler_routes = Router::new()
            .route("/robots.txt", axum::routing::get(serve_robots_txt))
            .route(crawlers::HONEYPOT_PATH, axum::routing::get(honeypot_trap))
            .with_state(robots_state);

        let app = Router::new()
            .nest("/api", api_routes)
            .merge(crawler_routes)
            .nest_service("/media", ServeDir::new(&media_dir))
            .route("/_kanri", axum::routing::get(serve_cms))
            .route("/_kanri/", axum::routing::get(serve_cms))
            .route("/_kanri/{*path}", axum::routing::get(serve_cms))
            .fallback_service(fallback)
            .layer(
                CorsLayer::new()
                    .allow_origin(AllowOrigin::exact(
                        HeaderValue::from_str(config.base_url.trim_end_matches('/'))
                            .unwrap_or_else(|_| {
                                HeaderValue::from_str(&format!("http://{}:{}", bind, port))
                                    .unwrap_or_else(|_| HeaderValue::from_static("http://localhost"))
                            }),
                    ))
                    .allow_methods(AllowMethods::any())
                    .allow_headers(AllowHeaders::list([
                        header::CONTENT_TYPE,
                        header::AUTHORIZATION,
                    ])),
            )
            .layer(axum::middleware::from_fn(move |req: Request, next: Next| {
                let hdrs = security_headers.clone();
                let path = req.uri().path().to_owned();
                async move {
                    let mut res = next.run(req).await;
                    for (name, value) in hdrs.iter() {
                        res.headers_mut().insert(name.clone(), value.clone());
                    }
                    // Cache static assets and media for 1 day; skip API/CMS/HTML
                    if path.starts_with("/static/") || path.starts_with("/media/") {
                        res.headers_mut().insert(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static("public, max-age=86400"),
                        );
                    }
                    res
                }
            }))
            .layer(axum::middleware::from_fn(move |connect_info: axum::extract::ConnectInfo<std::net::SocketAddr>, req: Request, next: Next| {
                let pool = crawler_pool.clone();
                async move {
                    // Read crawler policy from DB (fast indexed lookup)
                    let policy_str = db::settings::crawler_policy(&pool).await;
                    let policy = CrawlerPolicy::from_str_lossy(&policy_str);

                    // Skip bot checks for API and CMS routes
                    let path = req.uri().path().to_owned();
                    let is_public = !path.starts_with("/api/") && !path.starts_with("/_kanri");

                    if is_public {
                        let ip = connect_info.0.ip().to_string();

                        // 1. Check honeypot blocklist first (any policy — once caught, always blocked)
                        if crawlers::honeypot_active(policy) && db::honeypot::is_blocked(&pool, &ip).await {
                            tracing::debug!(ip = %ip, "blocked by honeypot");
                            if crawlers::should_tarpit(policy) {
                                return tarpit_response(&path).await;
                            }
                            return StatusCode::FORBIDDEN.into_response();
                        }

                        // 2. Check UA against known bot patterns
                        let ua = req.headers()
                            .get(header::USER_AGENT)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");

                        if crawlers::should_block(policy, ua) {
                            tracing::debug!(ua, "blocked bot (policy={policy_str})");
                            if crawlers::should_tarpit(policy) {
                                return tarpit_response(&path).await;
                            }
                            return StatusCode::FORBIDDEN.into_response();
                        }

                        // 3. JS challenge: serve a tiny page that sets a cookie via JS.
                        //    Blocks scrapers that don't execute JavaScript.
                        if crawlers::js_challenge_active(policy) && !crawlers::js_challenge_exempt(&path) {
                            let has_cookie = req.headers()
                                .get(header::COOKIE)
                                .and_then(|v| v.to_str().ok())
                                .map_or(false, |c| c.contains(crawlers::JS_CHALLENGE_COOKIE));

                            if !has_cookie {
                                tracing::debug!(path = %path, "serving JS challenge");
                                let html = crawlers::js_challenge_page(&path);
                                return (
                                    StatusCode::OK,
                                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                                    html,
                                ).into_response();
                            }
                        }
                    }

                    let mut res = next.run(req).await;

                    // Add X-Robots-Tag header to public pages
                    if is_public {
                        if let Some(tag) = crawlers::x_robots_tag(policy) {
                            if let Ok(val) = HeaderValue::from_str(tag) {
                                res.headers_mut().insert(
                                    HeaderName::from_static("x-robots-tag"),
                                    val,
                                );
                            }
                        }
                    }

                    res
                }
            }))
            .layer(CompressionLayer::new())
            .layer(TimeoutLayer::with_status_code(StatusCode::GATEWAY_TIMEOUT, Duration::from_secs(30)))
            .layer(TraceLayer::new_for_http());

        let addr = format!("{}:{}", bind, port);
        tracing::info!("Serving at http://{}:{}/", bind, port);
        tracing::info!("CMS at http://{}:{}/_kanri/", bind, port);
        tracing::info!("API at http://{}:{}/api/", bind, port);
        if !has_token {
            tracing::warn!("No API token configured. All write endpoints are open.");
            tracing::warn!("Run `sakka token generate` to secure your instance.");
        }
        if watch {
            tracing::info!("Watching for changes...");
        }

        let listener = tokio::net::TcpListener::bind(&addr).await?;
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await?;

        Ok(())
    })
}

fn resolve_security_headers(config: &HeadersConfig, base_url: &str) -> Vec<(HeaderName, HeaderValue)> {
    let mut headers = Vec::new();

    let pairs: &[(&Option<String>, &str, &str)] = &[
        (
            &config.content_security_policy,
            "content-security-policy",
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self'",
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
        if let Some(v) = value {
            if let (Ok(n), Ok(val)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                headers.push((n, val));
            }
        }
    }

    // Auto-add HSTS when base_url uses HTTPS (1 year, includeSubDomains).
    let is_https = url::Url::parse(base_url)
        .map(|u| u.scheme() == "https")
        .unwrap_or(false);
    if is_https {
        if let Ok(n) = HeaderName::from_bytes(b"strict-transport-security") {
            headers.push((n, HeaderValue::from_static("max-age=31536000; includeSubDomains")));
        }
    }

    headers
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use sakka_content::config::HeadersConfig;

    #[test]
    fn hsts_added_for_https_base_url() {
        let config = HeadersConfig::default();
        let headers = resolve_security_headers(&config, "https://example.com");
        let hsts = headers.iter().find(|(n, _)| n == "strict-transport-security");
        assert!(hsts.is_some(), "HSTS header must be present for HTTPS base_url");
        assert_eq!(
            hsts.unwrap().1.to_str().unwrap(),
            "max-age=31536000; includeSubDomains"
        );
    }

    #[test]
    fn hsts_not_added_for_http_base_url() {
        let config = HeadersConfig::default();
        let headers = resolve_security_headers(&config, "http://localhost:8080");
        let hsts = headers.iter().find(|(n, _)| n == "strict-transport-security");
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
        let rp = headers.iter().find(|(n, _)| n == "referrer-policy").unwrap();
        assert_eq!(rp.1.to_str().unwrap(), "no-referrer");
    }
}

/// Dynamic robots.txt — generated from the `crawler.policy` DB setting.
async fn serve_robots_txt(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    let policy_str = db::settings::crawler_policy(&state.pool).await;
    let policy = CrawlerPolicy::from_str_lossy(&policy_str);

    let base_url = SiteConfig::load(&state.project_dir)
        .map(|c| c.base_url)
        .unwrap_or_default();
    let base_url = base_url.trim_end_matches('/');

    let body = crawlers::generate_robots_txt(policy, base_url);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
}

/// Honeypot trap: any client hitting this is a confirmed bot.
/// Humans never see this link (it's invisible via CSS).
/// Only records + blocks when honeypot is active (Restrictive/Lockdown).
/// On Open/Standard, returns an innocuous JSON response (the path looks
/// like a real well-known endpoint, so it won't raise suspicion).
async fn honeypot_trap(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
    req: Request,
) -> impl IntoResponse {
    let policy_str = db::settings::crawler_policy(&state.pool).await;
    let policy = CrawlerPolicy::from_str_lossy(&policy_str);

    if !crawlers::honeypot_active(policy) {
        // Innocuous response — don't reveal this is a trap
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"user_agent":["prefetch"]}"#.to_string(),
        ).into_response();
    }

    let ip = addr.ip().to_string();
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
    let raw = uri.path().strip_prefix("/_kanri").unwrap_or(uri.path());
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

fn watch_and_rebuild(
    project_dir: &std::path::Path,
    output_dir: &std::path::Path,
    pool: sqlx::SqlitePool,
    handle: tokio::runtime::Handle,
) -> Result<()> {
    use notify::{Event, EventKind, RecursiveMode, Watcher};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let (tx, rx) = mpsc::channel();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            match event.kind {
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                    let _ = tx.send(());
                }
                _ => {}
            }
        }
    })?;

    let content_dir = project_dir.join("content");
    let themes_dir = project_dir.join("themes");
    let lib_dir = project_dir.join("lib");

    if content_dir.exists() {
        watcher.watch(&content_dir, RecursiveMode::Recursive)?;
    }
    if themes_dir.exists() {
        watcher.watch(&themes_dir, RecursiveMode::Recursive)?;
    }
    if lib_dir.exists() {
        watcher.watch(&lib_dir, RecursiveMode::Recursive)?;
    }

    let mut last_build = Instant::now();
    let debounce = Duration::from_millis(500);

    loop {
        if rx.recv().is_ok() {
            // Debounce: drain any additional events
            while rx.recv_timeout(debounce).is_ok() {}

            if last_build.elapsed() < debounce {
                continue;
            }

            tracing::info!("Change detected, rebuilding...");
            let overrides = handle.block_on(
                sakka_db::settings::get_site_overrides(&pool)
            ).unwrap_or_default();
            let spoiler_labels_json = {
                use sakka_db::settings as s;
                let translations = handle.block_on(s::get(&pool, s::SP_REVEAL_TRANSLATIONS))
                    .ok().flatten().filter(|s| !s.is_empty() && s != "{}");
                let single_label = handle.block_on(s::get(&pool, s::SP_REVEAL_LABEL))
                    .ok().flatten().filter(|s| !s.is_empty());
                match (translations, single_label) {
                    (Some(json), _) => json,
                    (None, Some(label)) => serde_json::json!({"en": label}).to_string(),
                    _ => sakka_content::compiler::typst_compiler::default_spoiler_labels_json(),
                }
            };
            let home_sections = handle.block_on(
                sakka_db::settings::home_sections(&pool)
            );
            let canary = {
                let ps = handle.block_on(db::settings::crawler_policy(&pool));
                let p = CrawlerPolicy::from_str_lossy(&ps);
                if crawlers::canary_active(p) {
                    Some(handle.block_on(db::settings::canary_secret(&pool)))
                } else {
                    None
                }
            };
            match builder::build(project_dir, output_dir, false, &overrides, &spoiler_labels_json, &home_sections, canary.as_deref()) {
                Ok(()) => {
                    tracing::info!("Rebuild complete.");
                    let content_dir = project_dir.join("content");
                    if let Err(e) = handle.block_on(db::posts::sync_from_dir(&pool, &content_dir)) {
                        tracing::warn!("DB sync after rebuild failed: {}", e);
                    }
                    if let Err(e) = handle.block_on(
                        builder::append_component_vars_pub(output_dir, &pool)
                    ) {
                        tracing::warn!("Component CSS generation failed: {}", e);
                    }
                }
                Err(e) => tracing::error!("Rebuild failed: {}", e),
            }
            last_build = Instant::now();
        }
    }
}

/// Walk `content/` for scheduled posts that are due. Clear their `publish_at`
/// and return the number of posts updated, or `None` if no changes were made.
fn clear_due_publish_at(project_dir: &Path) -> Option<usize> {
    use chrono::Utc;
    use sakka_content::content::frontmatter::parse_frontmatter;

    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return None;
    }

    let now = Utc::now();
    let mut count = 0;

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }

        let raw = match std::fs::read_to_string(path) {
            Ok(r) => r,
            Err(_) => continue,
        };

        let (mut fm, body) = match parse_frontmatter(&raw) {
            Ok(r) => r,
            Err(_) => continue,
        };

        // Only process non-draft posts with a past/current publish_at
        if fm.draft {
            continue;
        }

        let publish_at = match &fm.publish_at {
            Some(s) => s,
            None => continue,
        };

        let dt = match chrono::DateTime::parse_from_rfc3339(publish_at) {
            Ok(dt) => dt,
            Err(_) => continue,
        };

        if dt > now {
            continue;
        }

        // Due — clear publish_at and rewrite the file
        fm.publish_at = None;
        if let Ok(content) = fm.serialize_with_body(&body) {
            if std::fs::write(path, content).is_ok() {
                count += 1;
            }
        }
    }

    if count > 0 {
        Some(count)
    } else {
        None
    }
}
