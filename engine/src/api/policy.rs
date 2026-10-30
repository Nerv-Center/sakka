//! Runtime route-authorization policy: the single source of truth for each
//! route's required auth level. Read by the `enforce_policy` middleware and
//! guarded by the `#[cfg(test)] auth_enforcement` behavioral tests.
use axum::http::Method;
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AuthLevel {
    /// No authentication required (on the public sub-router).
    Public,
    /// Any authenticated user (on the protected sub-router).
    Auth,
    /// System admin — enforced by the `enforce_policy` middleware via `require_admin()`.
    Admin,
    /// Explicitly assigned operator, checked against current database state.
    Operator,
    /// Space-admin of the `{space}` path param — enforced by the middleware via `require_space_admin()`.
    SpaceAdmin,
    /// Space-writer of the `{space}` path param — enforced by the middleware via `require_space_write()`.
    SpaceWrite,
    /// Space-reader of the `{space}` path param (auth required) — enforced by the middleware via `require_space_read()`.
    SpaceRead,
    /// Gate is bespoke and stays in the handler (optional-auth, owner-or-admin,
    /// body-dependent, conditional). The string names why. Must be registered in
    /// `HANDLER_GATED_TESTED` and covered by a behavioral test.
    HandlerGated(&'static str),
}

#[derive(Clone)]
pub(crate) struct RoutePolicy {
    pub method: Method,
    pub path: &'static str,
    pub auth: AuthLevel,
}

// ── Route policy manifest ────────────────────────────────────────────
//
// Every API route MUST have an entry here. Adding a .route() call to
// the router without a matching policy entry will fail the
// `all_routes_covered` test.

mod administration_routes;
mod protected_routes;
mod public_routes;

pub(crate) static ROUTE_POLICIES: LazyLock<Vec<RoutePolicy>> = LazyLock::new(|| {
    public_routes::ROUTES
        .iter()
        .chain(protected_routes::ROUTES.iter())
        .chain(administration_routes::ROUTES.iter())
        .cloned()
        .collect()
});

/// A route that the app serves but that is INTENTIONALLY not governed by the
/// session-auth `enforce_policy` middleware — because it authenticates by a
/// different mechanism entirely.
///
/// These live on sub-routers merged into `router()` *outside* the `protected`
/// router (see the `.merge(...)` calls at the bottom of `router()`), so the
/// `enforce_policy` + `auth_middleware` layers never run for them and a
/// `ROUTE_POLICIES` entry would be dead. Each such route MUST instead be listed
/// here with its actual auth mechanism.
///
/// The `auth_enforcement` tests assert this list is EXACTLY the set of routes on
/// those merged sub-routers, so adding a route to any merged module (or removing
/// one) without updating this list fails the build. That is what makes the route
/// coverage honest: no route may sit silently outside BOTH `ROUTE_POLICIES` and
/// this allowlist.
///
/// Test-only: this allowlist exists purely to drive the `auth_enforcement`
/// parity tests. Unlike `ROUTE_POLICIES` (consumed by the runtime middleware),
/// nothing outside tests reads it, so it is `#[cfg(test)]` to stay dead-code-clean
/// in release builds.
#[cfg(test)]
pub(crate) struct OtherAuthedRoute {
    pub method: Method,
    pub path: &'static str,
    /// Why this route is exempt from session policy, and how it authenticates.
    pub auth_mechanism: &'static str,
}

#[cfg(test)]
pub(crate) const OTHER_AUTHED_ROUTES: &[OtherAuthedRoute] = &[
    // ── baitai worker plane (baitai_handler::baitai_routes) ───────────────
    // Gated by `baitai_auth_middleware`: a `baitai`-scoped API token (Bearer).
    // Session cookies, `user`-scoped tokens and the global token are rejected.
    OtherAuthedRoute {
        method: Method::GET,
        path: "/v1/baitai/jobs/next",
        auth_mechanism: "baitai_auth_middleware: baitai-scoped API token (Bearer)",
    },
    OtherAuthedRoute {
        method: Method::GET,
        path: "/v1/baitai/jobs/{id}/source",
        auth_mechanism: "baitai_auth_middleware: baitai-scoped API token (Bearer)",
    },
    OtherAuthedRoute {
        method: Method::PUT,
        path: "/v1/baitai/jobs/{id}/variant/{format}",
        auth_mechanism: "baitai_auth_middleware: baitai-scoped API token (Bearer)",
    },
    OtherAuthedRoute {
        method: Method::POST,
        path: "/v1/baitai/jobs/{id}/progress",
        auth_mechanism: "baitai_auth_middleware: baitai-scoped API token (Bearer)",
    },
    OtherAuthedRoute {
        method: Method::POST,
        path: "/v1/baitai/jobs/{id}/complete",
        auth_mechanism: "baitai_auth_middleware: baitai-scoped API token (Bearer)",
    },
    OtherAuthedRoute {
        method: Method::POST,
        path: "/v1/baitai/jobs/{id}/fail",
        auth_mechanism: "baitai_auth_middleware: baitai-scoped API token (Bearer)",
    },
    // ── baitai control plane (baitai_control_handler::baitai_control_routes) ─
    // Gated by `submit_auth_middleware`: a `submit`-role baitai API key (Bearer),
    // decoupled from Sakka's user-scoped tokens. Worker keys / sessions rejected.
    OtherAuthedRoute {
        method: Method::POST,
        path: "/v1/baitai/submit",
        auth_mechanism: "submit_auth_middleware: submit-role baitai API key (Bearer)",
    },
    OtherAuthedRoute {
        method: Method::GET,
        path: "/v1/baitai/status/{id}",
        auth_mechanism: "submit_auth_middleware: submit-role baitai API key (Bearer)",
    },
    // ── media capability byte plane (media_cap_handler::media_cap_routes) ───
    // No middleware layer — the signed HMAC capability token in `{cap}` IS the
    // authorization (presigned-URL pattern), validated per-handler by
    // `validate_media_cap` (403 on invalid/expired, and the op read/write is
    // pinned by the cap). Intentionally reachable without a session.
    OtherAuthedRoute {
        method: Method::GET,
        path: "/media-cap/{cap}",
        auth_mechanism: "HMAC media-cap token in path (validate_media_cap); session-public by design",
    },
    OtherAuthedRoute {
        method: Method::PUT,
        path: "/media-cap/{cap}",
        auth_mechanism: "HMAC media-cap token in path (validate_media_cap); session-public by design",
    },
];

/// Composite "METHOD /path" -> level, built once.
fn map() -> &'static HashMap<String, AuthLevel> {
    static M: OnceLock<HashMap<String, AuthLevel>> = OnceLock::new();
    M.get_or_init(|| {
        ROUTE_POLICIES
            .iter()
            .map(|p| (format!("{} {}", p.method, p.path), p.auth))
            .collect()
    })
}

/// Look up a route's level. `path` is the axum `MatchedPath` pattern; a leading
/// `/api` (present in prod where the router is nested, absent in the direct-mount
/// tests) is stripped before matching the table's un-prefixed paths.
pub(crate) fn lookup(method: &Method, path: &str) -> Option<AuthLevel> {
    let p = path.strip_prefix("/api").unwrap_or(path);
    map().get(&format!("{method} {p}")).copied()
}
