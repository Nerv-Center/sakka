use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, MatchedPath, RawPathParams, State};
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use axum::RequestExt;
use sakka_security::ip_reputation::LocalVerdict;
use tower_governor::{
    governor::GovernorConfigBuilder,
    key_extractor::KeyExtractor,
    GovernorError, GovernorLayer,
};

use crate::serve::AppState;

/// Rate-limit key extractor keyed on the **real client IP** — the same
/// XFF-aware resolution the firewall uses (`client_ip::resolve`), not the raw
/// TCP peer. Behind a trusted reverse proxy the peer is the proxy, so keying on
/// the peer would collapse every client into one shared bucket (per-client
/// limits become meaningless); resolving recovers the genuine per-client
/// address. With no trusted proxies (the default) the resolver returns the peer
/// unchanged, so a direct client still can't dodge its bucket by sending
/// `X-Forwarded-For`. Falls back to `127.0.0.1` when `ConnectInfo` is absent
/// (tests using `app.oneshot(req)`), which historically shared a loopback bucket
/// anyway.
#[derive(Clone, Debug)]
struct RealClientIp;

impl KeyExtractor for RealClientIp {
    type Key = std::net::IpAddr;
    fn extract<T>(&self, req: &axum::http::Request<T>) -> Result<Self::Key, GovernorError> {
        let peer = req
            .extensions()
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map(|ci| ci.0.ip())
            .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        Ok(client_ip::resolve(peer, req.headers()))
    }
}

// Burst sizes used by the GovernorLayer configs below. Under `cfg(test)`
// they're inflated so the route-coverage and handler tests — which fire
// many requests in sequence under a shared loopback bucket — don't hit
// the production limits and fail with 429.
#[cfg(not(test))]
const GENERAL_BURST: u32 = 600;
#[cfg(not(test))]
const AUTH_BURST: u32 = 10;
#[cfg(not(test))]
const WRITE_BURST: u32 = 60;
#[cfg(test)]
const GENERAL_BURST: u32 = 100_000;
#[cfg(test)]
const AUTH_BURST: u32 = 100_000;
#[cfg(test)]
const WRITE_BURST: u32 = 100_000;

/// Burst budget for local development / e2e (`[server] dev_mode`). Mirrors the
/// `cfg(test)` inflation above, which only reaches the `cargo test` binary — the
/// e2e suite runs the release binary, where the production burst would otherwise
/// throttle its write-heavy flows (all workers share one loopback bucket).
/// Production keeps the base budget; dev_mode is off in production.
const DEV_MODE_BURST: u32 = 100_000;

/// The rate-limit burst to actually use: `DEV_MODE_BURST` under `dev_mode`,
/// otherwise `base`.
fn effective_burst(dev_mode: bool, base: u32) -> u32 {
    if dev_mode { DEV_MODE_BURST } else { base }
}

#[cfg(test)]
mod rate_limit_burst_tests {
    use super::{effective_burst, DEV_MODE_BURST};

    #[test]
    fn effective_burst_inflates_only_under_dev_mode() {
        // Production (dev_mode off) keeps the base budget unchanged.
        assert_eq!(effective_burst(false, 60), 60);
        assert_eq!(effective_burst(false, 600), 600);
        // dev_mode inflates to the relaxed budget so the e2e suite (one shared
        // loopback bucket) isn't throttled on write-heavy flows.
        assert_eq!(effective_burst(true, 60), DEV_MODE_BURST);
        assert_eq!(effective_burst(true, 600), DEV_MODE_BURST);
        assert!(DEV_MODE_BURST > 60);
    }
}

#[cfg(test)]
mod token_scope_tests {
    use super::token_authenticates_user_routes;

    #[test]
    fn only_user_scope_authenticates_user_routes() {
        assert!(token_authenticates_user_routes("user"));
        assert!(!token_authenticates_user_routes("baitai"));
        assert!(!token_authenticates_user_routes("anything-else"));
    }
}

pub mod access;
pub mod addons;
pub mod api_tokens_handler;
pub mod audit_handler;
pub mod auth;
pub mod auth_core;
pub mod client_ip;
pub mod crawlers_handler;
pub mod honeypot_handler;
pub mod invitations_handler;
pub mod oidc;
pub mod permissions_handler;
pub mod profile_handler;
pub mod totp_handler;
pub mod users_handler;
pub mod webauthn_handler;
pub mod build_handler;
pub mod bundles;
pub mod components;
pub mod snippets;
pub mod categories;
pub mod home_sections;
pub mod git_handler;
pub mod git_remotes_handler;
pub mod layout;
pub mod lib_handler;
pub mod lsp;
pub mod pages_handler;
pub mod remix_handler;
pub mod media;
pub mod media_config;
pub mod baitai_handler;
pub mod baitai_admin_handler;
mod encoding_handler;
pub mod baitai_control_handler;
pub mod baitai_submit;
#[cfg(feature = "serve")]
pub mod baitai_client;
pub mod media_cap_handler;
pub mod packages;
pub mod posts;
pub mod settings;
pub mod settings_manifest;
pub mod settings_scoped;
pub mod stats;
pub mod spaces;
pub mod tags;
pub mod themes;
pub mod trash;
pub mod preview_handler;
pub mod firewall_handler;
pub mod password_handler;
pub mod post_access_handler;
pub mod post_contributors_handler;
pub mod post_shares_handler;
pub mod space_customization_policy_handler;
pub mod space_invite_policy_handler;
pub mod space_role_handler;
pub mod theme_assignments_handler;
pub mod theme_configs_handler;
pub mod user_profile_handler;
pub mod responses;
pub mod pagination;
mod policy;
mod schema_export;

type ApiState = Arc<AppState>;

/// Client IP extracted from the TCP connection by `rate_limit_middleware`.
///
/// Injected as a request extension so any handler that needs the caller's IP
/// (primarily audit logging) can extract it without duplicating the
/// ConnectInfo boilerplate.  `None` when ConnectInfo is unavailable
/// (e.g. in unit tests that call handlers directly).
#[derive(Clone)]
pub struct ClientIp(pub Option<String>);

/// Resolve a space's codename and commit content to the correct repo.
/// For spaces with a codename: commits to .repos/{codename}/.
/// For local-only spaces (no codename): no git operation.
pub(crate) async fn commit_for_space(
    state: &AppState,
    space_slug: &str,
    changed_files: Vec<String>,
    message: String,
) {
    let codename = sakka_db::spaces::get(&state.pool, space_slug)
        .await
        .ok()
        .flatten()
        .and_then(|s| s.git_remote);

    if let Some(cn) = codename {
        state.commit_queue.commit_to_codename(cn, changed_files, message).await;
    }
}

/// Build the federation-style identity for a local user.  The host part is
/// lowercased per RFC-ish normalization; the local part (username) is kept
/// case-sensitive.  An empty/whitespace-only host falls back to "localhost".
pub(crate) fn local_identity(username: &str, host: &str) -> String {
    let trimmed = host.trim();
    let h = if trimmed.is_empty() {
        "localhost".to_string()
    } else {
        trimmed.to_lowercase()
    };
    format!("{}@{}", username, h)
}

/// Whether a request is genuinely-local traffic that bypasses the firewall and
/// reputation checks. Requires BOTH the TCP `peer` AND the `resolved` client IP
/// to be loopback.
///
/// Keying the bypass on the resolved IP alone would be exploitable: a client
/// behind a trusted proxy that forges `X-Forwarded-For: 127.0.0.1` makes the
/// resolved IP loopback while its peer is the proxy — granting it a full
/// firewall + reputation bypass. And a loopback reverse proxy forwarding a
/// remote client resolves to that remote IP, so requiring the peer to also be
/// loopback correctly denies the bypass there too. Only a direct localhost
/// connection satisfies both.
fn is_local_bypass(peer: std::net::IpAddr, resolved: std::net::IpAddr) -> bool {
    peer.is_loopback() && resolved.is_loopback()
}

/// Resolve the request's IP + ClientIp injection + firewall + reputation.
///
/// Rate limiting itself is handled by `tower_governor` layers configured in
/// `router()`. This middleware retains the *non*-rate-limit responsibilities:
/// extracting the client IP, injecting `ClientIp` for handlers that log it,
/// consulting the in-memory firewall allow/blocklist, and the optional IP
/// reputation check.
async fn rate_limit_middleware(
    State(state): State<ApiState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> impl IntoResponse {
    // The TCP peer address. Behind a configured trusted reverse proxy this is
    // the proxy, so the real client is recovered from X-Forwarded-For; with no
    // trusted proxies (the default) the peer is returned unchanged and the
    // header is ignored, so a direct client can't spoof its IP. Every check
    // below — loopback bypass, allow/blocklist, reputation, and the ClientIp
    // injected for audit logging — then acts on the real client.
    let peer = req
        .extensions()
        .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    let ip = client_ip::resolve(peer, req.headers());

    // Inject ClientIp for handlers that need it (e.g. audit logging).
    // Store None for the unspecified sentinel so handlers don't log a
    // meaningless "0.0.0.0" address.
    req.extensions_mut().insert(ClientIp(if ip.is_unspecified() {
        None
    } else {
        Some(ip.to_string())
    }));

    // Genuinely-local admin traffic bypasses firewall + reputation. See
    // `is_local_bypass` for why both the peer and the resolved IP must be loopback.
    if is_local_bypass(peer, ip) {
        return next.run(req).await;
    }

    // Manual allowlist/blocklist — served from in-memory cache (refreshed
    // every 60 s), zero DB queries per request.
    let ip_str = ip.to_string();
    {
        let fw = state.firewall_cache.read().await;
        if fw.is_allowed(&ip_str) {
            return next.run(req).await;
        }
        if fw.is_blocked(&ip_str) {
            return (
                StatusCode::FORBIDDEN,
                serde_json::json!({ "error": "blocked by firewall" }).to_string(),
            )
                .into_response();
        }
    }

    // IP reputation check (if configured). Clone the checker out from behind
    // the lock and drop the guard before checking — never hold the read lock
    // across a provider query.
    //
    // The check is deliberately split in two, because its two halves have
    // nothing in common but a return type. `check_local` answers from
    // in-process state alone (Tor set, VPN ranges, GeoIP database, warm
    // reputation cache) and cannot block, so it runs inline right here.
    // `check_provider` is reached only when `check_local` says it can't
    // settle the request — a reputation-cache miss with providers
    // configured — and that one does reach the network, so it goes to the
    // blocking pool where a slow or hung provider can't stall this tokio
    // worker thread. `checker` is an `Arc`, so it moves into the closure.
    //
    // Offloading the whole check, as this used to, put every request
    // through a `spawn_blocking` dispatch and briefly onto a blocking-pool
    // thread — a pool shared with argon2id login hashing — to do work that
    // never blocks. `benches/reputation_dispatch.rs` in `sakka-security`
    // measures the difference between the two shapes.
    //
    // Failing OPEN on `Err` is a deliberate choice for this specific
    // defense-in-depth layer, not a reuse of "this checker's own
    // documented policy" — that policy (allow when every provider errors
    // out) is about a provider being unavailable, a different failure mode
    // from the check itself crashing. A panic inside the *provider* half
    // therefore allows the request rather than failing it: auth is the
    // primary access-control layer, and a bug in an optional reputation
    // check should not be able to take the entire site down. `JoinError`
    // also covers cancellation, not only panics, but nothing ever calls
    // `.abort()` on this handle, so in practice this arm only fires on a
    // real panic — and in a release build (`panic = "abort"` in the
    // workspace `Cargo.toml`) that panic takes down the whole process
    // before `spawn_blocking`'s unwind-catching machinery could turn it
    // into this `Err`, so the arm is effectively debug-only.
    //
    // A panic in the *local* half now unwinds this middleware directly —
    // there is no `CatchPanicLayer` anywhere in `engine/src` — instead of
    // being caught and failed open. That is a narrowing of the net, stated
    // rather than glossed: it only ever caught anything in debug builds,
    // for the same `panic = "abort"` reason, and the code it no longer
    // covers is pure in-memory lookups with no I/O to go wrong.
    let checker = state.ip_reputation.read().await.clone();
    if let Some(checker) = checker {
        let allowed = match checker.check_local(ip) {
            LocalVerdict::Decided(allowed) => allowed,
            LocalVerdict::NeedsProvider => {
                match tokio::task::spawn_blocking(move || checker.check_provider(ip)).await {
                    Ok(allowed) => allowed,
                    Err(e) => {
                        tracing::warn!("IP reputation provider check failed ({e}), allowing request through");
                        true
                    }
                }
            }
        };
        if !allowed {
            return (
                StatusCode::FORBIDDEN,
                serde_json::json!({ "error": "blocked by IP reputation" }).to_string(),
            )
                .into_response();
        }
    }

    next.run(req).await
}

pub(super) fn bearer_token(req: &axum::http::Request<axum::body::Body>) -> Option<&str> {
    req.headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

/// Whether a personal API token of the given scope may authenticate ordinary
/// (user/session) routes. Only `"user"`-scoped tokens carry the owner's full
/// privilege; machine scopes (e.g. `"baitai"`) are valid ONLY on their own
/// sub-router and must not impersonate the owner elsewhere.
fn token_authenticates_user_routes(scope: &str) -> bool {
    scope == "user"
}

/// Extract session token from the `sakka_session` cookie.
/// Checked before Bearer tokens so browser clients use cookies automatically.
fn cookie_token(req: &axum::http::Request<axum::body::Body>) -> Option<String> {
    let header = req.headers().get("cookie")?.to_str().ok()?;
    header.split("; ").find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        if name == auth::SESSION_COOKIE_NAME {
            Some(value.to_string())
        } else {
            None
        }
    })
}

fn unauthorized_response() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        serde_json::json!({ "error": "invalid or missing token" }).to_string(),
    )
        .into_response()
}

async fn auth_middleware(
    State(state): State<ApiState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> impl IntoResponse {
    // Dev mode: no global token configured → pass all requests through.
    // Try to inject the real AuthUser from the session so handlers that
    // extract Extension<AuthUser> work correctly.  If no valid token is
    // present, fall back to a machine admin so those same extractors don't
    // panic with a "Missing extension" 500 — consistent with how the global
    // API token (lines below) injects __machine__ on success.
    if state.api_token_hash.is_none() {
        let mut identified = false;
        // Cookie first (browser sessions), then Bearer (API tokens / legacy)
        let token_owned = cookie_token(&req);
        let token_ref = token_owned.as_deref().or_else(|| bearer_token(&req));
        if let Some(token) = token_ref {
            let token_hash = auth::sha256_hex(token);
            // Check session cache first (zero DB queries on hit)
            if let Some(user) = state.session_cache.get(&token_hash).await {
                req.extensions_mut().insert(user);
                identified = true;
            } else if let Ok(Some(uid)) = sakka_db::sessions::find_for_user(&state.pool, token).await
                && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, uid).await {
                    let auth_user = auth::AuthUser {
                        id:       user.id,
                        username: user.username,
                        role:     user.role,
                    };
                    state.session_cache.insert(token_hash, auth_user.clone()).await;
                    req.extensions_mut().insert(auth_user);
                    identified = true;
                }
        }
        if !identified {
            req.extensions_mut().insert(auth::AuthUser {
                id:       0,
                username: "__dev__".to_string(),
                role:     "admin".to_string(),
            });
        }
        return next.run(req).await;
    }

    // Cookie first (browser sessions), then Bearer (API tokens / legacy)
    let token_from_cookie = cookie_token(&req);
    let token = token_from_cookie.as_deref().or_else(|| bearer_token(&req));
    let Some(token) = token else {
        return unauthorized_response();
    };

    // 1. Fast path: session cache (zero DB queries on hit)
    let token_hash = auth::sha256_hex(token);
    if let Some(user) = state.session_cache.get(&token_hash).await {
        req.extensions_mut().insert(user);
        return next.run(req).await;
    }

    // 2. Session token → DB lookup → cache + inject AuthUser
    if let Ok(Some(uid)) = sakka_db::sessions::find_for_user(&state.pool, token).await
        && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, uid).await {
            let auth_user = auth::AuthUser {
                id:       user.id,
                username: user.username,
                role:     user.role,
            };
            state.session_cache.insert(token_hash, auth_user.clone()).await;
            req.extensions_mut().insert(auth_user);
            return next.run(req).await;
        }

    // 2. Personal API token: sha256 DB lookup → inject AuthUser + touch last_used.
    {
        let hash = auth::sha256_hex(token);
        if let Ok(Some(tok)) = sakka_db::api_tokens::find_by_hash(&state.pool, &hash).await
            && token_authenticates_user_routes(&tok.scope)
            && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, tok.user_id).await {
                let pool = state.pool.clone();
                tokio::spawn(async move {
                    let _ = sakka_db::api_tokens::touch_last_used(&pool, tok.id).await;
                });
                req.extensions_mut().insert(auth::AuthUser {
                    id:       user.id,
                    username: user.username,
                    role:     user.role,
                });
                return next.run(req).await;
            }
    }

    // 3. Slow path: global API token (for CLI/scripting only).
    //    spawn_blocking: password verification is CPU-bound; blocking the async
    //    executor here would starve every other in-flight request.
    //    Browser requests are rejected — the global token is a master key meant
    //    for curl/scripts, not browser localStorage.
    //    Rate-limited via auth_rate_limiter to prevent CPU exhaustion from
    //    brute-force attempts against the argon2id-verified global token.
    if let Some(ref hash) = state.api_token_hash {
        let ua = req.headers()
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let is_browser = ua.starts_with("Mozilla/");

        if !is_browser {
            // Gate the expensive verify behind the auth rate limiter
            // (10 req/15 min per IP) to prevent CPU exhaustion.
            let peer = req
                .extensions()
                .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
                .map(|ci| ci.0.ip())
                .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
            // Key on the resolved client IP (XFF-aware) so the per-IP limit isn't
            // shared across every client behind a reverse proxy.
            let ip = client_ip::resolve(peer, req.headers());

            if !state.auth_rate_limiter.check(ip) {
                return unauthorized_response();
            }

            let token_owned = token.to_string();
            let hash_owned = hash.clone();
            let ok = tokio::task::spawn_blocking(move || {
                auth::verify_password(&token_owned, &hash_owned)
            })
            .await
            .unwrap_or(false);

            if ok {
                req.extensions_mut().insert(auth::AuthUser {
                    id:       0,
                    username: "__machine__".to_string(),
                    role:     "admin".to_string(),
                });
                return next.run(req).await;
            }
        }
    }

    unauthorized_response()
}

/// Policy-enforcement middleware: validates that the calling user satisfies the
/// `AuthLevel` declared in `ROUTE_POLICIES` for the matched route.
///
/// Runs AFTER `auth_middleware` (which has already injected `AuthUser` into
/// extensions). Fail-closed: missing `MatchedPath`, unknown route, missing
/// `AuthUser`, or missing `{space}` param all produce 403 rather than passing
/// through.
///
/// Layer ordering note: in axum, the LAST `.layer()` call in the source is the
/// outermost (first to see the request). The wiring in `router()` places this
/// layer first, making it the innermost; `auth_middleware` is placed second,
/// making it the outermost. This means `auth_middleware` runs first (injects
/// `AuthUser`), then `enforce_policy` runs (reads that `AuthUser`).
async fn enforce_policy(
    State(state): State<ApiState>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    use policy::AuthLevel;

    // Require a matched path — without it we can't look up the policy.
    let matched_path = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned());
    let Some(path) = matched_path else {
        return ApiError::forbidden("no matched path".to_string()).into_response();
    };

    let method = req.method().clone();
    let Some(level) = policy::lookup(&method, &path) else {
        return ApiError::forbidden(format!("no policy for {method} {path}")).into_response();
    };

    match level {
        // Public, Auth, HandlerGated: no middleware check — pass through.
        // Public routes may not even have AuthUser injected; Auth routes have
        // it injected by auth_middleware which already verified the token.
        // HandlerGated gates are bespoke — the handler handles them.
        AuthLevel::Public | AuthLevel::Auth | AuthLevel::HandlerGated(_) => {
            next.run(req).await
        }

        // Admin: require system-admin role.
        AuthLevel::Admin => {
            let user = match req.extensions().get::<auth::AuthUser>().cloned() {
                Some(u) => u,
                None => return ApiError::forbidden("not authenticated".to_string()).into_response(),
            };
            match require_admin(&user) {
                Ok(()) => next.run(req).await,
                Err(e) => e.into_response(),
            }
        }

        // SpaceAdmin / SpaceWrite / SpaceRead: extract {space} from path params.
        level @ (AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite | AuthLevel::SpaceRead) => {
            let user = match req.extensions().get::<auth::AuthUser>().cloned() {
                Some(u) => u,
                None => return ApiError::forbidden("not authenticated".to_string()).into_response(),
            };

            // RawPathParams is FromRequestParts — consumes from parts but does
            // not consume the body, so the subsequent next.run(req) still works.
            let path_params = match req.extract_parts::<RawPathParams>().await {
                Ok(p) => p,
                Err(_) => return ApiError::forbidden("could not extract path params".to_string()).into_response(),
            };

            let space_slug = path_params
                .iter()
                .find(|(k, _)| *k == "space")
                .map(|(_, v)| v.to_owned());
            let Some(space) = space_slug else {
                return ApiError::forbidden("missing {space} path param".to_string()).into_response();
            };

            let result = match level {
                AuthLevel::SpaceAdmin => {
                    require_space_admin(&state.pool, &user, &space).await
                }
                AuthLevel::SpaceWrite => {
                    require_space_write(&state.pool, &user, &space).await
                }
                AuthLevel::SpaceRead => {
                    // require_space_read returns 404 for private spaces — pass through unchanged.
                    access::require_space_read(&state, Some(&user), &space).await
                }
                // The outer match arm already constrains to these three variants.
                _ => unreachable!(),
            };

            match result {
                Ok(()) => next.run(req).await,
                Err(e) => e.into_response(),
            }
        }
    }
}

pub fn router(state: ApiState) -> Router {
    // Per-IP rate limits via tower_governor. GCRA semantics: replenishes one
    // token every `period`, allows bursts up to `burst_size`. Standard
    // `retry-after` + `x-ratelimit-after` headers on 429 responses.
    //
    // The keyed limiter state lives inside the Arc<GovernorConfig> and grows
    // with distinct IPs; for a single-node deployment seeing 10k unique IPs
    // it's under a megabyte. Periodic eviction is not wired up — if memory
    // becomes a concern in long-running deployments, call
    // `config.limiter().retain_recent()` from a background task.
    // Local-dev / e2e (dev_mode) runs the release binary but shares one loopback
    // bucket across all workers; inflate the burst so legitimate write-heavy
    // flows aren't throttled. Production (dev_mode off) keeps the base budget.
    let dev_mode = state.dev_mode;
    // The firewall + general per-IP rate limit are applied to the WHOLE app (not
    // just /api) by `apply_global_limits` in serve.rs, so a blocklisted or
    // rate-limited IP is denied the public reader site and /media too.
    let auth_governor = std::sync::Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(RealClientIp)
            .per_second(90)         // 1 token / 90s = ~10 / 15min sustained
            .burst_size(effective_burst(dev_mode, AUTH_BURST))
            .finish()
            .expect("governor auth config: non-zero quota"),
    );
    let write_governor = std::sync::Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(RealClientIp)
            .per_second(1)          // 60/min sustained
            .burst_size(effective_burst(dev_mode, WRITE_BURST))
            .methods(vec![Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
            .finish()
            .expect("governor write config: non-zero quota"),
    );

    // Login and register: strict per-IP rate limit (auth tier, ~10/15min) +
    // Cache-Control: no-store to prevent session tokens from being cached.
    let auth_limited = Router::new()
        .route("/auth/login", post(auth::login))
        .route("/auth/register", post(auth::register))
        .route("/auth/totp/verify", post(totp_handler::verify))
        .layer(middleware::from_fn(|req: Request<axum::body::Body>, next: Next| async move {
            let mut res = next.run(req).await;
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store, no-cache, must-revalidate"),
            );
            res
        }))
        .layer(GovernorLayer::new(auth_governor.clone()));

    // Passkey authentication: strict rate limit + no-store cache, no auth.
    let passkey_auth = Router::new()
        .route("/auth/passkey/authenticate/start",  post(webauthn_handler::authenticate_start))
        .route("/auth/passkey/authenticate/finish", post(webauthn_handler::authenticate_finish))
        .layer(middleware::from_fn(|req: Request<axum::body::Body>, next: Next| async move {
            let mut res = next.run(req).await;
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store, no-cache, must-revalidate"),
            );
            res
        }))
        .layer(GovernorLayer::new(auth_governor.clone()));

    // OIDC routes: start + callback redirect through the browser so they
    // can't carry Cache-Control; exchange is JSON and must not be cached.
    let oidc_routes = Router::new()
        .route("/auth/oidc/start/{name}", get(oidc::start))
        .route("/auth/oidc/callback",     get(oidc::callback))
        .route("/auth/oidc/exchange",     post(oidc::exchange))
        .layer(middleware::from_fn(|req: Request<axum::body::Body>, next: Next| async move {
            let mut res = next.run(req).await;
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store, no-cache, must-revalidate"),
            );
            res
        }))
        .layer(GovernorLayer::new(auth_governor.clone()));

    // Anonymous content routes receive the same UA/IP policy as reader pages.
    // Keep auth, admin and editor-control routes outside this layer.
    let public_content = Router::new()
        .route("/posts", get(posts::list_all))
        .route("/spaces", get(spaces::list))
        .route("/spaces/{space}", get(spaces::get_one))
        .route(
            "/spaces/{space}/categories",
            get(categories::list),
        )
        .route(
            "/spaces/{space}/{category}/posts",
            get(posts::list),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}",
            get(posts::get_one),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}/contributors",
            get(post_contributors_handler::list_for_post),
        )
        .route(
            "/users/{identity}",
            get(user_profile_handler::get_profile),
        )
        .route("/tags", get(tags::list))
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::serve::crawler_guard::api_middleware));

    // Read-only routes don't require auth
    let public = Router::new()
        .merge(auth_limited)
        .merge(passkey_auth)
        .merge(oidc_routes)
        .route("/auth/oidc/providers", get(oidc::list_providers))
        .route("/auth/bootstrap", get(auth::bootstrap_status))
        .route("/auth/login-theme", get(auth::login_theme))
        .route("/auth/invite-theme", get(auth::invite_theme))
        .route("/health", get(|| async { (StatusCode::OK, "ok") }))
        .route("/invite/{token}", get(invitations_handler::get_public))
        // Serve stored preview HTML (60s-TTL token is the auth).
        .route("/preview/html/{token}", get(preview_handler::get_preview))
        .merge(public_content)
        .route("/spaces/section-types", get(spaces::section_types))
        // NOTE: `/media` GET is intentionally NOT on the public router.
        // Anonymous callers used to receive a full filename listing — including
        // items marked private — because the handler enumerated the
        // filesystem without consulting the `media.is_private` DB column.
        // The listing endpoint is moved to the protected sub-router below
        // and filters results against `can_view_private_media`.
        .route("/media/backends", get(media::list_backends))
        .route("/settings", get(settings::get_settings))
        .route("/themes", get(themes::list))
        .route("/themes/{name}/files", get(themes::list_files))
        .route("/themes/{name}/files/{*path}", get(themes::get_file))
        .route("/themes/{name}/fonts", get(themes::list_fonts))
        .route("/themes/{name}/manifest", get(themes::get_manifest))
        .route("/themes/{name}/tokens", get(themes::get_tokens))
        .route("/themes/{name}/structure", get(themes::get_structure))
        .route("/themes/{name}/card-styles", get(themes::get_card_styles))
        .route("/themes/{name}/card-styles/{style}/preview", get(themes::card_style_preview))
        .route("/themes/{name}/section-styles", get(themes::get_section_styles))
        .route("/themes/{name}/section-styles/{style}/preview", get(themes::section_style_preview))
        .route("/themes/{name}/hero-styles", get(themes::get_hero_styles))
        .route("/themes/{name}/hero-decorators", get(themes::get_hero_decorators))
        .route("/themes/{name}/hero-styles/{style}/preview", get(themes::hero_style_preview))
        .route("/themes/{name}/hero-decorators/{key}/preview", get(themes::hero_decorator_preview))
        .route("/themes/{name}/home-spaces-preview", get(themes::home_spaces_preview))
        .route("/themes/{name}/cards/{key}", get(themes::get_card))
        .route("/themes/{name}/sections/{key}", get(themes::get_section))
        .route("/themes/{name}/background", get(themes::get_background))
        .route("/themes/{name}/decoration", get(themes::get_decoration))
        .route("/theme-tokens.css", get(themes::scope_tokens_css))
        .route("/addons.css", get(addons::addons_css))
        .route("/lib", get(lib_handler::list))
        .route("/lib/{name}", get(lib_handler::get_one))
        .route("/bundles", get(bundles::list_bundles))
        .route("/snippets", get(snippets::list_snippets))
        .route("/components", get(components::list_components))
        .route("/components/{name}/config", get(components::get_config))
        .route("/components/{name}/fixture", get(components::fixture))
        .route("/layout", get(layout::get_layout))
        .route("/home-sections", get(home_sections::get_home_sections))
        .route("/portal/config", get(home_sections::get_portal_config))
        .route("/theme-assignments", get(theme_assignments_handler::list_assignments))
        .route("/theme-configs/{scope}/{key}", get(theme_configs_handler::get_config))

        .route("/packages", get(packages::search_packages))
        // LSP WebSocket proxy — inline auth via ?token= query param because
        // WebSocket connections cannot carry the Authorization header
        .route("/lsp", get(lsp::lsp_ws_handler));

    // Write routes require auth
    let protected = Router::new()
        .route("/spaces", post(spaces::create))
        .route("/spaces/{space}", axum::routing::put(spaces::update))
        .route(
            "/spaces/{space}/categories",
            post(categories::create),
        )
        .route(
            "/spaces/{space}/categories/{slug}",
            axum::routing::put(categories::update).delete(categories::delete),
        )
        .route(
            "/spaces/{space}/{category}/posts",
            post(posts::create),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}",
            axum::routing::put(posts::update).delete(posts::delete),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}/move",
            post(posts::move_post),
        )
        // Read-only but auth-gated: drafts + private posts must not leak to anonymous callers.
        .route(
            "/spaces/{space}/posts/{slug}/backlinks",
            get(posts::list_backlinks),
        )
        .route(
            "/spaces/{space}/posts/light",
            get(posts::list_lightweight),
        )
        // Per-space management list: full PostEntry rows, RBAC-scoped to what
        // the caller may read (own drafts + private members' content included).
        .route(
            "/spaces/{space}/posts",
            get(posts::list_in_space),
        )
        // Cross-space management list: the house-level counterpart to the
        // per-space list above. Same per-post RBAC, aggregated over every space
        // the caller can read (own drafts + joined private spaces included).
        .route(
            "/posts/readable",
            get(posts::list_readable),
        )
        .route(
            "/media",
            get(media::list)
                .post(media::upload)
                .layer(DefaultBodyLimit::max(55 * 1024 * 1024)),
        )
        .route(
            "/media/{*filename}",
            axum::routing::delete(media::delete),
        )
        .route(
            "/media/visibility/{*path}",
            axum::routing::put(media::set_visibility),
        )
        .route("/settings/instance", get(settings_scoped::get_instance_settings).patch(settings_scoped::patch_instance_settings))
        .route("/settings/instance/secrets/{key}", axum::routing::put(settings_scoped::put_instance_secret).delete(settings_scoped::delete_instance_secret))
        .route("/settings/user", get(settings_scoped::get_user_settings).patch(settings_scoped::patch_user_settings))
        .route("/settings/space/{space}", get(settings_scoped::get_space_settings).patch(settings_scoped::patch_space_settings))
        .route("/themes", post(themes::create))
        .route("/themes/{name}", axum::routing::delete(themes::delete))
        .route("/themes/{name}/files/{*path}", axum::routing::put(themes::update_file))
        .route("/themes/{name}/cards/{key}", axum::routing::put(themes::put_card).delete(themes::delete_card))
        // Live preview of an in-progress card (the editor POSTs {key, spec, css}).
        // Admin-gated in-handler; renders unsaved edits, unlike the GET catalog tile.
        .route("/themes/{name}/card-preview", post(themes::card_preview))
        .route("/themes/{name}/sections/{key}", axum::routing::put(themes::put_section).delete(themes::delete_section))
        // Live preview of an in-progress section (the editor POSTs {key, spec, css}).
        // Admin-gated in-handler; the same restrictive CSP as the card-preview.
        .route("/themes/{name}/section-preview", post(themes::section_preview))
        // Live preview of a hero section's props: renders the real partial with
        // sample items and returns the bare fragment for the portal editor.
        // Auth-gated (editor feature, sample data only — not Admin).
        .route("/themes/{name}/hero-preview", post(themes::hero_preview))
        .route("/themes/{name}/tokens", axum::routing::put(themes::put_tokens))
        .route("/themes/{name}/structure", axum::routing::put(themes::put_structure))
        .route("/themes/{name}/background", axum::routing::put(themes::put_background))
        .route("/themes/{name}/decoration", axum::routing::put(themes::put_decoration))
        .route(
            "/themes/{name}/fonts",
            post(themes::upload_font).layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route("/themes/{name}/fonts/{filename}", axum::routing::delete(themes::delete_font))
        // All scopes' token overrides for a theme — the customization-map audit
        // surface (admin-gated in-handler).
        .route("/themes/{name}/overrides", get(themes::get_overrides))
        // Export a theme directory as a downloadable zip (admin-gated in-handler).
        .route("/themes/{name}/export", get(themes::export))
        // Import a theme from an uploaded zip. 10 MB body cap (zip-bomb defense
        // continues inside the handler: uncompressed-size + entry-count caps).
        .route(
            "/themes/import",
            post(themes::import).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        // CSS-extension addon management (admin-gated in-handler) — drives the
        // /admin/addons editor.
        .route("/addon-slots", get(addons::list_slots))
        .route("/addons", get(addons::list_addon_types))
        .route("/addon-preview", post(addons::preview_addons))
        .route(
            "/addon-placements",
            get(addons::list_placements)
                .put(addons::put_placement)
                .delete(addons::delete_placement),
        )
        .route(
            "/trash/{space}/{category}/{slug}",
            post(trash::restore).delete(trash::destroy),
        )
        .route("/trash", get(trash::list))
        .route("/git/status", get(git_handler::get_status))
        .route(
            "/git/history/{space}/{category}/{slug}",
            get(git_handler::get_history),
        )
        .route(
            "/git/version/{commit_id}/{space}/{category}/{slug}",
            get(git_handler::get_version),
        )
        .route(
            "/git/diff/{commit_id}/{space}/{category}/{slug}",
            get(git_handler::get_diff),
        )
        .route("/build", post(build_handler::trigger_build))
        .route("/preview", post(build_handler::preview))
        .route("/git/restore", post(git_handler::restore))
        .route("/git/sync", post(git_handler::trigger_sync))
        .route("/git/config", get(git_handler::get_config).put(git_handler::update_config))
        .route("/lib/{name}", axum::routing::put(lib_handler::update).delete(lib_handler::delete))
        .route("/bundles/{slug}/freeze", axum::routing::put(bundles::freeze_bundle))
        .route("/media/config", get(media_config::get_config).put(media_config::update_config).delete(media_config::delete_backend))
        .route("/components/{name}/config", axum::routing::put(components::update_config))
        .route("/layout", axum::routing::put(layout::update_layout))
        .route("/home-sections", axum::routing::put(home_sections::update_home_sections))
        .route("/home-sections/preview", post(home_sections::preview_home))
        .route("/home-sections/render", post(home_sections::render_home_endpoint))
        .route("/portal/config", axum::routing::put(home_sections::update_portal_config))
        .route("/theme-assignments", axum::routing::put(theme_assignments_handler::set_assignment))
        .route("/theme-assignments/{scope}", axum::routing::delete(theme_assignments_handler::delete_assignment))
        .route("/theme-configs/{scope}/{key}", axum::routing::put(theme_configs_handler::set_config))
        .route("/profile", axum::routing::patch(profile_handler::update_profile))
        .route("/admin/settings/export",        get(settings::export_settings))
        .route("/admin/settings/import",        post(settings::import_settings))
        .route("/admin/audit",                  get(audit_handler::list))
        .route("/admin/audit/user/{id}",        get(audit_handler::list_for_user))
        .route("/admin/audit/resource",         get(audit_handler::list_for_resource))
        .route("/admin/invitations",            get(invitations_handler::list).post(invitations_handler::create))
        .route("/admin/invitations/expired",    axum::routing::delete(invitations_handler::purge_expired))
        .route("/admin/invitations/update",         post(invitations_handler::update_invitation))
        .route("/admin/invitations/{token_hash}", axum::routing::delete(invitations_handler::revoke))
        .route("/admin/invitation-themes",      get(invitations_handler::list_themes))
        // Git remotes (named per-space content push targets) — admin only.
        .route("/admin/git-remotes",                 get(git_remotes_handler::list).post(git_remotes_handler::create))
        .route("/admin/git-remotes/status",          get(git_remotes_handler::status))
        .route("/admin/git-remotes/{codename}",      axum::routing::put(git_remotes_handler::update).delete(git_remotes_handler::delete))
        .route("/admin/git-remotes/{codename}/sync", post(git_remotes_handler::sync))
        .route("/admin/stats",                  get(stats::get_stats))
        .route("/admin/baitai/jobs",             get(baitai_admin_handler::list_jobs))
        .route("/admin/baitai/jobs/{id}/retry",  post(baitai_admin_handler::retry_job))
        .route("/admin/baitai/jobs/{id}/cancel", post(baitai_admin_handler::cancel_job))
        .route("/admin/baitai/render",           post(baitai_admin_handler::render_job))
        .route("/admin/encoding/catalog", get(encoding_handler::get_catalog))
        .route("/admin/encoding/presets", post(encoding_handler::create_preset))
        .route("/admin/encoding/presets/{id}", axum::routing::put(encoding_handler::update_preset).delete(encoding_handler::delete_preset))
        .route("/admin/encoding/defaults", axum::routing::put(encoding_handler::set_default))
        .route("/admin/encoding/submit", post(encoding_handler::submit))
        .route("/admin/baitai/jobs/{id}/output/{format}", get(baitai_admin_handler::get_output))
        .route("/admin/baitai/events",           get(baitai_admin_handler::events))
        .route("/admin/media",                  get(media::list_admin))
        .route("/admin/media/bulk-delete",       post(media::bulk_delete))
        .route("/admin/media/bulk-move",         post(media::bulk_move))
        .route("/admin/media/move",              post(media::move_file))
        .route("/admin/media/migrate",            post(media::migrate))
        .route("/admin/media/download-zip",      post(media::download_zip))
        .route("/admin/media/usage/{*filename}", get(media::usage))
        .route("/admin/remixes",              post(remix_handler::create))
        .route("/admin/remixes/by-file/{*filename}", get(remix_handler::list_for_file))
        .route("/admin/remixes/{id}",
            get(remix_handler::get_one)
            .put(remix_handler::update)
            .delete(remix_handler::delete))
        .route("/admin/remixes/{id}/usage",   get(remix_handler::usage))
        .route("/admin/honeypot",             get(honeypot_handler::list))
        .route("/admin/honeypot/{ip}",        axum::routing::delete(honeypot_handler::unblock))
        .route("/admin/firewall",             get(firewall_handler::get_status))
        .route("/admin/firewall/allowlist",   get(firewall_handler::list_allowlist).post(firewall_handler::add_allowlist))
        .route("/admin/firewall/allowlist/{ip}", axum::routing::delete(firewall_handler::remove_allowlist))
        .route("/admin/firewall/blocklist",   get(firewall_handler::list_blocklist).post(firewall_handler::add_blocklist))
        .route("/admin/firewall/blocklist/{ip}", axum::routing::delete(firewall_handler::remove_blocklist))
        .route("/admin/firewall/log",            get(firewall_handler::get_connection_log))
        .route("/admin/firewall/move-to-allow",  post(firewall_handler::move_to_allow))
        .route("/admin/crawlers/robots-preview", get(crawlers_handler::robots_preview))
        .route("/admin/crawlers/observation", get(crawlers_handler::observation_status))
        .route("/admin/crawlers/canary/verify",  post(crawlers_handler::canary_verify))
        .route("/admin/pages",                  get(pages_handler::list).post(pages_handler::create))
        .route("/admin/pages/templates",        get(pages_handler::list_templates))
        .route("/admin/pages/{slug}",
            get(pages_handler::get_one)
            .put(pages_handler::update)
            .delete(pages_handler::delete))
        .route("/auth/password",                 axum::routing::put(password_handler::change_password_handler))
        .route("/admin/users",                  get(users_handler::list))
        .route("/admin/users/{id}/role",        axum::routing::patch(users_handler::update_role))
        .route("/admin/users/{id}/permissions", get(permissions_handler::list_for_user))
        .route("/admin/users/{id}/reset_password", axum::routing::put(password_handler::reset_password_handler))
        .route("/admin/users/{id}",             axum::routing::delete(users_handler::delete))
        // Caller's own per-space role (any authenticated user, not admin-only)
        .route(
            "/spaces/{space}/permissions/me",
            get(space_role_handler::get_my_permission),
        )
        .route("/admin/spaces/{space}/permissions",
               get(permissions_handler::list_for_space))
        .route("/admin/spaces/{space}/permissions/{user_id}",
               axum::routing::put(permissions_handler::set)
               .delete(permissions_handler::delete))
        // Per-space invite delegation ceiling — instance admin ONLY (enforced
        // by enforce_policy via the Admin classification in policy.rs; unlike
        // the permissions routes above, a space-admin of this space cannot
        // self-escalate their own ceiling). Governs the highest per-space
        // role a space-admin may grant, via a direct permission PUT
        // (permissions_handler::check_role_ceiling) or an invite token
        // (invitations_handler::create_for_space) — both share this ceiling.
        .route("/admin/spaces", get(space_customization_policy_handler::list_admin_spaces))
        .route("/admin/spaces/{space}/invite-policy",
               get(space_invite_policy_handler::get_invite_policy)
               .put(space_invite_policy_handler::set_invite_policy))
        .route("/admin/spaces/{space}/customization-policy",
               get(space_customization_policy_handler::get_customization_policy)
               .put(space_customization_policy_handler::set_customization_policy))
        // Space members — list (share suggestions, writers) + invite-by-username
        // (space-admin). The handlers gate themselves per-space.
        .route("/spaces/{space}/members",
               get(permissions_handler::list_members)
               .post(permissions_handler::invite_member))
        // Space-scoped invitations — space-admin of this space (or instance
        // admin). The handlers enforce require_space_admin + the trust model
        // (forced scope, role ceiling, caps); this layer only needs Auth.
        .route("/spaces/{space}/invitations",
               get(invitations_handler::list_for_space)
               .post(invitations_handler::create_for_space))
        .route("/spaces/{space}/invitations/{token_hash}",
               axum::routing::delete(invitations_handler::revoke_for_space))
        // Per-space media — readable-scoped contributor listing (the
        // non-admin counterpart to GET /admin/media?space=). The handler
        // gates on require_space_read (404 for unreadable private spaces).
        .route("/spaces/{space}/media", get(media::list_for_space))
        // Post access control
        .route("/admin/posts/{space}/{category}/{slug}/access",
            get(post_access_handler::list_access).post(post_access_handler::grant_access))
        .route("/admin/posts/{space}/{category}/{slug}/access/{user_id}",
            axum::routing::delete(post_access_handler::revoke_access))
        .route("/admin/posts/{space}/{category}/{slug}/share",
            post(post_access_handler::create_share_link))
        .route("/admin/posts/{space}/{category}/{slug}/share/revoke",
            post(post_access_handler::revoke_share_links))
        // Author-driven draft sharing (post_shares; author-gated per-handler)
        .route("/spaces/{space}/{category}/posts/{slug}/shares",
            get(post_shares_handler::list_shares).post(post_shares_handler::add_share))
        .route("/spaces/{space}/{category}/posts/{slug}/shares/{username}",
            axum::routing::delete(post_shares_handler::remove_share))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/auth/passkey/register/start",  post(webauthn_handler::register_start))
        .route("/auth/passkey/register/finish", post(webauthn_handler::register_finish))
        .route("/auth/passkeys",                get(webauthn_handler::list_passkeys))
        .route("/auth/passkeys/{id}",           axum::routing::delete(webauthn_handler::delete_passkey))
        .route("/auth/tokens",                  get(api_tokens_handler::list).post(api_tokens_handler::create))
        .route("/auth/tokens/{id}",             axum::routing::delete(api_tokens_handler::delete))
        // Issues a short-lived single-use ticket for the LSP WebSocket URL.
        // Prevents the session token from appearing in proxy logs / browser history.
        .route("/auth/lsp-ticket", post(auth::lsp_ticket))
        // Diagnostic: report whether the tinymist binary is resolvable.
        // Surfaced in the admin Content settings UI so operators can see the
        // resolved path without dropping to a terminal.
        .route("/lsp/status", get(lsp::lsp_status))
        // Store preview HTML and return a single-use token for the theme editor iframe.
        .route("/preview/html", post(preview_handler::store_preview))
        .route("/auth/totp/status",        get(totp_handler::status))
        .route("/auth/totp/setup/start",   post(totp_handler::setup_start))
        .route("/auth/totp/setup/confirm", post(totp_handler::setup_confirm))
        .route("/auth/totp",               axum::routing::delete(totp_handler::delete_totp))
        .layer(middleware::from_fn_with_state(state.clone(), enforce_policy))
        .layer(middleware::from_fn_with_state(state.clone(), auth_middleware))
        // Write tier: 60/min per IP, restricted to mutation methods only.
        // The `methods()` filter on the GovernorConfig means GET/HEAD/OPTIONS
        // pass through without counting toward the burst.
        .layer(GovernorLayer::new(write_governor.clone()));

    // These sub-routers are merged OUTSIDE `protected`, so the `enforce_policy`
    // + `auth_middleware` layers above do NOT apply to them — each authenticates
    // by its own mechanism. Because their routes live in other files, the
    // `all_routes_covered` scan of `fn router()` cannot see them; every route
    // here MUST therefore be declared on `policy::OTHER_AUTHED_ROUTES` (enforced
    // by the `auth_enforcement` tests) so nothing lands silently ungoverned.
    public
        .merge(protected)
        .merge(baitai_handler::baitai_routes(state.clone()))
        .merge(baitai_control_handler::baitai_control_routes(state.clone()))
        // Byte plane: capability-authenticated media GET/PUT. No auth layer — the
        // signed cap in the path IS the authorization (presigned-URL pattern).
        .merge(media_cap_handler::media_cap_routes())
        // Unknown paths and wrong-method requests both return the same 401 as
        // missing-token requests on protected routes. Without this, an attacker
        // can probe `/api/admin/foo` (returns 401 from the auth middleware on
        // a real-but-unauthorized protected path) vs `/api/totally-fake`
        // (returns 404 from axum's default fallback) to map the public/protected
        // partition without ever authenticating. Same response everywhere closes
        // the oracle; resource-not-found 404s from inside handlers are
        // unaffected (those still return 404).
        .fallback(|| async { unauthorized_response() })
        .method_not_allowed_fallback(|| async { unauthorized_response() })
        // 2 MB default body limit (media upload overrides to 55 MB above)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        // NOTE: the ClientIp injection + firewall + reputation and the general
        // per-IP rate limit are NOT applied here — they wrap the whole app via
        // `apply_global_limits` (serve.rs) so they cover the public reader site
        // and /media, not only /api. The auth-tier and write-tier governors above
        // stay route-scoped.
        .with_state(state)
}

/// Wrap the WHOLE application (not just `/api`) with the global network
/// controls: ClientIp injection + the IP firewall + reputation check, plus the
/// general per-IP rate limit. `serve.rs` applies this to the outer app so a
/// blocklisted, geo-blocked, or rate-limited IP is denied the public reader site
/// and `/media` too — matching an operator's intent when they block an IP or a
/// country ("deny my site", not "deny /api"). The general governor sits
/// outermost (rate limit first), then the firewall, then the routes.
pub(crate) fn apply_global_limits(app: Router, state: ApiState) -> Router {
    let general_governor = std::sync::Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(RealClientIp)
            .per_millisecond(100)   // 10 tokens/sec replenish
            .burst_size(effective_burst(state.dev_mode, GENERAL_BURST))
            .finish()
            .expect("governor general config: non-zero quota"),
    );
    app
        // ClientIp injection + firewall + reputation (inner of the two).
        .layer(middleware::from_fn_with_state(state, rate_limit_middleware))
        // General per-IP rate limit, outermost so it sees every request first.
        .layer(GovernorLayer::new(general_governor))
}

#[derive(Debug)]
pub struct ApiError(StatusCode, String);

impl ApiError {
    /// Status-code accessor — used only by tests to assert error responses.
    #[cfg(test)]
    pub fn status(&self) -> StatusCode {
        self.0
    }

    pub fn not_found(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::NOT_FOUND, msg.to_string())
    }

    pub fn conflict(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::CONFLICT, msg.to_string())
    }

    pub fn forbidden(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::FORBIDDEN, msg.to_string())
    }

    pub fn bad_request(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::BAD_REQUEST, msg.to_string())
    }

    pub fn internal(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, msg.to_string())
    }

    pub fn gateway_timeout(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::GATEWAY_TIMEOUT, msg.to_string())
    }

    pub fn too_many_requests() -> Self {
        ApiError(StatusCode::TOO_MANY_REQUESTS, "too many requests, try again later".to_string())
    }

    pub fn service_unavailable(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::SERVICE_UNAVAILABLE, msg.to_string())
    }

    /// Convert a portable `AuthError` to the framework-specific `ApiError`
    /// with the appropriate HTTP status code.
    pub fn from_auth(e: auth_core::AuthError) -> Self {
        match e {
            auth_core::AuthError::InvalidCredentials =>
                ApiError(StatusCode::UNAUTHORIZED, e.to_string()),
            auth_core::AuthError::InsufficientRole(_) =>
                ApiError(StatusCode::FORBIDDEN, e.to_string()),
            auth_core::AuthError::Validation(_) =>
                ApiError(StatusCode::BAD_REQUEST, e.to_string()),
            auth_core::AuthError::Internal(_) =>
                ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }

    pub fn payload_too_large(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::PAYLOAD_TOO_LARGE, msg.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (
            self.0,
            serde_json::json!({ "error": self.1 }).to_string(),
        )
            .into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(err: E) -> Self {
        let err = err.into();
        // Log full error (with paths) server-side for debugging
        tracing::error!("API error: {:#}", err);
        // Return generic message — never leak internal paths to clients
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    }
}

/// Require the caller to have the `admin` role.
///
/// Call this at the top of any handler that should be restricted to admins
/// (site settings, theme management, user management, etc.).  Returns
/// `403 Forbidden` for non-admins; the caller propagates it with `?`.
pub(crate) fn require_admin(user: &auth::AuthUser) -> Result<(), ApiError> {
    auth_core::require_admin(user).map_err(ApiError::from_auth)
}

/// Require at least `author` role — rejects `viewer`.
pub(crate) fn require_content_creator(user: &auth::AuthUser) -> Result<(), ApiError> {
    auth_core::require_content_creator(user).map_err(ApiError::from_auth)
}

/// Require ownership or system-admin role (a per-space `editor` role does
/// not pass — see `sakka_auth::require_owner_or_admin`).
pub(crate) fn require_owner_or_admin(
    user: &auth::AuthUser,
    author_id: Option<i64>,
) -> Result<(), ApiError> {
    auth_core::require_owner_or_admin(user, author_id).map_err(ApiError::from_auth)
}

/// Enforce space-level write permission for the calling user.
///
/// Loads the user's `space_permissions` rows from the DB and delegates to
/// `db::permissions::can_write_to_space`.  Write access requires an explicit
/// per-space role (`author` / `editor` / `space-admin`) in the requested space.
/// A system admin does NOT auto-pass — per the model they need an explicit
/// per-space role too (space creators are auto-granted `space-admin`).
pub(crate) async fn require_space_write(
    pool:       &sakka_db::Pool,
    user:       &auth::AuthUser,
    space_slug: &str,
) -> Result<(), ApiError> {
    let perms = sakka_db::permissions::list_for_user(pool, user.id).await?;
    if sakka_db::permissions::can_write_to_space(&user.role, &perms, space_slug) {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "no write access to space '{space_slug}'"
        )))
    }
}

/// Enforce that the caller may use a space-agnostic authoring tool — currently
/// the Typst preview compiler, which takes a raw body with no single space to
/// scope against. System admins always qualify; any other user must hold a
/// write role (`author` / `editor` / `space-admin`) in at least one space. A
/// pure reader, or a user invited to nothing, is rejected.
pub(crate) async fn require_any_space_writer(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
) -> Result<(), ApiError> {
    if user.role == "admin"
        || sakka_db::permissions::has_any_write_role(pool, user.id).await?
    {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "requires an author role in at least one space".to_string(),
        ))
    }
}

/// Enforce that the caller may administer a space's membership: a system admin
/// (manages any space), or a per-space `space-admin` of THIS space. Editors and
/// below cannot manage roles. Space-admins can only ever set per-space roles —
/// the system tier is untouchable from here — and only within their own space.
pub(crate) async fn require_space_admin(
    pool:       &sakka_db::Pool,
    user:       &auth::AuthUser,
    space_slug: &str,
) -> Result<(), ApiError> {
    if user.role == "admin"
        || sakka_db::permissions::has_space_admin_role(pool, user.id, space_slug).await?
    {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "requires space-admin of '{space_slug}'"
        )))
    }
}

/// Validate that a string is a plausible media filename (e.g. `photo.jpg`
/// or `space/photo.jpg`).  Rejects empty strings, path traversal, null
/// bytes, and values that lack a file extension — which catches emoji,
/// random unicode, and other non-path data that would produce broken
/// `/media/…` URLs and potential injection vectors.
///
/// Delegates the character-level check to
/// `settings_manifest::is_safe_media_filename` — the settings manifest's
/// `cover`/`cover_video` (space scope) validate hook needs the identical
/// check, and that module is deliberately dependency-free (no axum/
/// `ApiError`), so the pure predicate lives there and this is a thin
/// `ApiError`-flavored wrapper around it rather than two independently
/// -maintained copies of a path-traversal check.
pub(crate) fn validate_media_filename(s: &str) -> Result<(), ApiError> {
    if !settings_manifest::is_safe_media_filename(s) {
        return Err(ApiError::bad_request(format!(
            "Invalid media filename: '{s}'"
        )));
    }
    Ok(())
}

/// A card/section style key is a CSS class fragment and a TOML key — restrict to
/// a safe identifier so it can't break either surface or escape the theme dir.
/// Used for both `[cards.<key>]` and `[sections.<key>]`.
pub(crate) fn validate_style_key(s: &str) -> Result<(), ApiError> {
    if s.is_empty()
        || s.len() > 64
        || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::bad_request(format!("Invalid style key: '{s}'")));
    }
    Ok(())
}

/// Reject path segments that could escape the content directory.
pub(crate) fn validate_slug(s: &str) -> Result<(), ApiError> {
    if s.is_empty()
        || s == "."
        || s == ".."
        || s.contains('/')
        || s.contains('\\')
        || s.contains('\0')
    {
        return Err(ApiError::bad_request(format!(
            "Invalid path segment: '{}'",
            s
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── firewall loopback bypass (F4) ─────────────────────────────────

    #[test]
    fn loopback_bypass_requires_genuine_local_peer() {
        use std::net::IpAddr;
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let lo6: IpAddr = "::1".parse().unwrap();
        let proxy: IpAddr = "10.0.0.1".parse().unwrap();
        let remote: IpAddr = "203.0.113.9".parse().unwrap();

        // Direct localhost — both peer and resolved are loopback → bypass.
        assert!(is_local_bypass(lo, lo));
        assert!(is_local_bypass(lo6, lo6));
        // A trusted-range peer forging XFF:127.0.0.1 resolves to loopback, but the
        // peer is not loopback → NO bypass (the spoof the fix closes).
        assert!(!is_local_bypass(proxy, lo));
        // A loopback reverse proxy forwarding a remote client: peer loopback,
        // resolved remote → NO bypass.
        assert!(!is_local_bypass(lo, remote));
        // A direct remote client → no bypass.
        assert!(!is_local_bypass(remote, remote));
    }

    /// The firewall must gate the PUBLIC surface (reader + /media), not only
    /// /api — `apply_global_limits` wraps the whole app. A blocklisted IP is
    /// denied /media; a non-blocklisted IP is served.
    #[tokio::test]
    async fn firewall_gates_the_public_surface_not_just_api() {
        use axum::body::Body;
        use axum::extract::ConnectInfo;
        use axum::http::Request;
        use axum::routing::get;
        use std::net::SocketAddr;
        use tower::ServiceExt; // oneshot

        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::init_in_memory().await.unwrap();
        let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);

        // Seed the firewall cache to block 9.9.9.9.
        *state.firewall_cache.write().await =
            sakka_db::firewall::FirewallSnapshot::from_lists(&[], &["9.9.9.9".to_string()]);

        // Outer-app shape: a public /media route + an /api route, wrapped by the
        // global limits exactly as serve.rs wraps the real app.
        let app = apply_global_limits(
            Router::new()
                .route("/media/{*path}", get(|| async { "media-bytes" }))
                .route("/api/ping", get(|| async { "pong" })),
            state.clone(),
        );

        let get_from = |path: &'static str, ip: &'static str| {
            let app = app.clone();
            async move {
                let req = Request::builder()
                    .uri(path)
                    .extension(ConnectInfo(format!("{ip}:40000").parse::<SocketAddr>().unwrap()))
                    .body(Body::empty())
                    .unwrap();
                app.oneshot(req).await.unwrap().status()
            }
        };

        // The blocklisted IP is denied the PUBLIC /media surface, not just /api.
        assert_eq!(get_from("/media/x.png", "9.9.9.9").await, StatusCode::FORBIDDEN);
        // A non-blocklisted IP is served /media.
        assert_eq!(get_from("/media/x.png", "1.2.3.4").await, StatusCode::OK);
    }

    // ── validate_slug ─────────────────────────────────────────────────

    #[test]
    fn slug_accepts_normal_values() {
        assert!(validate_slug("hello-world").is_ok());
        assert!(validate_slug("post_123").is_ok());
        assert!(validate_slug("café").is_ok());
    }

    #[test]
    fn slug_rejects_empty() {
        assert!(validate_slug("").is_err());
    }

    #[test]
    fn slug_rejects_dot_traversal() {
        assert!(validate_slug(".").is_err());
        assert!(validate_slug("..").is_err());
    }

    #[test]
    fn slug_rejects_slashes() {
        assert!(validate_slug("a/b").is_err());
        assert!(validate_slug("a\\b").is_err());
        assert!(validate_slug("../etc/passwd").is_err());
    }

    #[test]
    fn slug_rejects_null_bytes() {
        assert!(validate_slug("hello\0world").is_err());
    }

    // ── RBAC checks ───────────────────────────────────────────────────

    fn user(role: &str) -> auth::AuthUser {
        auth::AuthUser { id: 1, username: "test".into(), role: role.into() }
    }

    #[test]
    fn require_admin_accepts_admin() {
        assert!(require_admin(&user("admin")).is_ok());
    }

    #[test]
    fn require_admin_rejects_non_admin() {
        assert!(require_admin(&user("user")).is_err());
        assert!(require_admin(&user("editor")).is_err());
        assert!(require_admin(&user("author")).is_err());
        assert!(require_admin(&user("viewer")).is_err());
    }

    #[test]
    fn require_owner_or_admin_admin_always_passes() {
        assert!(require_owner_or_admin(&user("admin"), None).is_ok());
        assert!(require_owner_or_admin(&user("admin"), Some(999)).is_ok());
    }

    #[test]
    fn require_owner_or_admin_author_own_post() {
        let u = auth::AuthUser { id: 42, username: "author1".into(), role: "author".into() };
        assert!(require_owner_or_admin(&u, Some(42)).is_ok());
    }

    #[test]
    fn require_owner_or_admin_author_other_post() {
        let u = auth::AuthUser { id: 42, username: "author1".into(), role: "author".into() };
        assert!(require_owner_or_admin(&u, Some(99)).is_err());
    }

    #[test]
    fn require_owner_or_admin_author_legacy_post() {
        // Legacy posts have author_id = None — only system admins can touch them
        let u = auth::AuthUser { id: 42, username: "author1".into(), role: "author".into() };
        assert!(require_owner_or_admin(&u, None).is_err());
    }

    // ── Regression tests ──────────────────────────────────────────────

    // Regression: fix(engine) security hardening — reject '..' in paths
    #[test]
    fn validate_slug_rejects_dotdot() {
        assert!(validate_slug("..").is_err());
        assert!(validate_slug(".").is_err());
    }

    // Regression: fix(engine) reject path separators in slugs
    #[test]
    fn validate_slug_rejects_slashes() {
        assert!(validate_slug("foo/bar").is_err());
        assert!(validate_slug("foo\\bar").is_err());
        assert!(validate_slug("../etc/passwd").is_err());
    }

    // Regression: fix(engine) reject null bytes in slugs
    #[test]
    fn validate_slug_rejects_null_bytes() {
        assert!(validate_slug("foo\0bar").is_err());
    }

    // Regression: fix(engine) reject empty slugs
    #[test]
    fn validate_slug_rejects_empty() {
        assert!(validate_slug("").is_err());
    }

    // Regression: fix(engine) RBAC — require_admin blocks non-admin roles
    #[test]
    fn require_admin_rejects_all_non_admin_roles() {
        for role in &["editor", "author", "viewer", "moderator"] {
            assert!(require_admin(&user(role)).is_err(), "should reject {role}");
        }
    }

    // Regression: fix(engine) RBAC — admin role always accepted
    #[test]
    fn regression_admin_role_accepted() {
        assert!(require_admin(&user("admin")).is_ok());
    }

    // ── RBAC handler structural regression tests ───────────────────────
    // Written 2026-04-02 to catch RBAC gaps found in deep security audit.
    // These verify handler source contains required role checks.

    // Regression: fix(engine) public settings must not leak secret keys
    #[test]
    fn regression_settings_filters_secrets() {
        let src = include_str!("settings.rs");
        assert!(
            src.contains("filter_secret_keys") || src.contains("SECRET_KEY_PREFIXES"),
            "settings.rs get_settings must filter secret keys from runtime_settings"
        );
    }

    // Regression: firewall endpoints must be admin-only. Enforcement moved from
    // in-handler require_admin to the enforce_policy middleware (the calls were
    // removed once the table became the runtime gate). Behavioral denial is proven
    // by admin_routes_reject_viewer/_author; this guards the classification.
    #[test]
    fn regression_firewall_handlers_require_admin() {
        use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
        let routes: Vec<_> = ROUTE_POLICIES
            .iter()
            .filter(|p| p.path.starts_with("/admin/firewall"))
            .collect();
        assert!(!routes.is_empty(), "no /admin/firewall routes in ROUTE_POLICIES");
        for p in routes {
            assert_eq!(p.auth, AuthLevel::Admin, "{} {} must be Admin", p.method, p.path);
        }
    }

    // Regression: stats endpoint must be admin-only (now via the policy table).
    #[test]
    fn regression_stats_handler_requires_admin() {
        use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
        let p = ROUTE_POLICIES
            .iter()
            .find(|p| p.path == "/admin/stats" && p.method == axum::http::Method::GET)
            .expect("GET /admin/stats must be in ROUTE_POLICIES");
        assert_eq!(p.auth, AuthLevel::Admin, "GET /admin/stats must be Admin");
    }

    // Regression: trash list must be admin-only (now via the policy table).
    #[test]
    fn regression_trash_list_requires_role_check() {
        use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
        let p = ROUTE_POLICIES
            .iter()
            .find(|p| p.path == "/trash" && p.method == axum::http::Method::GET)
            .expect("GET /trash must be in ROUTE_POLICIES");
        assert_eq!(p.auth, AuthLevel::Admin, "GET /trash must be Admin");
    }

    // Regression: git config read must be admin-only (now via the policy table).
    #[test]
    fn regression_git_config_read_requires_admin() {
        use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
        let p = ROUTE_POLICIES
            .iter()
            .find(|p| p.path == "/git/config" && p.method == axum::http::Method::GET)
            .expect("GET /git/config must be in ROUTE_POLICIES");
        assert_eq!(p.auth, AuthLevel::Admin, "GET /git/config must be Admin");
    }

    // Regression: fix(engine) RBAC — post create must reject viewers
    #[test]
    fn regression_post_create_rejects_viewer() {
        let src = include_str!("posts.rs");
        let pc = src.find("pub async fn create").expect("create handler must exist");
        let next = src[pc + 1..].find("pub async fn").map_or(src.len(), |p| p + pc + 1);
        let body = &src[pc..next];
        assert!(
            body.contains("require_content_creator") || body.contains("require_author"),
            "posts.rs create must check minimum role (not just space permissions)"
        );
    }

    // Regression: fix(engine) RBAC — media upload must reject viewers
    #[test]
    fn regression_media_upload_rejects_viewer() {
        let src = include_str!("media/mod.rs");
        let up = src.find("pub async fn upload").expect("upload handler must exist");
        let next = src[up + 1..].find("pub async fn").map_or(src.len(), |p| p + up + 1);
        let body = &src[up..next];
        assert!(
            body.contains("require_content_creator") || body.contains("require_author"),
            "media upload must check minimum role"
        );
    }

    // ── validate_media_filename ─────────────────────────────────────────

    #[test]
    fn media_filename_accepts_valid_paths() {
        assert!(validate_media_filename("photo.jpg").is_ok());
        assert!(validate_media_filename("space/cover.png").is_ok());
        assert!(validate_media_filename("icons/cat-icon.svg").is_ok());
        assert!(validate_media_filename("my file.webp").is_ok());
    }

    #[test]
    fn media_filename_rejects_emoji() {
        assert!(validate_media_filename("\u{1f4da}").is_err()); // 📚
        assert!(validate_media_filename("\u{1f4dd}").is_err()); // 📝
        assert!(validate_media_filename("\u{2705}").is_err());  // ✅
    }

    #[test]
    fn media_filename_rejects_no_extension() {
        assert!(validate_media_filename("noextension").is_err());
        assert!(validate_media_filename("justtext").is_err());
    }

    #[test]
    fn media_filename_rejects_traversal() {
        assert!(validate_media_filename("../etc/passwd.txt").is_err());
        assert!(validate_media_filename("..\\windows\\system.ini").is_err());
        assert!(validate_media_filename("/etc/shadow.bak").is_err());
    }

    #[test]
    fn media_filename_rejects_null_and_empty() {
        assert!(validate_media_filename("").is_err());
        assert!(validate_media_filename("file\0.jpg").is_err());
    }

    #[test]
    fn media_filename_rejects_non_ascii_graphic() {
        // Non-ASCII bytes (emoji, CJK, etc.) are rejected
        assert!(validate_media_filename("ファイル.jpg").is_err());
    }

    // ── Global API token: browser UA rejection ────────────────────────

    mod global_token_ua {
        use super::*;
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use axum::routing::get;
        use axum::Router;
        use tempfile::TempDir;
        use tower::ServiceExt; // for oneshot

        const RAW_TOKEN: &str = "test-global-token-abc123";

        async fn make_state_with_global_token(tmp: &std::path::Path) -> Arc<AppState> {
            let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
            let hash = auth::hash_password(RAW_TOKEN).expect("hash password");
            Arc::new(AppState {
                api_token_hash: Some(hash),
                ..crate::serve::test_app_state(tmp, pool.clone()).await
            })
        }

        /// Build a minimal app with auth middleware protecting a single endpoint.
        fn app(state: Arc<AppState>) -> Router {
            Router::new()
                .route("/test", get(|| async { "ok" }))
                .layer(axum::middleware::from_fn_with_state(
                    state.clone(),
                    auth_middleware,
                ))
                .with_state(state)
        }

        /// Regression: global API token must be rejected when User-Agent is a browser.
        #[tokio::test]
        async fn global_token_rejected_with_browser_ua() {
            let tmp = TempDir::new().unwrap();
            let state = make_state_with_global_token(tmp.path()).await;
            let app = app(state);

            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/test")
                        .header("authorization", format!("Bearer {RAW_TOKEN}"))
                        .header("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        }

        /// Regression: global API token must succeed with a script User-Agent.
        #[tokio::test]
        async fn global_token_accepted_with_script_ua() {
            let tmp = TempDir::new().unwrap();
            let state = make_state_with_global_token(tmp.path()).await;
            let app = app(state);

            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/test")
                        .header("authorization", format!("Bearer {RAW_TOKEN}"))
                        .header("user-agent", "curl/8.0")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(resp.status(), StatusCode::OK);
        }

        /// Regression: global API token must succeed with no User-Agent header at all.
        #[tokio::test]
        async fn global_token_accepted_with_no_ua() {
            let tmp = TempDir::new().unwrap();
            let state = make_state_with_global_token(tmp.path()).await;
            let app = app(state);

            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/test")
                        .header("authorization", format!("Bearer {RAW_TOKEN}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(resp.status(), StatusCode::OK);
        }

        /// Wrong token must be rejected regardless of User-Agent.
        #[tokio::test]
        async fn wrong_global_token_rejected() {
            let tmp = TempDir::new().unwrap();
            let state = make_state_with_global_token(tmp.path()).await;
            let app = app(state);

            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/test")
                        .header("authorization", "Bearer wrong-token")
                        .header("user-agent", "curl/8.0")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        }
    }

    // ── M1/M2/M3 auth security regressions ─────────────────────────

    // Regression: fix(engine) OIDC callback must create mfa_pending token
    // when MAC requires MFA and TOTP is enrolled, instead of creating a
    // direct session that bypasses TOTP verification.
    #[test]
    fn regression_oidc_requires_totp_when_mac_mfa_required() {
        let src = include_str!("oidc.rs");
        let mac_check = src
            .find("MacDecision::Allow(MfaRequirement::Required)")
            .expect("MAC MfaRequirement::Required check must exist in OIDC callback");
        let section_end = (mac_check + 600).min(src.len());
        let section = &src[mac_check..section_end];
        assert!(
            section.contains("mfa_pending"),
            "OIDC callback must create mfa_pending token when MAC requires MFA"
        );
    }

    // Regression: fix(engine) passkey auth must create mfa_pending token
    // when MAC requires MFA and TOTP is enrolled, instead of issuing a
    // full session that bypasses TOTP verification.
    #[test]
    fn regression_passkey_requires_totp_when_mac_mfa_required() {
        let src = include_str!("webauthn_handler.rs");
        assert!(
            src.contains("MfaRequirement::Required"),
            "passkey auth must check MfaRequirement::Required (not just MacDecision::Deny)"
        );
        assert!(
            src.contains("mfa_pending"),
            "passkey auth must create mfa_pending token when MAC requires MFA"
        );
    }

    // Regression: fix(engine) TOTP code replay — same code must not be
    // accepted twice within its validity window.
    #[test]
    fn regression_totp_replay_protection() {
        let src = include_str!("totp_handler.rs");
        assert!(
            src.contains("USED_CODES"),
            "totp_handler.rs must track used codes for replay protection"
        );
        assert!(
            src.contains("TOTP code already used"),
            "totp_handler.rs must reject replayed TOTP codes"
        );
    }

    // Regression: fix(engine) TOTP delete must require password
    // re-authentication to prevent MFA downgrade via session theft.
    #[test]
    fn regression_totp_delete_requires_password() {
        let src = include_str!("totp_handler.rs");
        let delete_fn = src.find("pub async fn delete_totp").expect("delete_totp must exist");
        let next_fn = src[delete_fn + 1..]
            .find("pub async fn")
            .map_or(src.len(), |p| p + delete_fn + 1);
        let body = &src[delete_fn..next_fn];
        assert!(
            body.contains("verify_password") || body.contains("password"),
            "delete_totp must verify the current password before removing TOTP"
        );
    }

    // ── Property-based tests ─────────────────────────────────────────

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn validate_slug_never_panics(s in "\\PC*") {
                let _ = validate_slug(&s);
            }

            #[test]
            fn validate_slug_rejects_path_traversal(s in "\\PC*") {
                if s.contains('/') || s.contains('\\') || s.contains('\0')
                    || s.is_empty() || s == "." || s == ".."
                {
                    prop_assert!(validate_slug(&s).is_err());
                }
            }

            #[test]
            fn validate_slug_accepts_alphanumeric(s in "[a-zA-Z0-9_-]{1,50}") {
                prop_assert!(validate_slug(&s).is_ok());
            }

            // ── validate_media_filename property tests ───────────────

            #[test]
            fn validate_media_filename_never_panics(s in "\\PC*") {
                let _ = validate_media_filename(&s);
            }

            #[test]
            fn validate_media_filename_rejects_traversal(s in "\\PC*") {
                if s.contains("..") || s.starts_with('/') || s.contains('\\') || s.contains('\0') {
                    prop_assert!(validate_media_filename(&s).is_err());
                }
            }

            #[test]
            fn validate_media_filename_accepts_safe_names(
                name in "[a-zA-Z0-9_-]{1,20}",
                ext in "(jpg|png|svg|webp|gif|avif)"
            ) {
                let filename = format!("{name}.{ext}");
                prop_assert!(validate_media_filename(&filename).is_ok());
            }

            // ── RBAC property tests ─────────────────────────────────

            #[test]
            fn admin_always_passes_all_checks(
                author_id in proptest::option::of(0i64..1000),
            ) {
                let admin = user("admin");
                prop_assert!(require_admin(&admin).is_ok());
                prop_assert!(require_owner_or_admin(&admin, author_id).is_ok());
            }

            #[test]
            fn user_only_passes_own_post(
                own_id in 1i64..1000,
                other_id in 1001i64..2000,
            ) {
                let u = auth::AuthUser { id: own_id, username: "a".into(), role: "user".into() };
                prop_assert!(require_owner_or_admin(&u, Some(own_id)).is_ok());
                prop_assert!(require_owner_or_admin(&u, Some(other_id)).is_err());
                prop_assert!(require_owner_or_admin(&u, None).is_err());
            }

            // ── Space permission property tests ─────────────────────

            // After write-path RBAC fix: admin needs an explicit per-space role too.
            // Test: admin WITH a space-admin row on the target space → allowed.
            #[test]
            fn admin_with_space_role_can_write(
                space in "[a-z]{1,20}",
            ) {
                let perms = vec![sakka_db::permissions::SpacePermission {
                    user_id: 1, space_slug: space.clone(), role: "space-admin".into(),
                }];
                prop_assert!(sakka_db::permissions::can_write_to_space("admin", &perms, &space));
            }

            // After the write-path RBAC fix, empty permissions → denied for all roles.
            #[test]
            fn empty_perms_denies_write_access(
                role in "(admin|user)",
                space in "[a-z]{1,20}",
            ) {
                let perms: Vec<sakka_db::permissions::SpacePermission> = vec![];
                prop_assert!(!sakka_db::permissions::can_write_to_space(&role, &perms, &space));
            }

            #[test]
            fn user_denied_unlisted_space(
                allowed in "[a-z]{1,10}",
                denied in "[A-Z]{1,10}",
            ) {
                // allowed is lowercase, denied is uppercase — guaranteed different
                let perms = vec![sakka_db::permissions::SpacePermission {
                    user_id: 1, space_slug: allowed.clone(), role: "author".into(),
                }];
                prop_assert!(
                    sakka_db::permissions::can_write_to_space("user", &perms, &allowed),
                    "listed space must be allowed"
                );
                prop_assert!(
                    !sakka_db::permissions::can_write_to_space("user", &perms, &denied),
                    "unlisted space must be denied"
                );
            }

            #[test]
            fn can_write_never_panics(
                role in "\\PC{0,20}",
                space in "\\PC{0,30}",
                perm_slugs in proptest::collection::vec("\\PC{0,15}", 0..5),
            ) {
                let perms: Vec<sakka_db::permissions::SpacePermission> = perm_slugs.iter().map(|s| {
                    sakka_db::permissions::SpacePermission {
                        user_id: 1, space_slug: s.clone(), role: "author".into(),
                    }
                }).collect();
                let _ = sakka_db::permissions::can_write_to_space(&role, &perms, &space);
            }
        }
    }

    // --- Security regression tests ---

    /// Cookie-based auth must extract the session token from the Cookie
    /// header and resolve it to a valid user (dual-path middleware).
    #[test]
    fn security_cookie_token_extraction() {
        use axum::http::Request;

        // Build a request with a sakka_session cookie
        let req = Request::builder()
            .header("cookie", "other=foo; sakka_session=test-token-abc; bar=baz")
            .body(axum::body::Body::empty())
            .unwrap();

        let token = cookie_token(&req);
        assert_eq!(token.as_deref(), Some("test-token-abc"));
    }

    /// Cookie extraction must return None when no sakka_session cookie exists.
    #[test]
    fn security_cookie_token_missing() {
        use axum::http::Request;

        let req = Request::builder()
            .header("cookie", "other=foo; bar=baz")
            .body(axum::body::Body::empty())
            .unwrap();

        assert!(cookie_token(&req).is_none());
    }

    /// Cookie extraction must return None when no Cookie header exists.
    #[test]
    fn security_cookie_token_no_header() {
        use axum::http::Request;

        let req = Request::builder()
            .body(axum::body::Body::empty())
            .unwrap();

        assert!(cookie_token(&req).is_none());
    }

    // ── M4 regression: password reset must invalidate sessions ───

    /// The CLI `reset_password` must delete the user's sessions. This is a
    /// source-grep of the CLI path only; the HTTP change/reset handlers are
    /// covered by real behavioral tests in `password_handler::tests`
    /// (`change_password_revokes_all_db_sessions` /
    /// `reset_password_revokes_all_target_db_sessions`) — a source-grep can't
    /// catch the cache-only-no-op bug that a behavioral test does.
    #[test]
    fn regression_cli_reset_password_invalidates_sessions() {
        let src = include_str!("../commands.rs");
        let fn_start = src.find("fn reset_password").expect("reset_password must exist");
        // Scope to the function body (up to the next top-level fn)
        let fn_end = src[fn_start + 1..].find("\nfn ").or_else(|| src[fn_start + 1..].find("\npub fn "))
            .map_or(src.len(), |p| p + fn_start + 1);
        let body = &src[fn_start..fn_end];
        assert!(
            body.contains("delete_for_user"),
            "reset_password must call sessions::delete_for_user to invalidate existing sessions"
        );
    }

    // ── M10 regression: serve_media must canonicalize paths ──────

    /// serve_media must canonicalize file paths to prevent symlink
    /// escape out of the media directory.
    #[test]
    fn regression_serve_media_canonicalizes_paths() {
        let src = include_str!("../serve/handlers.rs");
        let fn_start = src.find("async fn serve_media").expect("serve_media must exist");
        let fn_end = src[fn_start + 1..].find("\nasync fn ").or_else(|| src[fn_start + 1..].find("\nfn "))
            .map_or(src.len(), |p| p + fn_start + 1);
        let body = &src[fn_start..fn_end];
        assert!(
            body.contains("canonicalize"),
            "serve_media must canonicalize paths to prevent symlink escape"
        );
    }

    // ── M12 regression: try_extract_auth must check cookies ─────

    /// try_extract_auth must check the session cookie (browser users),
    /// not only Bearer tokens (API clients).
    #[test]
    fn regression_try_extract_auth_checks_cookies() {
        let src = include_str!("posts.rs");
        let fn_start = src.find("async fn try_extract_auth").expect("try_extract_auth must exist");
        let fn_end = src[fn_start + 1..].find("\nasync fn ").or_else(|| src[fn_start + 1..].find("\nfn "))
            .map_or(src.len(), |p| p + fn_start + 1);
        let body = &src[fn_start..fn_end];
        assert!(
            body.contains("cookie") || body.contains("sakka_session"),
            "try_extract_auth must extract session tokens from cookies, not only Bearer"
        );
    }
}

#[cfg(test)]
mod auth_enforcement;
#[cfg(test)]
mod capability_matrix_test;
#[cfg(test)]
mod rbac_http_test;

#[cfg(test)]
mod local_identity_tests {
    use super::*;

    #[test]
    fn local_identity_combines_username_and_host() {
        assert_eq!(local_identity("alice", "my-sakka.example.com"),
                   "alice@my-sakka.example.com");
    }

    #[test]
    fn local_identity_lowercases_host_only() {
        // Local part is case-sensitive (some email systems care);
        // host part normalized to lowercase per RFC-ish convention.
        assert_eq!(local_identity("Alice", "MyInstance.Example.COM"),
                   "Alice@myinstance.example.com");
    }

    #[test]
    fn local_identity_uses_localhost_when_host_empty() {
        // Empty / unset config should not silently produce "alice@".
        assert_eq!(local_identity("alice", ""), "alice@localhost");
    }
}

#[cfg(all(test, feature = "sqlite"))]
mod crawler_http_tests;

#[cfg(all(test, feature = "sqlite"))]
mod crawler_observation_tests;

#[cfg(test)]
mod encoding_http_tests;
