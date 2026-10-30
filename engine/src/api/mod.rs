use std::sync::Arc;

use axum::RequestExt;
use axum::Router;
use axum::extract::{MatchedPath, RawPathParams, State};
use axum::http::{Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use sakka_security::ip_reputation::LocalVerdict;
use tower_governor::{
    GovernorError, GovernorLayer, governor::GovernorConfigBuilder, key_extractor::KeyExtractor,
};

use crate::serve::AppState;

#[cfg(test)]
mod private_space_authority_tests;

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
mod rate_limit_burst_tests;

#[cfg(test)]
mod token_scope_tests;

pub mod access;
pub mod addons;
pub mod api_tokens_handler;
pub mod audit_handler;
pub mod auth;
pub mod auth_core;
mod auth_quota;
pub mod baitai_admin_handler;
#[cfg(feature = "serve")]
pub mod baitai_client;
pub mod baitai_control_handler;
pub mod baitai_handler;
pub mod baitai_submit;
pub mod build_handler;
pub mod bundles;
pub mod categories;
pub mod client_ip;
pub mod components;
pub mod crawlers_handler;
mod csrf;
mod encoding_handler;
pub mod firewall_handler;
pub mod git_handler;
pub mod git_remotes_handler;
pub mod home_sections;
pub mod honeypot_handler;
pub mod investigations;
pub mod invitations_handler;
pub mod layout;
pub mod lib_handler;
mod limiter;
pub mod lsp;
pub mod media;
pub mod media_cap_handler;
pub mod media_config;
pub mod oidc;
pub mod operator_access;
pub mod packages;
pub mod pages_handler;
pub mod pagination;
pub mod password_handler;
pub mod permissions_handler;
mod policy;
pub mod post_access_handler;
pub mod post_contributors_handler;
pub mod post_documents;
pub mod post_shares_handler;
pub mod posts;
pub mod preview_handler;
pub mod profile_handler;
pub mod remix_handler;
pub mod responses;
mod routes;
pub mod table_sources;
use limiter::spawn_limiter_eviction;
pub mod settings;
pub mod settings_manifest;
pub mod settings_scoped;
pub mod snippets;
pub mod space_customization_policy_handler;
pub mod space_invite_policy_handler;
pub mod space_navigation;
pub mod space_pages;
pub mod space_portals;
pub mod space_role_handler;
pub mod spaces;
pub mod stats;
pub mod tags;
pub mod theme_assignments_handler;
pub mod theme_configs_handler;
pub mod themes;
pub mod totp_handler;
pub mod trash;
pub mod user_profile_handler;
pub mod users_handler;
pub mod webauthn_handler;
pub use routes::router;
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
        state
            .commit_queue
            .commit_to_codename(cn, changed_files, message)
            .await;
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
/// verifying the shared firewall revision before consulting cached rules, and
/// the optional IP reputation check.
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
    req.extensions_mut()
        .insert(ClientIp(if ip.is_unspecified() {
            None
        } else {
            Some(ip.to_string())
        }));

    // Genuinely-local admin traffic bypasses firewall + reputation. See
    // `is_local_bypass` for why both the peer and the resolved IP must be loopback.
    if is_local_bypass(peer, ip) {
        return next.run(req).await;
    }

    // A completed rule write on another server must affect this request.
    // The singleton revision query is the cross-process boundary; the parsed
    // lists stay cached while that revision is unchanged.
    let ip_str = ip.to_string();
    let shared_revision = match sakka_db::firewall::revision(&state.firewall_pool).await {
        Ok(revision) => revision,
        Err(error) => {
            tracing::error!(%error, "Cannot verify firewall rule revision");
            return firewall_unavailable_response();
        }
    };
    if state.firewall_cache.read().await.revision() < shared_revision {
        let mut fw = state.firewall_cache.write().await;
        if fw.revision() < shared_revision {
            match sakka_db::firewall::FirewallSnapshot::load(&state.firewall_pool).await {
                Ok(fresh) => *fw = fresh,
                Err(error) => {
                    tracing::error!(%error, "Cannot reload firewall rules");
                    return firewall_unavailable_response();
                }
            }
        }
    }
    let (allowed, blocked) = {
        let fw = state.firewall_cache.read().await;
        (fw.is_allowed(&ip_str), fw.is_blocked(&ip_str))
    };
    if allowed {
        return next.run(req).await;
    }
    if blocked {
        return (
            StatusCode::FORBIDDEN,
            serde_json::json!({ "error": "blocked by firewall" }).to_string(),
        )
            .into_response();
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
                        tracing::warn!(
                            "IP reputation provider check failed ({e}), allowing request through"
                        );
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

fn firewall_unavailable_response() -> axum::response::Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        serde_json::json!({ "error": "firewall unavailable" }).to_string(),
    )
        .into_response()
}

pub(super) fn bearer_token(req: &axum::http::Request<axum::body::Body>) -> Option<&str> {
    bearer_token_from_headers(req.headers())
}

pub(super) fn bearer_token_from_headers(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

/// Fingerprint the credential the auth middleware preferred for this request.
/// Sensitive grants recheck this fingerprint in their write transaction.
pub(super) fn presented_credential_hash(
    headers: &axum::http::HeaderMap,
    is_https: bool,
) -> Option<String> {
    let cookie = auth::extract_cookie_token(headers, is_https);
    cookie
        .as_deref()
        .or_else(|| bearer_token_from_headers(headers))
        .map(auth::sha256_hex)
}

/// Whether a personal API token of the given scope may authenticate ordinary
/// (user/session) routes. Only `"user"`-scoped tokens carry the owner's full
/// privilege; machine scopes (e.g. `"baitai"`) are valid ONLY on their own
/// sub-router and must not impersonate the owner elsewhere.
fn token_authenticates_user_routes(scope: &str) -> bool {
    scope == "user"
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
    if csrf::reject_unsafe_cookie_request(&req, &state) {
        return ApiError::forbidden("Cross-origin session write is forbidden").into_response();
    }

    // Dev mode: no global token configured → pass all requests through.
    // Try to inject the real AuthUser from the session so handlers that
    // extract Extension<AuthUser> work correctly.  If no valid token is
    // present, fall back to a machine admin so those same extractors don't
    // panic with a "Missing extension" 500 — consistent with how the global
    // API token (lines below) injects __machine__ on success.
    if state.api_token_hash.is_none() {
        let mut identified = false;
        // Cookie first (browser sessions), then Bearer (API tokens / legacy)
        let token_owned = auth::extract_cookie_token(req.headers(), state.is_https);
        let token_ref = token_owned.as_deref().or_else(|| bearer_token(&req));
        if let Some(token) = token_ref {
            let token_hash = auth::sha256_hex(token);
            // Cached identity still requires a live session in the shared DB.
            let (cached_user, generation) = state
                .session_cache
                .get_verified_with_generation(&state.pool, token, &token_hash)
                .await;
            if let Some(user) = cached_user {
                req.extensions_mut().insert(user);
                identified = true;
            } else if let Ok(Some(session)) =
                sakka_db::sessions::find_active_for_user(&state.pool, token).await
                && let Ok(Some(user)) =
                    sakka_db::users::find_by_id(&state.pool, session.user_id).await
            {
                let auth_user = auth::AuthUser {
                    id: user.id,
                    username: user.username,
                    role: user.role,
                };
                if !state
                    .session_cache
                    .insert_session_if_current(
                        token_hash,
                        auth_user.clone(),
                        generation,
                        session.expires_at,
                    )
                    .await
                {
                    return unauthorized_response();
                }
                req.extensions_mut().insert(auth_user);
                identified = true;
            }
        }
        if !identified {
            req.extensions_mut().insert(auth::AuthUser {
                id: 0,
                username: "__dev__".to_string(),
                role: "admin".to_string(),
            });
        }
        return next.run(req).await;
    }

    // Cookie first (browser sessions), then Bearer (API tokens / legacy)
    let token_from_cookie = auth::extract_cookie_token(req.headers(), state.is_https);
    let token = token_from_cookie.as_deref().or_else(|| bearer_token(&req));
    let Some(token) = token else {
        return unauthorized_response();
    };

    // 1. Cached identity with a live shared-database session.
    let token_hash = auth::sha256_hex(token);
    let (cached_user, generation) = state
        .session_cache
        .get_verified_with_generation(&state.pool, token, &token_hash)
        .await;
    if let Some(user) = cached_user {
        req.extensions_mut().insert(user);
        return next.run(req).await;
    }

    // 2. Session token → DB lookup → cache + inject AuthUser
    if let Ok(Some(session)) = sakka_db::sessions::find_active_for_user(&state.pool, token).await
        && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, session.user_id).await
    {
        let auth_user = auth::AuthUser {
            id: user.id,
            username: user.username,
            role: user.role,
        };
        if !state
            .session_cache
            .insert_session_if_current(
                token_hash,
                auth_user.clone(),
                generation,
                session.expires_at,
            )
            .await
        {
            return unauthorized_response();
        }
        req.extensions_mut().insert(auth_user);
        return next.run(req).await;
    }

    // 2. Personal API token: sha256 DB lookup → inject AuthUser + touch last_used.
    {
        let hash = auth::sha256_hex(token);
        if let Ok(Some(tok)) = sakka_db::api_tokens::find_by_hash(&state.pool, &hash).await
            && token_authenticates_user_routes(&tok.scope)
            && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, tok.user_id).await
        {
            let pool = state.pool.clone();
            tokio::spawn(async move {
                let _ = sakka_db::api_tokens::touch_last_used(&pool, tok.id).await;
            });
            req.extensions_mut().insert(auth::AuthUser {
                id: user.id,
                username: user.username,
                role: user.role,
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
        let ua = req
            .headers()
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
                    id: 0,
                    username: "__machine__".to_string(),
                    role: "admin".to_string(),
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
        AuthLevel::Public | AuthLevel::Auth | AuthLevel::HandlerGated(_) => next.run(req).await,

        // Operators additionally need an explicit, current database assignment.
        level @ (AuthLevel::Admin | AuthLevel::Operator) => {
            let user = match req.extensions().get::<auth::AuthUser>().cloned() {
                Some(u) => u,
                None => {
                    return ApiError::forbidden("not authenticated".to_string()).into_response();
                }
            };
            // Instance authority does not reveal private path-scoped resources.
            if let Ok(params) = req.extract_parts::<RawPathParams>().await
                && let Some((_, space)) = params.iter().find(|(key, _)| *key == "space")
            {
                if let Err(error) = access::require_space_read(&state, Some(&user), space).await {
                    return error.into_response();
                }
                if let Err(error) = require_space_admin(&state.pool, &user, space).await {
                    return error.into_response();
                }
            }
            let result = if level == AuthLevel::Operator {
                operator_access::require(&state.pool, &user).await
            } else {
                require_admin(&user)
            };
            match result {
                Ok(()) => next.run(req).await,
                Err(e) => e.into_response(),
            }
        }

        // SpaceAdmin / SpaceWrite / SpaceRead: extract {space} from path params.
        level @ (AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite | AuthLevel::SpaceRead) => {
            let user = match req.extensions().get::<auth::AuthUser>().cloned() {
                Some(u) => u,
                None => {
                    return ApiError::forbidden("not authenticated".to_string()).into_response();
                }
            };

            // RawPathParams is FromRequestParts — consumes from parts but does
            // not consume the body, so the subsequent next.run(req) still works.
            let path_params = match req.extract_parts::<RawPathParams>().await {
                Ok(p) => p,
                Err(_) => {
                    return ApiError::forbidden("could not extract path params".to_string())
                        .into_response();
                }
            };

            let space_slug = path_params
                .iter()
                .find(|(k, _)| *k == "space")
                .map(|(_, v)| v.to_owned());
            let Some(space) = space_slug else {
                return ApiError::forbidden("missing {space} path param".to_string())
                    .into_response();
            };

            let result = match level {
                AuthLevel::SpaceAdmin => require_space_admin(&state.pool, &user, &space).await,
                AuthLevel::SpaceWrite => require_space_write(&state.pool, &user, &space).await,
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
            .per_millisecond(100) // 10 tokens/sec replenish
            .burst_size(effective_burst(state.dev_mode, GENERAL_BURST))
            .finish()
            .expect("governor general config: non-zero quota"),
    );
    let app = app
        // ClientIp injection + firewall + reputation (inner of the two).
        .layer(middleware::from_fn_with_state(state, rate_limit_middleware))
        // General per-IP rate limit, outermost so it sees every request first.
        .layer(GovernorLayer::new(general_governor.clone()));

    // Reclaim inactive client buckets on the blocking pool.
    spawn_limiter_eviction(general_governor);
    app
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
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "too many requests, try again later".to_string(),
        )
    }

    pub fn service_unavailable(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::SERVICE_UNAVAILABLE, msg.to_string())
    }

    /// Convert a portable `AuthError` to the framework-specific `ApiError`
    /// with the appropriate HTTP status code.
    pub fn from_auth(e: auth_core::AuthError) -> Self {
        match e {
            auth_core::AuthError::InvalidCredentials => {
                ApiError(StatusCode::UNAUTHORIZED, e.to_string())
            }
            auth_core::AuthError::InsufficientRole(_) => {
                ApiError(StatusCode::FORBIDDEN, e.to_string())
            }
            auth_core::AuthError::Validation(_) => ApiError(StatusCode::BAD_REQUEST, e.to_string()),
            auth_core::AuthError::Internal(_) => {
                ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
            }
        }
    }

    pub fn payload_too_large(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::PAYLOAD_TOO_LARGE, msg.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.0, serde_json::json!({ "error": self.1 }).to_string()).into_response()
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
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
    space_slug: &str,
) -> Result<(), ApiError> {
    require_visible_space(pool, user, space_slug).await?;
    let perms = sakka_db::permissions::list_for_user(pool, user.id).await?;
    if sakka_db::permissions::can_write_to_space(&user.role, &perms, space_slug) {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "no write access to space '{space_slug}'"
        )))
    }
}

/// Hold current personal credential and explicit space writer authority until
/// a post or category mutation commits. The caller keeps this transaction
/// across its final local source change and matching database write.
pub(crate) async fn begin_content_write<'a>(
    pool: &'a sakka_db::Pool,
    headers: &axum::http::HeaderMap,
    is_https: bool,
    user: &auth::AuthUser,
    space: &str,
    post: Option<(&str, &str)>,
) -> Result<sakka_db::Transaction<'a>, ApiError> {
    begin_content_write_for_spaces(pool, headers, is_https, user, space, None, post).await
}

/// Hold current credential and writer grants for both ends of a relocation.
pub(crate) async fn begin_content_write_for_spaces<'a>(
    pool: &'a sakka_db::Pool,
    headers: &axum::http::HeaderMap,
    is_https: bool,
    user: &auth::AuthUser,
    source: &str,
    destination: Option<&str>,
    post: Option<(&str, &str)>,
) -> Result<sakka_db::Transaction<'a>, ApiError> {
    let presenting_hash = presented_credential_hash(headers, is_https);
    let actor = if user.id == 0 {
        sakka_db::grant_authority::GrantActor::GlobalToken
    } else {
        let hash = presenting_hash
            .as_deref()
            .ok_or_else(|| ApiError::from_auth(auth_core::AuthError::InvalidCredentials))?;
        sakka_db::grant_authority::GrantActor::Personal {
            user_id: user.id,
            presenting_hash: hash,
        }
    };
    match sakka_db::content_authority::begin_for_spaces(pool, actor, source, destination, post)
        .await?
    {
        sakka_db::content_authority::BeginContentWrite::Granted(tx) => Ok(tx),
        sakka_db::content_authority::BeginContentWrite::CredentialRevoked => Err(
            ApiError::from_auth(auth_core::AuthError::InvalidCredentials),
        ),
        sakka_db::content_authority::BeginContentWrite::ScopeDenied(denied) => Err(
            ApiError::forbidden(format!("no write access to space '{denied}'")),
        ),
        sakka_db::content_authority::BeginContentWrite::ScopeHidden => {
            Err(ApiError::not_found("Space not found"))
        }
        sakka_db::content_authority::BeginContentWrite::NotOwner => {
            Err(ApiError::forbidden("Post author access required"))
        }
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
    if user.role == "admin" || sakka_db::permissions::has_any_write_role(pool, user.id).await? {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "requires an author role in at least one space".to_string(),
        ))
    }
}

/// Administer a private space only with an explicit space-admin role.
/// Instance admins retain administration of public and unlisted spaces.
pub(crate) async fn require_space_admin(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
    space_slug: &str,
) -> Result<(), ApiError> {
    require_visible_space(pool, user, space_slug).await?;
    let public = sakka_db::spaces::get(pool, space_slug)
        .await?
        .is_some_and(|space| space.visibility.is_readable_without_role());
    if (public && user.role == "admin")
        || sakka_db::permissions::has_space_admin_role(pool, user.id, space_slug).await?
    {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "requires space-admin of '{space_slug}'"
        )))
    }
}

/// Hide private spaces from callers without a recognized membership.
async fn require_visible_space(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
    space: &str,
) -> Result<(), ApiError> {
    if let Some(row) = sakka_db::spaces::get(pool, space).await?
        && !row.visibility.is_readable_without_role()
        && !sakka_db::permissions::get(pool, user.id, space)
            .await?
            .is_some_and(|permission| access::SpaceRole::from_str(&permission.role).is_some())
    {
        return Err(ApiError::not_found("Space not found"));
    }
    Ok(())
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
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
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
        || s.contains(&['\0', ':'][..])
    {
        return Err(ApiError::bad_request(format!(
            "Invalid path segment: '{}'",
            s
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod admin_read_auth_tests;
#[cfg(test)]
mod auth_enforcement;
#[cfg(test)]
mod backlink_security_test;
#[cfg(test)]
mod capability_matrix_test;
#[cfg(test)]
mod confidentiality_tests;
#[cfg(test)]
mod content_write_revocation_tests;
#[cfg(test)]
mod cookie_tossing_tests;
#[cfg(test)]
mod csrf_http_tests;
#[cfg(test)]
mod editor_read_auth_tests;
#[cfg(test)]
mod password_revocation_tests;
#[cfg(test)]
mod rbac_http_test;

#[cfg(test)]
mod local_identity_tests;

#[cfg(all(test, feature = "sqlite"))]
mod crawler_http_tests;

#[cfg(all(test, feature = "sqlite"))]
mod crawler_observation_tests;

#[cfg(test)]
mod encoding_http_tests;
