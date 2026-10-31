//! Sakka firewall persistence and reputation decisions for shared network admission.
//! The framework supplies transport identity; database rules and provider policy stay here.
use crate::api::ApiState;
use app_web::host::{AccessFailure, NetworkInput};
pub(super) use app_web::limits::RealClientIp;
use axum::{
    http::{Extensions, StatusCode},
    response::IntoResponse,
};
use sakka_security::ip_reputation::LocalVerdict;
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

pub(super) async fn check(
    state: &ApiState,
    input: NetworkInput<'_>,
) -> Result<Extensions, AccessFailure> {
    let peer = input
        .peer
        .map(|peer| peer.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    let ip = input.client;
    let mut extensions = Extensions::new();
    extensions.insert(ClientIp(if ip.is_unspecified() {
        None
    } else {
        Some(ip.to_string())
    }));
    // Genuinely-local admin traffic bypasses firewall + reputation. See
    // `is_local_bypass` for why both the peer and the resolved IP must be loopback.
    if is_local_bypass(peer, ip) {
        return Ok(extensions);
    }

    // A completed rule write on another server must affect this request.
    // The singleton revision query is the cross-process boundary; the parsed
    // lists stay cached while that revision is unchanged.
    let ip_str = ip.to_string();
    let shared_revision = match sakka_db::firewall::revision(&state.firewall_pool).await {
        Ok(revision) => revision,
        Err(error) => {
            tracing::error!(%error, "Cannot verify firewall rule revision");
            return Err(AccessFailure::new(firewall_unavailable_response()));
        }
    };
    if state.firewall_cache.read().await.revision() < shared_revision {
        let mut fw = state.firewall_cache.write().await;
        if fw.revision() < shared_revision {
            match sakka_db::firewall::FirewallSnapshot::load(&state.firewall_pool).await {
                Ok(fresh) => *fw = fresh,
                Err(error) => {
                    tracing::error!(%error, "Cannot reload firewall rules");
                    return Err(AccessFailure::new(firewall_unavailable_response()));
                }
            }
        }
    }
    let (allowed, blocked) = {
        let fw = state.firewall_cache.read().await;
        (fw.is_allowed(&ip_str), fw.is_blocked(&ip_str))
    };
    if allowed {
        return Ok(extensions);
    }
    if blocked {
        return Err(AccessFailure::new(
            (
                StatusCode::FORBIDDEN,
                serde_json::json!({ "error": "blocked by firewall" }).to_string(),
            )
                .into_response(),
        ));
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
            return Err(AccessFailure::new(
                (
                    StatusCode::FORBIDDEN,
                    serde_json::json!({ "error": "blocked by IP reputation" }).to_string(),
                )
                    .into_response(),
            ));
        }
    }

    Ok(extensions)
}
fn firewall_unavailable_response() -> axum::response::Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        serde_json::json!({ "error": "firewall unavailable" }).to_string(),
    )
        .into_response()
}

#[cfg(test)]
pub(crate) fn apply_global_limits(app: axum::Router, state: ApiState) -> axum::Router {
    crate::serve::web_config::outer(
        app,
        state,
        axum::http::HeaderMap::new(),
        Vec::new(),
        &Default::default(),
    )
    .into_router()
}
