//! Sakka firewall persistence and reputation decisions for shared network admission.
//! The framework supplies transport identity; database rules and provider policy stay here.
use crate::api::ApiState;
use crate::serve::AppState;
use axum::{
    http::{Extensions, HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use kiban::host::{AccessFailure, NetworkInput};
pub(super) use kiban::limits::RealClientIp;
use mamori::ip_reputation::LocalVerdict;
use std::net::{IpAddr, Ipv4Addr};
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
/// (e.g. in unit tests that call handlers directly) and when a proxy did not
/// say who the client is ([`known_client`]).
#[derive(Clone)]
pub struct ClientIp(pub Option<String>);

/// Whether a proxy passed this request on. A proxy adds at least one of these
/// headers unless it is set up not to. Their values are not read: a client
/// that sends one itself can only lose what localhost is allowed.
pub(super) fn came_through_proxy(headers: &HeaderMap) -> bool {
    headers.keys().any(|name| {
        let name = name.as_str();
        name.starts_with("x-forwarded-")
            || matches!(name, "forwarded" | "x-real-ip" | "cf-connecting-ip")
    })
}

/// Whether this request has an administrator's rights without a credential.
/// A server without an instance token listens on localhost and gives them to
/// every request made there under one of this machine's own names, but not to
/// one that a proxy passed on.
pub(super) fn open_without_credential(state: &AppState, headers: &HeaderMap) -> bool {
    state.api_token_hash.is_none()
        && !came_through_proxy(headers)
        && addressed_to_this_machine(headers)
}

/// Whether `url` names the machine Sakka runs on.
pub(crate) fn names_this_machine(url: &url::Url) -> bool {
    match url.host() {
        None => false,
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
    }
}

/// Whether the request asks for one of this machine's own names. The name of
/// another website can resolve to this machine, and its pages then reach
/// Sakka from the browser here. Browsers always send the header, so a request
/// without it comes from another program.
pub(super) fn addressed_to_this_machine(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST) else {
        return true;
    };
    host.to_str()
        .ok()
        .and_then(|host| url::Url::parse(&format!("http://{host}")).ok())
        .is_some_and(|url| names_this_machine(&url))
}

/// Whether the page that sent this request came from this machine. A request
/// that no page sent has no `Origin`.
pub(super) fn sent_by_this_machine(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    origin
        .to_str()
        .ok()
        .and_then(|origin| url::Url::parse(origin).ok())
        .is_some_and(|url| names_this_machine(&url))
}

/// The client address Sakka acts on, given the `resolved` one.
///
/// A request that a proxy passed on never counts as local. When it resolves
/// to loopback, that is the address of the proxy, not of the client, so the
/// client is unknown. An unknown client has the unspecified address and
/// counts as WAN.
pub(super) fn known_client(resolved: IpAddr, headers: &HeaderMap) -> IpAddr {
    if resolved.is_loopback() && came_through_proxy(headers) {
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    } else {
        resolved
    }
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
/// connection satisfies both: [`known_client`] keeps a request that came
/// through a proxy from resolving to loopback.
pub(super) fn is_local_bypass(peer: IpAddr, resolved: IpAddr) -> bool {
    peer.is_loopback() && resolved.is_loopback()
}

pub(super) async fn check(
    state: &ApiState,
    input: NetworkInput<'_>,
) -> Result<Extensions, AccessFailure> {
    let peer = input
        .peer
        .map(|peer| peer.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let ip = known_client(input.client, input.headers);
    let mut extensions = Extensions::new();
    extensions.insert(ClientIp(if ip.is_unspecified() {
        None
    } else {
        Some(ip.to_string())
    }));
    // Credential admission repeats the firewall decision inside its own
    // transaction and needs the same exemption this boundary grants.
    extensions.insert(sakka_db::admission::Origin::network(peer, ip));
    // Genuinely-local admin traffic bypasses firewall + reputation. See
    // `is_local_bypass` for why both the peer and the resolved IP must be loopback.
    if is_local_bypass(peer, ip) {
        return Ok(extensions);
    }

    // A completed rule write on another server must affect this request.
    // The gate reads the shared revision and keeps the parsed lists cached
    // while it is unchanged.
    match state.firewall_gate().verdict(ip).await {
        Ok(sakka_db::firewall::Verdict::Allowed) => return Ok(extensions),
        Ok(sakka_db::firewall::Verdict::Blocked) => {
            return Err(AccessFailure::new(
                (
                    StatusCode::FORBIDDEN,
                    serde_json::json!({ "error": "blocked by firewall" }).to_string(),
                )
                    .into_response(),
            ));
        }
        Ok(sakka_db::firewall::Verdict::Unlisted) => {}
        Err(error) => {
            tracing::error!(error = %format!("{error:#}"), "Cannot check the firewall rules");
            return Err(AccessFailure::new(firewall_unavailable_response()));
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
    // never blocks. `benches/reputation_dispatch.rs` in `mamori`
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

/// The origin the network boundary recorded for a request. A request that
/// did not pass the boundary has no client address and counts as WAN.
pub(crate) fn request_origin(extensions: &axum::http::Extensions) -> sakka_db::admission::Origin {
    extensions
        .get::<sakka_db::admission::Origin>()
        .copied()
        .unwrap_or_else(|| {
            let unspecified = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
            sakka_db::admission::Origin::network(unspecified, unspecified)
        })
}

/// [`request_origin`] as a handler argument. It never rejects.
pub(crate) struct RequestOrigin(pub(crate) sakka_db::admission::Origin);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for RequestOrigin {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(request_origin(&parts.extensions)))
    }
}

/// A direct localhost connection, as a test request extension. The instance
/// token acts as an administrator without a second factor, which the network
/// policy accepts only from localhost by default.
#[cfg(test)]
pub(crate) fn local_peer() -> axum::extract::ConnectInfo<std::net::SocketAddr> {
    axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 41000)))
}

/// The origin of a direct connection from `ip`, for tests that call
/// admitting handlers without the network boundary.
#[cfg(test)]
pub(crate) fn origin_from(ip: &str) -> axum::Extension<sakka_db::admission::Origin> {
    let ip: IpAddr = ip.parse().expect("test address parses");
    axum::Extension(sakka_db::admission::Origin::network(ip, ip))
}

/// The API router for tests, recording a connection from `ip` on every
/// request the way the network boundary does in production. Credential
/// routes refuse to run without a recorded origin, so a test that builds the
/// router this way always reaches the handler's own checks.
#[cfg(test)]
pub(crate) fn router_from(state: ApiState, ip: &str) -> axum::Router {
    crate::api::router(state).layer(origin_from(ip))
}

/// [`router_from`] for a localhost connection, where the network policy
/// allows every credential.
#[cfg(test)]
pub(crate) fn local_router(state: ApiState) -> axum::Router {
    router_from(state, "127.0.0.1")
}

/// The origin of a request without a known client address.
#[cfg(test)]
pub(crate) fn origin_unknown() -> axum::Extension<sakka_db::admission::Origin> {
    let unspecified = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    axum::Extension(sakka_db::admission::Origin::network(
        unspecified,
        unspecified,
    ))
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
