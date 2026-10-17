//! Runtime route-authorization policy: the single source of truth for each
//! route's required auth level. Read by the `enforce_policy` middleware and
//! guarded by the `#[cfg(test)] auth_enforcement` behavioral tests.
use axum::http::Method;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AuthLevel {
    /// No authentication required (on the public sub-router).
    Public,
    /// Any authenticated user (on the protected sub-router).
    Auth,
    /// System admin — enforced by the `enforce_policy` middleware via `require_admin()`.
    Admin,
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

use AuthLevel::{Admin, Auth, HandlerGated, Public, SpaceAdmin, SpaceRead, SpaceWrite};

pub(crate) const ROUTE_POLICIES: &[RoutePolicy] = &[
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/pages",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/pages",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/spaces/{space}/pages/{key}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/pages/templates",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/pages/{key}/editor",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}/pages/{key}/editor",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/pages/{key}/catalog",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/pages/{key}/preview",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/pages/{key}/publish",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/pages/{key}/publications/{id}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/navigation/editor",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}/navigation/editor",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/navigation/catalog",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/navigation/preview",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/navigation/publish",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/navigation/publications/{id}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/destinations",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/destinations/{key}/sections",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/portal/editor",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}/portal/editor",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/portal/catalog",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/portal/preview",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/portal/publish",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/portal/publications/{id}",
        auth: SpaceAdmin,
    },
    // ── Public: auth flows (rate-limited) ────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/auth/login",
        auth: Public,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/register",
        auth: Public,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/totp/verify",
        auth: Public,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/passkey/authenticate/start",
        auth: Public,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/passkey/authenticate/finish",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/oidc/start/{name}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/oidc/callback",
        auth: Public,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/oidc/exchange",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/oidc/providers",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/bootstrap",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/login-theme",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/invite-theme",
        auth: Public,
    },
    // ── Public: read-only content ────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/health",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/invite/{token}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/preview/html/{token}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/posts",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces",
        auth: Public,
    },
    // Static section vocabulary for the space Portal editor — same class of
    // metadata as /home-sections and /components.
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/section-types",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/categories",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/{category}/posts",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/{category}/posts/{slug}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/{category}/posts/{slug}/contributors",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/{category}/posts/{slug}/shares",
        auth: HandlerGated("require_post_author: author-only, 404"),
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/{category}/posts/{slug}/shares",
        auth: HandlerGated("require_post_author: author-only, 404"),
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/spaces/{space}/{category}/posts/{slug}/shares/{username}",
        auth: HandlerGated("require_post_author: author-only, 404"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/users/{identity}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/posts/{slug}/backlinks",
        auth: SpaceRead,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/posts/light",
        auth: SpaceRead,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/posts",
        auth: SpaceRead,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/posts/readable",
        auth: HandlerGated("inline per-space + per-post RBAC filtering"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media/backends",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/tags",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/files",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/files/{*path}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/fonts",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/manifest",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/tokens",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/structure",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/card-styles",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/card-styles/{style}/preview",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/section-styles",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/section-styles/{style}/preview",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/hero-styles",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/hero-decorators",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/hero-styles/{style}/preview",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/hero-decorators/{key}/preview",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/home-spaces-preview",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/cards/{key}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/cards/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/themes/{name}/cards/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/{name}/card-preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/sections/{key}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/sections/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/themes/{name}/sections/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/{name}/section-preview",
        auth: Admin,
    },
    // Auth (NOT Admin, and intentionally NOT escalated in the handler like its
    // section-/card-/home-preview siblings): theme-scoped, sample-data-only render
    // — no real or cross-space content is reachable, so there is no per-resource
    // authz to enforce. Consumed by BOTH the system-admin home editor AND per-space
    // portal editors (space-admins, gated by SpaceAdmin on PATCH
    // /settings/space/{space}); an Admin gate here would lock space-admins out of
    // previewing their own space hero.
    RoutePolicy {
        method: Method::POST,
        path: "/themes/{name}/hero-preview",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/background",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/decoration",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/theme-tokens.css",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/addons.css",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/lib",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/lib/{name}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/bundles",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/snippets",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/components",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/components/{name}/config",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/components/{name}/fixture",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/layout",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/home-sections",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/portal/config",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/theme-assignments",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/theme-configs/{scope}/{key}",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/packages",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/lsp",
        auth: Public,
    },
    // ── Protected: content management ────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/spaces",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/categories",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}/categories/{slug}",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/spaces/{space}/categories/{slug}",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/{category}/posts",
        auth: HandlerGated("require_content_creator + space-write"),
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}/{category}/posts/{slug}",
        auth: HandlerGated("owner-or-admin + space-write"),
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/spaces/{space}/{category}/posts/{slug}",
        auth: HandlerGated("owner-or-admin + space-write"),
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/{category}/posts/{slug}/move",
        auth: HandlerGated("owner-or-admin + dual space-write"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media",
        auth: HandlerGated("inline private-file space-membership filter"),
    },
    RoutePolicy {
        method: Method::POST,
        path: "/media",
        auth: HandlerGated("require_content_creator + conditional space-write"),
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/media/{*filename}",
        auth: HandlerGated("owner-or-admin on uploaded_by"),
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/media/visibility/{*path}",
        auth: HandlerGated("inline space-write or upload-ownership"),
    },
    // ── Protected: settings & themes ─────────────────────────────────
    // Scoped settings API (manifest-driven): instance scope is Admin-gated
    // (GET returns secrets_set — an existence-fingerprint of configured
    // secrets — and AdminPrivate keys like registration_open and
    // security.mac_config, the MAC access-control policy document); user
    // scope is Auth-only, each caller reading/writing their own preferences;
    // space scope is SpaceAdmin-gated — the sole per-space settings gate now
    // that the legacy PUT /spaces/{space}/settings endpoint is gone.
    RoutePolicy {
        method: Method::GET,
        path: "/settings/instance",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/settings/instance",
        auth: Admin,
    },
    // Write-only secret keys (security.abuseipdb_key, security.crowdsec_key, ...):
    // never returned by GET, set/cleared one at a time so a value never has to
    // round-trip through a client that already has other keys' current values.
    RoutePolicy {
        method: Method::PUT,
        path: "/settings/instance/secrets/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/settings/instance/secrets/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/user",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/settings/user",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/settings/space/{space}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/themes/{name}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/files/{*path}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/tokens",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/structure",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/background",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/decoration",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/{name}/fonts",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/themes/{name}/fonts/{filename}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/overrides",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/export",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/import",
        auth: Admin,
    },
    // ── Protected: CSS-extension addon management ────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/addon-slots",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/addons",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/addon-preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/addon-placements",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/addon-placements",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/addon-placements",
        auth: Admin,
    },
    // ── Protected: trash ─────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/trash",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/trash/{space}/{category}/{slug}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/trash/{space}/{category}/{slug}",
        auth: Admin,
    },
    // ── Protected: git ───────────────────────────────────────────────
    // GET /git/status: Auth (inline admin-conditional redaction of remote_url, no hard gate).
    RoutePolicy {
        method: Method::GET,
        path: "/git/status",
        auth: Auth,
    },
    // git content reads run TWO gates: require_space_read + require_post_read
    // (draft/private post history is author/share-only — system admin does not
    // bypass). Multi-gate -> HandlerGated (covered by rbac_http_test git tests).
    RoutePolicy {
        method: Method::GET,
        path: "/git/history/{space}/{category}/{slug}",
        auth: HandlerGated("space-read + post-read: draft/private history is author/share-only"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/git/version/{commit_id}/{space}/{category}/{slug}",
        auth: HandlerGated("space-read + post-read: draft/private history is author/share-only"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/git/diff/{commit_id}/{space}/{category}/{slug}",
        auth: HandlerGated("space-read + post-read: draft/private history is author/share-only"),
    },
    // POST /git/restore: HandlerGated (multi-gate: require_owner_or_admin + require_space_write).
    RoutePolicy {
        method: Method::POST,
        path: "/git/restore",
        auth: HandlerGated("owner-or-admin + space-write"),
    },
    RoutePolicy {
        method: Method::POST,
        path: "/git/sync",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/git/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/git/config",
        auth: Admin,
    },
    // ── Protected: build & preview ───────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/build",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/build/{id}",
        auth: Admin,
    },
    // POST /preview: HandlerGated (require_any_space_writer — any space writer, not a named Space* gate).
    RoutePolicy {
        method: Method::POST,
        path: "/preview",
        auth: HandlerGated("require_any_space_writer"),
    },
    // ── Protected: library, bundles, components, layout, portal ──────
    RoutePolicy {
        method: Method::PUT,
        path: "/lib/{name}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/lib/{name}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/bundles/{slug}/freeze",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/media/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/media/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/components/{name}/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/layout",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/home-sections",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/home-sections/preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/home-sections/render",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/portal/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/theme-assignments",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/theme-assignments/{scope}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/theme-configs/{scope}/{key}",
        auth: Admin,
    },
    // ── Protected: session ─────────────────────────────────────────────
    RoutePolicy {
        method: Method::PATCH,
        path: "/profile",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/logout",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/me",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/auth/password",
        auth: Auth,
    },
    // ── Protected: passkey management ────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/auth/passkey/register/start",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/passkey/register/finish",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/passkeys",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/auth/passkeys/{id}",
        auth: Auth,
    },
    // ── Protected: API tokens ────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/auth/tokens",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/tokens",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/auth/tokens/{id}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/lsp-ticket",
        auth: HandlerGated("admin or per-space write role; space from request body"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/lsp/status",
        auth: Auth,
    },
    // ── Protected: preview & TOTP ────────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/preview/html",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/totp/status",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/totp/setup/start",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/auth/totp/setup/confirm",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/auth/totp",
        auth: Auth,
    },
    // ── Admin: settings export/import ────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/settings/export",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/settings/import",
        auth: Admin,
    },
    // ── Admin: audit log ─────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/audit",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/audit/user/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/audit/resource",
        auth: Admin,
    },
    // ── Admin: invitations ───────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/invitations",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/invitations",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/invitations/expired",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/invitations/update",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/invitations/{token_hash}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/invitation-themes",
        auth: Admin,
    },
    // ── Admin: git remotes ────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/git-remotes",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/git-remotes",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/git-remotes/status",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/git-remotes/{codename}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/git-remotes/{codename}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/git-remotes/{codename}/sync",
        auth: Admin,
    },
    // ── Admin: stats ─────────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/stats",
        auth: Admin,
    },
    // ── Admin: baitai job queue ───────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/baitai/jobs",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/baitai/jobs/{id}/retry",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/baitai/jobs/{id}/cancel",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/baitai/render",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/baitai/events",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/encoding/catalog",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/encoding/presets",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/encoding/presets/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/encoding/presets/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/encoding/defaults",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/encoding/submit",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/baitai/jobs/{id}/output/{format}",
        auth: Admin,
    },
    // ── Admin: media management ──────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/media",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/media/bulk-delete",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/media/bulk-move",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/media/move",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/media/migrate",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/media/download-zip",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/media/usage/{*filename}",
        auth: Admin,
    },
    // ── Admin: honeypot ──────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/honeypot",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/honeypot/{ip}",
        auth: Admin,
    },
    // ── Admin: firewall ──────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/firewall",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/firewall/allowlist",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/firewall/allowlist",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/firewall/allowlist/{ip}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/firewall/blocklist",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/firewall/blocklist",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/firewall/blocklist/{ip}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/firewall/log",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/firewall/move-to-allow",
        auth: Admin,
    },
    // ── Admin: crawlers ──────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/crawlers/robots-preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/crawlers/observation",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/crawlers/canary/verify",
        auth: Admin,
    },
    // ── Admin: user management ───────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/users",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/admin/users/{id}/role",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/users/{id}/permissions",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/users/{id}/reset_password",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/users/{id}",
        auth: Admin,
    },
    // ── Protected: caller's own per-space role ───────────────────────
    // GET /spaces/{space}/permissions/me: HandlerGated (inline logic — returns caller's own role;
    // no require_* gate function; 404s for private spaces the caller has no role in).
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/permissions/me",
        auth: HandlerGated("inline 404 for private space without role"),
    },
    // ── Space permissions: space-admin of that space (or system admin) ───
    RoutePolicy {
        method: Method::GET,
        path: "/admin/spaces/{space}/permissions",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/spaces/{space}/permissions/{user_id}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/spaces/{space}/permissions/{user_id}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/spaces",
        auth: Admin,
    },
    // Invite delegation ceiling: system admin ONLY — unlike the permissions
    // routes above (SpaceAdmin), a space-admin must not self-escalate their
    // own space's ceiling, so this stays at the instance tier.
    RoutePolicy {
        method: Method::GET,
        path: "/admin/spaces/{space}/invite-policy",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/spaces/{space}/invite-policy",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/spaces/{space}/customization-policy",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/spaces/{space}/customization-policy",
        auth: Admin,
    },
    // GET /spaces/{space}/members: HandlerGated (conditional: system admins bypass require_space_write
    // inline; handler is not a simple single-gate case).
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/members",
        auth: HandlerGated("space-write or admin bypass"),
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/members",
        auth: SpaceAdmin,
    },
    // Space-scoped invitations: space-admin of this space (or system admin).
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/invitations",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/invitations",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/spaces/{space}/invitations/{token_hash}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/media",
        auth: SpaceRead,
    },
    // ── Admin: post access control ───────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/posts/{space}/{category}/{slug}/access",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/posts/{space}/{category}/{slug}/access",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/posts/{space}/{category}/{slug}/access/{user_id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/posts/{space}/{category}/{slug}/share",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/posts/{space}/{category}/{slug}/share/revoke",
        auth: Admin,
    },
    // ── Admin: pages ─────────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/sidebars",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/sidebars",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/sidebars/targets",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/sidebars/{slug}/editor",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/sidebars/{slug}/editor",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/sidebars/{slug}/publish",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/sidebars/{slug}/preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/pages",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/templates",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/editor/catalog",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/{slug}/editor",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/pages/{slug}/editor",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/pages/{slug}/publish",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/publications/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/pages/{slug}/preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/{slug}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/pages/{slug}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/pages/{slug}",
        auth: Admin,
    },
    // ── Admin: remixes ───────────────────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/admin/remixes",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/remixes/by-file/{*filename}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/remixes/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/remixes/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/remixes/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/remixes/{id}/usage",
        auth: Admin,
    },
];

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
