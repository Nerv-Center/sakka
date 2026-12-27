//! Server composition; initializes state and applies the shared request policies.

pub(crate) mod crawler_guard;
pub(crate) mod crawler_observer;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use axum::Router;
use axum::extract::Request;
#[cfg(test)]
use axum::http::HeaderName;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::IntoResponse;
use rust_embed::Embed;

use std::collections::HashMap;

use zeroize::Zeroizing;

use crate::api;
use crate::api::packages::PackageCache;
#[cfg(test)]
use crate::builder;
use mamori::crawlers::{self, CrawlerFlags, CrawlerPolicy};
use mamori::login_backoff::LoginBackoff;
use mamori::rate_limit::{RateLimiter, TokenBucket};
use sakka_content::config::SiteConfig;
use sakka_db as db;
use sakka_media as media;
use sakka_media::MediaBackend;

#[derive(Embed)]
#[folder = "../web/dist/"]
struct CmsAssets;

/// Maximum number of simultaneously active LSP WebSocket connections.
/// Each connection spawns a tinymist child process, so this caps resource usage.
const MAX_LSP_CONNECTIONS: usize = 2;

/// Maximum concurrent media conversion tasks (image variants + video
/// thumbnails). Each is CPU-heavy in `spawn_blocking`, so capping
/// prevents exhausting tokio's blocking thread pool under upload bursts.
const MAX_CONVERSION_TASKS: usize = 4;
// Each admitted conversion can hold one raster upload worker.
const _: () = assert!(crate::compiler_process::RASTER_UPLOAD_PERMITS == MAX_CONVERSION_TASKS);

/// Per-user preview budget: a burst of 60 compiles, refilled at 3/second. The
/// editor debounces previews to ~2.5/second, so legitimate editing never
/// throttles, while a script hammering the endpoint is capped per user.
const PREVIEW_BURST: u32 = 60;
const PREVIEW_REFILL_PER_SEC: f64 = 3.0;

// ── Rate limiting & backoff defaults ────────────────────────────────────────
// Per-route rate limits (general / write) are configured as tower_governor
// layers in `api::router`. Only the auth-tier limit is kept here, as a
// programmatic inner check on the API-token verify slow path.
const RATE_LIMIT_AUTH: (u32, u64) = (10, 15 * 60); // 10 req / 15 min
pub(crate) const BACKOFF_MAX_DELAY_SECS: u64 = 300;
const BACKOFF_EXPIRY_SECS: u64 = 1800; // 30 min
const BACKOFF_MAX_ENTRIES: usize = 10_000;
const COMMIT_QUEUE_WINDOW_MS: u64 = 300;
const IP_REP_DEFAULT_THRESHOLD: u8 = 80;
const IP_REP_CACHE_TTL_SECS: u64 = 3600;

mod account_slots;
mod background;
mod bootstrap;
mod cors;
mod handlers;
pub(crate) mod media_sources;
mod policy;
mod preview_slots;
mod state;
mod upload_slots;
mod video_files;
pub(crate) mod web_config;

pub use bootstrap::run;
#[cfg(test)]
use bootstrap::{
    check_dev_mode_consent, downgrade_bind_for_dev, is_loopback_bind, split_proxies,
    unnamed_proxy_warning,
};
use handlers::{
    honeypot_trap, serve_cms, serve_media, serve_robots_txt, shutdown_signal, tarpit_response,
};
use policy::apply_cache_headers;
#[cfg(test)]
use policy::apply_security_headers;
#[cfg(test)]
pub(crate) use policy::build_ip_reputation_config;
use policy::security_header_map;
#[cfg(test)]
use policy::static_cache_control;
pub(crate) use policy::{build_ip_reputation_checker, build_ip_reputation_checker_with_carried};
pub(crate) use preview_slots::{PreviewPermit, PreviewSlots};
pub use state::{
    AppState, CrawlerCache, MfaChallenge, OidcFlowState, OidcProviderMeta, PasskeyAuthState,
    PasskeyRegState, SessionCache,
};
#[cfg(test)]
pub(crate) use state::{test_app_state, test_app_state_over};
pub(crate) use upload_slots::UploadSlots;
#[cfg(all(test, unix))]
mod held_bootstrap_tests;
#[cfg(test)]
mod serve_media_gate_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod web_foundation_tests;

/// The reader routes `run` mounts beside `/api`.
#[cfg(test)]
pub(crate) fn test_public_site(state: Arc<AppState>) -> Router {
    bootstrap::reader_routes(state)
}
