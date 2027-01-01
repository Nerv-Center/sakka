//! Runtime route-authorization policy: the single source of truth for each
//! route's required auth level. Read by the shared request guard and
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
    /// System admin — enforced by the shared request guard via `require_admin()`.
    Admin,
    /// Explicitly assigned operator, checked against current database state.
    Operator,
    /// Space-admin of the `{space}` path param — enforced by the host adapter via `require_space_admin()`.
    SpaceAdmin,
    /// Space-writer of the `{space}` path param — enforced by the host adapter via `require_space_write()`.
    SpaceWrite,
    /// Space-reader of the `{space}` path param (auth required) — enforced by the host adapter via `require_space_read()`.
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

/// A route with its own worker-key or signed-capability proof. The shared
/// session boundary deliberately passes it to that guard instead of granting
/// a human principal. Runtime classification and source parity tests both
/// consume this inventory; each row states its actual authentication mechanism.
pub(crate) struct OtherAuthedRoute {
    pub method: Method,
    pub path: &'static str,
    /// Why this route is exempt from session policy, and how it authenticates.
    pub auth_mechanism: &'static str,
}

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
    // pinned by the cap), then by proving the job claim the cap was minted for
    // is still live. Intentionally reachable without a session.
    OtherAuthedRoute {
        method: Method::GET,
        path: "/media-cap/{cap}",
        auth_mechanism: "HMAC media-cap token in path (validate_media_cap) bound to a live job claim; session-public by design",
    },
    OtherAuthedRoute {
        method: Method::PUT,
        path: "/media-cap/{cap}",
        auth_mechanism: "HMAC media-cap token in path (validate_media_cap) bound to a live job claim; session-public by design",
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

/// Whether the route saves a post from the editor.
pub(crate) fn saves_post(method: &Method, path: &str) -> bool {
    method == Method::PUT
        && path.strip_prefix("/api").unwrap_or(path) == "/spaces/{space}/{category}/posts/{slug}"
}

/// What a route path parameter names, by parameter name. The shared gate and
/// the existence walk read it, so a parameter that names a space, post or
/// managed document is checked by one rule wherever it appears.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ScopeParam {
    /// A space slug: the gate resolves it before any role check.
    Space,
    /// A category or post slug. With `space`, `category` and `slug` together
    /// the route names a post; alone it names a page, sidebar or bundle.
    PostPart,
    /// A managed document id: the document store answers a hidden one as
    /// missing.
    Document,
    /// Names something else. The reason says what, and what guards it.
    Opaque(&'static str),
}

pub(crate) const SCOPE_PARAMS: &[(&str, ScopeParam)] = &[
    ("space", ScopeParam::Space),
    ("category", ScopeParam::PostPart),
    ("slug", ScopeParam::PostPart),
    ("postId", ScopeParam::Document),
    (
        "trashed_slug",
        ScopeParam::Opaque("a post in the trash: no live source; trash routes need space admin"),
    ),
    (
        "document_slug",
        ScopeParam::Opaque(
            "address of a managed document: the document store hides it from non-owners",
        ),
    ),
    (
        "name",
        ScopeParam::Opaque("theme, library, component or sign-in provider: instance inventory"),
    ),
    (
        "id",
        ScopeParam::Opaque("row id under an admin route, or under a space the gate resolved"),
    ),
    (
        "key",
        ScopeParam::Opaque("page, section, card or setting key under a resolved space or theme"),
    ),
    (
        "filename",
        ScopeParam::Opaque("media storage name: the media read gate checks its space prefix"),
    ),
    (
        "path",
        ScopeParam::Opaque("file path inside a theme or a media name checked by the media gate"),
    ),
    (
        "codename",
        ScopeParam::Opaque("Git remote name: operators only"),
    ),
    ("ip", ScopeParam::Opaque("firewall entry: admins only")),
    (
        "user_id",
        ScopeParam::Opaque("user id under a post the gate resolved"),
    ),
    (
        "username",
        ScopeParam::Opaque("share recipient under a post the gate resolved"),
    ),
    (
        "identity",
        ScopeParam::Opaque("public profile the user opted in to"),
    ),
    (
        "scope",
        ScopeParam::Opaque("theme assignment scope: admins only"),
    ),
    (
        "token",
        ScopeParam::Opaque("signed capability: the token is the authorization"),
    ),
    (
        "token_hash",
        ScopeParam::Opaque("invitation hash: admins only"),
    ),
    (
        "cap",
        ScopeParam::Opaque("signed media capability: the token is the authorization"),
    ),
    ("style", ScopeParam::Opaque("theme style name: admins only")),
    (
        "theme",
        ScopeParam::Opaque("theme name inside a signed preview capability"),
    ),
    (
        "format",
        ScopeParam::Opaque("encoding output format: admins only"),
    ),
    (
        "commit_id",
        ScopeParam::Opaque("Git commit under a post the handler resolves"),
    ),
    (
        "revision",
        ScopeParam::Opaque("revision of a managed document the store resolves"),
    ),
    (
        "version",
        ScopeParam::Opaque("published version of a managed document the store resolves"),
    ),
    (
        "slot",
        ScopeParam::Opaque("draft slot of a managed document the store resolves"),
    ),
    (
        "operationId",
        ScopeParam::Opaque("publication operation of a managed document the store resolves"),
    ),
    (
        "list",
        ScopeParam::Opaque(
            "tag list id: the handler checks it against the route's owner (instance or the resolved space)",
        ),
    ),
    (
        "kind",
        ScopeParam::Opaque("kind id inside the list the handler resolved"),
    ),
    (
        "tag",
        ScopeParam::Opaque("tag id inside the list the handler resolved"),
    ),
    (
        "target",
        ScopeParam::Opaque(
            "space a tag list is offered to: the handler answers one the caller cannot see as missing",
        ),
    ),
];

/// How `name` is declared, or `None` for a name no one classified.
pub(crate) fn scope_param(name: &str) -> Option<ScopeParam> {
    SCOPE_PARAMS
        .iter()
        .find(|(declared, _)| *declared == name)
        .map(|(_, param)| *param)
}

/// Parameter names in a route template, without the `*` of a wildcard.
#[cfg(test)]
pub(crate) fn path_params(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter_map(|segment| {
        segment
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
            .map(|name| name.trim_start_matches('*'))
    })
}

#[cfg(test)]
mod scope_param_tests {
    use super::*;

    #[test]
    fn every_route_param_is_classified() {
        let paths = ROUTE_POLICIES
            .iter()
            .map(|route| route.path)
            .chain(OTHER_AUTHED_ROUTES.iter().map(|route| route.path));
        let mut unlisted = Vec::new();
        for path in paths {
            for name in path_params(path) {
                if scope_param(name).is_none() {
                    unlisted.push(format!("{name} in {path}"));
                }
            }
        }
        assert!(
            unlisted.is_empty(),
            "route parameters missing from SCOPE_PARAMS:\n  {}",
            unlisted.join("\n  ")
        );
    }

    #[test]
    fn no_opaque_reason_is_empty() {
        for (name, param) in SCOPE_PARAMS {
            if let ScopeParam::Opaque(reason) = param {
                assert!(!reason.trim().is_empty(), "{name} has no reason");
            }
        }
    }
}

#[cfg(test)]
mod media_route_tests {
    use super::*;

    /// `DELETE /media/{*filename}` takes any file path. A route under `/media/`
    /// with a fixed segment followed by more path would match every file in a
    /// space of that name before DELETE does, and a parameter segment would
    /// match every root file. Such routes get their own top-level prefix, like
    /// `/media-visibility/` and `/media-metadata/`.
    #[test]
    fn media_routes_leave_file_paths_to_the_catch_all() {
        let shadowing: Vec<&str> = ROUTE_POLICIES
            .iter()
            .map(|route| route.path)
            .chain(OTHER_AUTHED_ROUTES.iter().map(|route| route.path))
            .filter(|path| *path != "/media/{*filename}")
            .filter(|path| {
                path.strip_prefix("/media/")
                    .is_some_and(|rest| rest.contains('/') || rest.starts_with('{'))
            })
            .collect();
        assert!(
            shadowing.is_empty(),
            "routes under /media/ that match file paths: {shadowing:?}"
        );
    }
}

#[cfg(test)]
mod logs_route_tests {
    use super::*;

    #[test]
    fn logs_route_has_the_level_of_every_source_route() {
        let level = lookup(&Method::GET, "/admin/logs");
        assert_eq!(level, Some(AuthLevel::Admin));
        for source in [
            "/admin/audit",
            "/admin/firewall/log",
            "/admin/honeypot",
            "/admin/baitai/jobs",
        ] {
            assert_eq!(lookup(&Method::GET, source), level, "{source}");
        }
    }
}
