//! Server composition; initializes state and applies the shared request policies.

pub(crate) mod crawler_guard;
pub(crate) mod crawler_observer;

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
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use std::collections::HashMap;

use zeroize::Zeroizing;

use crate::api;
use crate::api::packages::PackageCache;
#[cfg(test)]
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


mod state;
mod policy;
mod bootstrap;
mod background;
mod handlers;

pub use state::{AppState, OidcProviderMeta, OidcFlowState, CrawlerCache, SessionCache};
pub use bootstrap::run;
pub(crate) use policy::{build_ip_reputation_checker_with_carried, build_ip_reputation_checker};
#[cfg(test)]
pub(crate) use policy::build_ip_reputation_config;
use policy::{static_cache_control, apply_security_headers};
use handlers::{serve_robots_txt, serve_media, honeypot_trap, serve_cms, shutdown_signal, tarpit_response};
#[cfg(test)]
use bootstrap::{check_dev_mode_consent, downgrade_bind_for_dev, is_loopback_bind};
#[cfg(test)]
pub(crate) use state::test_app_state;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod serve_media_gate_tests;
