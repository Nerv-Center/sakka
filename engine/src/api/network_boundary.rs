//! Client IP resolution, firewall/reputation admission and global rate limits.
//! Host persistence and the existing limiter behavior remain unchanged.

use std::sync::Arc;

use crate::api::{ApiState, client_ip, limiter::spawn_limiter_eviction};
use axum::{
    Router,
    extract::State,
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::IntoResponse,
};
use sakka_security::ip_reputation::LocalVerdict;
use tower_governor::{
    GovernorError, GovernorLayer, governor::GovernorConfigBuilder, key_extractor::KeyExtractor,
};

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
#[derive(Clone, Debug, Default)]
pub(super) struct RealClientIp(pub(super) Arc<client_ip::TrustedProxies>);

impl KeyExtractor for RealClientIp {
    type Key = std::net::IpAddr;
    fn extract<T>(&self, req: &axum::http::Request<T>) -> Result<Self::Key, GovernorError> {
        let peer = req
            .extensions()
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map(|ci| ci.0.ip())
            .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        Ok(client_ip::resolve(peer, req.headers(), &self.0))
    }
}

// Burst sizes used by the GovernorLayer configs below. Under `cfg(test)`
// they're inflated so the route-coverage and handler tests — which fire
// many requests in sequence under a shared loopback bucket — don't hit
// the production limits and fail with 429.
#[cfg(not(test))]
pub(super) const GENERAL_BURST: u32 = 600;
#[cfg(not(test))]
pub(super) const AUTH_BURST: u32 = 10;
#[cfg(not(test))]
pub(super) const WRITE_BURST: u32 = 60;
#[cfg(test)]
pub(super) const GENERAL_BURST: u32 = 100_000;
#[cfg(test)]
pub(super) const AUTH_BURST: u32 = 100_000;
#[cfg(test)]
pub(super) const WRITE_BURST: u32 = 100_000;

/// Burst budget for local development / e2e (`[server] dev_mode`). Mirrors the
/// `cfg(test)` inflation above, which only reaches the `cargo test` binary — the
/// e2e suite runs the release binary, where the production burst would otherwise
/// throttle its write-heavy flows (all workers share one loopback bucket).
/// Production keeps the base budget; dev_mode is off in production.
pub(super) const DEV_MODE_BURST: u32 = 100_000;

/// The rate-limit burst to actually use: `DEV_MODE_BURST` under `dev_mode`,
/// otherwise `base`.
pub(super) fn effective_burst(dev_mode: bool, base: u32) -> u32 {
    if dev_mode { DEV_MODE_BURST } else { base }
}

/// Client IP extracted from the TCP connection by `rate_limit_middleware`.
///
/// Injected as a request extension so any handler that needs the caller's IP
/// (primarily audit logging) can extract it without duplicating the
/// ConnectInfo boilerplate.  `None` when ConnectInfo is unavailable
/// (e.g. in unit tests that call handlers directly).
#[derive(Clone)]
pub struct ClientIp(pub Option<String>);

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
pub(super) fn is_local_bypass(peer: std::net::IpAddr, resolved: std::net::IpAddr) -> bool {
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
    let ip = client_ip::resolve(peer, req.headers(), &state.trusted_proxies);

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
            .key_extractor(RealClientIp(state.trusted_proxies.clone()))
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
