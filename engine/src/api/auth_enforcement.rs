//! Route authorization enforcement tests.
//!
//! These tests verify that:
//! 1. Protected routes reject unauthenticated requests (401)
//! 2. Admin routes reject non-admin users (403)
//! 3. Every registered route has a policy entry (coverage)
//!
//! **If you add a new route to the router, add a corresponding entry to
//! ROUTE_POLICIES.** The `all_routes_covered` test will fail otherwise.

use super::*;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use std::collections::BTreeSet;
use tempfile::TempDir;
use tower::ServiceExt;

// ── Policy types ─────────────────────────────────────────────────────

/// Minimum auth level required for a route — the route's TRUE gate.
#[derive(Debug, Clone, Copy, PartialEq)]
enum AuthLevel {
    /// No authentication required (on the public sub-router).
    Public,
    /// Any authenticated user (on the protected sub-router).
    Auth,
    /// System admin — handler calls `require_admin()` (Phase 2: middleware).
    Admin,
    /// Space-admin of the `{space}` path param — handler calls `require_space_admin()`.
    SpaceAdmin,
    /// Space-writer of the `{space}` path param — handler calls `require_space_write()`.
    SpaceWrite,
    /// Space-reader of the `{space}` path param (auth required) — `require_space_read()`.
    SpaceRead,
    /// Gate is bespoke and stays in the handler (optional-auth, owner-or-editor,
    /// body-dependent, conditional). The string names why. Must be registered in
    /// `HANDLER_GATED_TESTED` and covered by a behavioral test.
    HandlerGated(&'static str),
}

struct RoutePolicy {
    method: Method,
    path: &'static str,
    auth: AuthLevel,
}

// ── Route policy manifest ────────────────────────────────────────────
//
// Every API route MUST have an entry here. Adding a .route() call to
// the router without a matching policy entry will fail the
// `all_routes_covered` test.

use AuthLevel::{Admin, Auth, HandlerGated, Public, SpaceAdmin, SpaceRead, SpaceWrite};

const ROUTE_POLICIES: &[RoutePolicy] = &[
    // ── Public: auth flows (rate-limited) ────────────────────────────
    RoutePolicy { method: Method::POST, path: "/auth/login",                         auth: Public },
    RoutePolicy { method: Method::POST, path: "/auth/register",                      auth: Public },
    RoutePolicy { method: Method::POST, path: "/auth/totp/verify",                   auth: Public },
    RoutePolicy { method: Method::POST, path: "/auth/passkey/authenticate/start",    auth: Public },
    RoutePolicy { method: Method::POST, path: "/auth/passkey/authenticate/finish",   auth: Public },
    RoutePolicy { method: Method::GET,  path: "/auth/oidc/start/{name}",             auth: Public },
    RoutePolicy { method: Method::GET,  path: "/auth/oidc/callback",                 auth: Public },
    RoutePolicy { method: Method::POST, path: "/auth/oidc/exchange",                 auth: Public },
    RoutePolicy { method: Method::GET,  path: "/auth/oidc/providers",                auth: Public },
    RoutePolicy { method: Method::GET,  path: "/auth/bootstrap",                     auth: Public },
    RoutePolicy { method: Method::GET,  path: "/auth/login-theme",                   auth: Public },
    RoutePolicy { method: Method::GET,  path: "/auth/invite-theme",                  auth: Public },

    // ── Public: read-only content ────────────────────────────────────
    RoutePolicy { method: Method::GET,  path: "/health",                             auth: Public },
    RoutePolicy { method: Method::GET,  path: "/invite/{token}",                     auth: Public },
    RoutePolicy { method: Method::GET,  path: "/preview/html/{token}",               auth: Public },
    RoutePolicy { method: Method::GET,  path: "/posts",                              auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces",                             auth: Public },
    // Static section vocabulary for the space Portal editor — same class of
    // metadata as /home-sections and /components.
    RoutePolicy { method: Method::GET,  path: "/spaces/section-types",               auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}",                     auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/categories",          auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/{category}/posts",    auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/{category}/posts/{slug}", auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/{category}/posts/{slug}/contributors", auth: Public },
    RoutePolicy { method: Method::GET,    path: "/spaces/{space}/{category}/posts/{slug}/shares",            auth: HandlerGated("require_post_author: author-only, 404") },
    RoutePolicy { method: Method::POST,   path: "/spaces/{space}/{category}/posts/{slug}/shares",            auth: HandlerGated("require_post_author: author-only, 404") },
    RoutePolicy { method: Method::DELETE, path: "/spaces/{space}/{category}/posts/{slug}/shares/{username}", auth: HandlerGated("require_post_author: author-only, 404") },
    RoutePolicy { method: Method::GET,  path: "/users/{identity}",                       auth: Public },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/posts/{slug}/backlinks",  auth: SpaceRead },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/posts/light",              auth: SpaceRead },
    RoutePolicy { method: Method::GET,  path: "/spaces/{space}/posts",                    auth: SpaceRead },
    RoutePolicy { method: Method::GET,  path: "/posts/readable",                          auth: HandlerGated("inline per-space + per-post RBAC filtering") },
    RoutePolicy { method: Method::GET,  path: "/media/backends",                     auth: Public },
    RoutePolicy { method: Method::GET,  path: "/tags",                               auth: Public },
    RoutePolicy { method: Method::GET,  path: "/settings",                           auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes",                             auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/files",                auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/files/{*path}",        auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/fonts",                auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/manifest",             auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/tokens",               auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/structure",            auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/card-styles",          auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/card-styles/{style}/preview", auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/section-styles",       auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/section-styles/{style}/preview", auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/hero-styles",                    auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/hero-decorators",                auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/hero-styles/{style}/preview",    auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/hero-decorators/{key}/preview",  auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/home-spaces-preview",  auth: Public },
    RoutePolicy { method: Method::GET,    path: "/themes/{name}/cards/{key}",            auth: Public },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/cards/{key}",            auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/themes/{name}/cards/{key}",            auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/themes/{name}/card-preview",           auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/themes/{name}/sections/{key}",         auth: Public },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/sections/{key}",         auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/themes/{name}/sections/{key}",         auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/themes/{name}/section-preview",        auth: Admin },
    // Auth (NOT Admin, and intentionally NOT escalated in the handler like its
    // section-/card-/home-preview siblings): theme-scoped, sample-data-only render
    // — no real or cross-space content is reachable, so there is no per-resource
    // authz to enforce. Consumed by BOTH the system-admin home editor AND per-space
    // portal editors (space-admins, gated by require_space_admin on PUT
    // /spaces/{space}/settings); an Admin gate here would lock space-admins out of
    // previewing their own space hero.
    RoutePolicy { method: Method::POST,   path: "/themes/{name}/hero-preview",           auth: Auth  },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/background",           auth: Public },
    RoutePolicy { method: Method::GET,  path: "/themes/{name}/decoration",           auth: Public },
    RoutePolicy { method: Method::GET,  path: "/theme-tokens.css",                   auth: Public },
    RoutePolicy { method: Method::GET,  path: "/addons.css",                         auth: Public },
    RoutePolicy { method: Method::GET,  path: "/lib",                                auth: Public },
    RoutePolicy { method: Method::GET,  path: "/lib/{name}",                         auth: Public },
    RoutePolicy { method: Method::GET,  path: "/bundles",                            auth: Public },
    RoutePolicy { method: Method::GET,  path: "/snippets",                           auth: Public },
    RoutePolicy { method: Method::GET,  path: "/components",                         auth: Public },
    RoutePolicy { method: Method::GET,  path: "/components/{name}/config",           auth: Public },
    RoutePolicy { method: Method::GET,  path: "/components/{name}/fixture",          auth: Public },
    RoutePolicy { method: Method::GET,  path: "/layout",                             auth: Public },
    RoutePolicy { method: Method::GET,  path: "/home-sections",                      auth: Public },
    RoutePolicy { method: Method::GET,  path: "/portal/config",                      auth: Public },
    RoutePolicy { method: Method::GET,  path: "/theme-assignments",                  auth: Public },
    RoutePolicy { method: Method::GET,  path: "/theme-configs/{scope}/{key}",        auth: Public },
    RoutePolicy { method: Method::GET,  path: "/packages",                           auth: Public },
    RoutePolicy { method: Method::GET,  path: "/lsp",                                auth: Public },

    // ── Protected: content management ────────────────────────────────
    RoutePolicy { method: Method::POST,   path: "/spaces",                                       auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/spaces/{space}",                               auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/spaces/{space}/settings",                      auth: SpaceAdmin },
    RoutePolicy { method: Method::POST,   path: "/spaces/{space}/categories",                    auth: SpaceWrite },
    RoutePolicy { method: Method::PUT,    path: "/spaces/{space}/categories/{slug}",             auth: SpaceWrite },
    RoutePolicy { method: Method::DELETE, path: "/spaces/{space}/categories/{slug}",             auth: SpaceWrite },
    RoutePolicy { method: Method::POST,   path: "/spaces/{space}/{category}/posts",              auth: HandlerGated("require_content_creator + space-write") },
    RoutePolicy { method: Method::PUT,    path: "/spaces/{space}/{category}/posts/{slug}",       auth: HandlerGated("owner-or-editor + space-write") },
    RoutePolicy { method: Method::DELETE, path: "/spaces/{space}/{category}/posts/{slug}",       auth: HandlerGated("owner-or-editor + space-write") },
    RoutePolicy { method: Method::POST,   path: "/spaces/{space}/{category}/posts/{slug}/move",  auth: HandlerGated("owner-or-editor + dual space-write") },
    RoutePolicy { method: Method::GET,    path: "/media",                                        auth: HandlerGated("inline private-file space-membership filter") },
    RoutePolicy { method: Method::POST,   path: "/media",                                        auth: HandlerGated("require_content_creator + conditional space-write") },
    RoutePolicy { method: Method::DELETE, path: "/media/{*filename}",                            auth: HandlerGated("owner-or-editor on uploaded_by") },
    RoutePolicy { method: Method::PUT,    path: "/media/visibility/{*path}",                     auth: HandlerGated("inline space-write or upload-ownership") },

    // ── Protected: settings & themes ─────────────────────────────────
    RoutePolicy { method: Method::PUT,    path: "/settings",                         auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/themes",                           auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/themes/{name}",                    auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/files/{*path}",      auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/tokens",             auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/structure",          auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/background",         auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/themes/{name}/decoration",         auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/themes/{name}/fonts",              auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/themes/{name}/fonts/{filename}",   auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/themes/{name}/overrides",          auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/themes/{name}/export",             auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/themes/import",                    auth: Admin },

    // ── Protected: CSS-extension addon management ────────────────────
    RoutePolicy { method: Method::GET,    path: "/addon-slots",                      auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/addons",                           auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/addon-preview",                    auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/addon-placements",                 auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/addon-placements",                 auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/addon-placements",                 auth: Admin },

    // ── Protected: trash ─────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/trash",                            auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/trash/{space}/{category}/{slug}",  auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/trash/{space}/{category}/{slug}",  auth: Admin },

    // ── Protected: git ───────────────────────────────────────────────
    // GET /git/status: Auth (inline admin-conditional redaction of remote_url, no hard gate).
    RoutePolicy { method: Method::GET,  path: "/git/status",                                        auth: Auth },
    // git content reads run TWO gates: require_space_read + require_post_read
    // (draft/private post history is author/share-only — system admin does not
    // bypass). Multi-gate -> HandlerGated (covered by rbac_http_test git tests).
    RoutePolicy { method: Method::GET,  path: "/git/history/{space}/{category}/{slug}",             auth: HandlerGated("space-read + post-read: draft/private history is author/share-only") },
    RoutePolicy { method: Method::GET,  path: "/git/version/{commit_id}/{space}/{category}/{slug}", auth: HandlerGated("space-read + post-read: draft/private history is author/share-only") },
    RoutePolicy { method: Method::GET,  path: "/git/diff/{commit_id}/{space}/{category}/{slug}",    auth: HandlerGated("space-read + post-read: draft/private history is author/share-only") },
    // POST /git/restore: HandlerGated (multi-gate: require_owner_or_editor + require_space_write).
    RoutePolicy { method: Method::POST, path: "/git/restore",                                       auth: HandlerGated("owner-or-editor + space-write") },
    RoutePolicy { method: Method::POST, path: "/git/sync",                                          auth: Admin },
    RoutePolicy { method: Method::GET,  path: "/git/config",                                        auth: Admin },
    RoutePolicy { method: Method::PUT,  path: "/git/config",                                        auth: Admin },

    // ── Protected: build & preview ───────────────────────────────────
    RoutePolicy { method: Method::POST, path: "/build",                              auth: Admin },
    // POST /preview: HandlerGated (require_any_space_writer — any space writer, not a named Space* gate).
    RoutePolicy { method: Method::POST, path: "/preview",                            auth: HandlerGated("require_any_space_writer") },

    // ── Protected: library, bundles, components, layout, portal ──────
    RoutePolicy { method: Method::PUT,    path: "/lib/{name}",                       auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/lib/{name}",                       auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/bundles/{slug}/freeze",            auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/media/config",                     auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/media/config",                     auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/media/config",                     auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/components/{name}/config",         auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/layout",                           auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/home-sections",                    auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/home-sections/preview",            auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/portal/config",                    auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/theme-assignments",                auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/theme-assignments/{scope}",        auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/theme-configs/{scope}/{key}",      auth: Admin },

    // ── Protected: user preferences & session ────────────────────────
    RoutePolicy { method: Method::GET,    path: "/user/preferences",                 auth: Auth },
    RoutePolicy { method: Method::PUT,    path: "/user/preferences",                 auth: Auth },
    RoutePolicy { method: Method::PATCH,  path: "/profile",                          auth: Auth },
    RoutePolicy { method: Method::POST,   path: "/auth/logout",                      auth: Auth },
    RoutePolicy { method: Method::GET,    path: "/auth/me",                          auth: Auth },
    RoutePolicy { method: Method::PUT,    path: "/auth/password",                    auth: Auth },

    // ── Protected: passkey management ────────────────────────────────
    RoutePolicy { method: Method::POST,   path: "/auth/passkey/register/start",      auth: Auth },
    RoutePolicy { method: Method::POST,   path: "/auth/passkey/register/finish",     auth: Auth },
    RoutePolicy { method: Method::GET,    path: "/auth/passkeys",                    auth: Auth },
    RoutePolicy { method: Method::DELETE, path: "/auth/passkeys/{id}",               auth: Auth },

    // ── Protected: API tokens ────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/auth/tokens",                      auth: Auth },
    RoutePolicy { method: Method::POST,   path: "/auth/tokens",                      auth: Auth },
    RoutePolicy { method: Method::DELETE, path: "/auth/tokens/{id}",                 auth: Auth },
    RoutePolicy { method: Method::POST,   path: "/auth/lsp-ticket",                  auth: HandlerGated("admin or per-space write role; space from request body") },
    RoutePolicy { method: Method::GET,    path: "/lsp/status",                       auth: Auth },

    // ── Protected: preview & TOTP ────────────────────────────────────
    RoutePolicy { method: Method::POST,   path: "/preview/html",                     auth: Auth },
    RoutePolicy { method: Method::GET,    path: "/auth/totp/status",                 auth: Auth },
    RoutePolicy { method: Method::POST,   path: "/auth/totp/setup/start",            auth: Auth },
    RoutePolicy { method: Method::POST,   path: "/auth/totp/setup/confirm",          auth: Auth },
    RoutePolicy { method: Method::DELETE, path: "/auth/totp",                        auth: Auth },

    // ── Admin: settings export/import ────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/settings/export",            auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/settings/import",            auth: Admin },

    // ── Admin: audit log ─────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/audit",                      auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/audit/user/{id}",            auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/audit/resource",             auth: Admin },

    // ── Admin: invitations ───────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/invitations",                auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/invitations",                auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/invitations/expired",        auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/invitations/update",         auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/invitations/{token_hash}",   auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/invitation-themes",          auth: Admin },

    // ── Admin: git remotes ────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/git-remotes",                 auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/git-remotes",                 auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/git-remotes/status",          auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/admin/git-remotes/{codename}",      auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/git-remotes/{codename}",      auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/git-remotes/{codename}/sync", auth: Admin },

    // ── Admin: stats ─────────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/stats",                      auth: Admin },

    // ── Admin: baitai job queue ───────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/baitai/jobs",                 auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/baitai/jobs/{id}/retry",      auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/baitai/jobs/{id}/cancel",     auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/baitai/render",               auth: Admin },

    // ── Admin: media management ──────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/media",                      auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/media/bulk-delete",          auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/media/bulk-move",            auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/media/move",                 auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/media/migrate",              auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/media/download-zip",         auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/media/usage/{*filename}",    auth: Admin },

    // ── Admin: honeypot ──────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/honeypot",                   auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/honeypot/{ip}",              auth: Admin },

    // ── Admin: firewall ──────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/firewall",                   auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/firewall/allowlist",         auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/firewall/allowlist",         auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/firewall/allowlist/{ip}",    auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/firewall/blocklist",         auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/firewall/blocklist",         auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/firewall/blocklist/{ip}",    auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/firewall/log",               auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/firewall/move-to-allow",     auth: Admin },

    // ── Admin: crawlers ──────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/crawlers/robots-preview",    auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/crawlers/canary/verify",     auth: Admin },

    // ── Admin: user management ───────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/users",                              auth: Admin },
    RoutePolicy { method: Method::PATCH,  path: "/admin/users/{id}/role",                    auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/users/{id}/permissions",             auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/admin/users/{id}/reset_password",          auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/users/{id}",                         auth: Admin },

    // ── Protected: caller's own per-space role ───────────────────────
    // GET /spaces/{space}/permissions/me: HandlerGated (inline logic — returns caller's own role;
    // no require_* gate function; 404s for private spaces the caller has no role in).
    RoutePolicy { method: Method::GET,    path: "/spaces/{space}/permissions/me",                auth: HandlerGated("inline 404 for private space without role") },

    // ── Space permissions: space-admin of that space (or system admin) ───
    RoutePolicy { method: Method::GET,    path: "/admin/spaces/{space}/permissions",             auth: SpaceAdmin },
    RoutePolicy { method: Method::PUT,    path: "/admin/spaces/{space}/permissions/{user_id}",   auth: SpaceAdmin },
    RoutePolicy { method: Method::DELETE, path: "/admin/spaces/{space}/permissions/{user_id}",   auth: SpaceAdmin },
    // GET /spaces/{space}/members: HandlerGated (conditional: system admins bypass require_space_write
    // inline; handler is not a simple single-gate case).
    RoutePolicy { method: Method::GET,    path: "/spaces/{space}/members",                       auth: HandlerGated("space-write or admin bypass") },
    RoutePolicy { method: Method::POST,   path: "/spaces/{space}/members",                       auth: SpaceAdmin },
    // Space-scoped invitations: space-admin of this space (or system admin).
    RoutePolicy { method: Method::GET,    path: "/spaces/{space}/invitations",                   auth: SpaceAdmin },
    RoutePolicy { method: Method::POST,   path: "/spaces/{space}/invitations",                   auth: SpaceAdmin },
    RoutePolicy { method: Method::DELETE, path: "/spaces/{space}/invitations/{token_hash}",      auth: SpaceAdmin },
    RoutePolicy { method: Method::GET,    path: "/spaces/{space}/media",                         auth: SpaceRead  },

    // ── Admin: post access control ───────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/posts/{space}/{category}/{slug}/access",             auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/posts/{space}/{category}/{slug}/access",             auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/posts/{space}/{category}/{slug}/access/{user_id}",   auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/posts/{space}/{category}/{slug}/share",              auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/posts/{space}/{category}/{slug}/share/revoke",       auth: Admin },

    // ── Admin: pages ─────────────────────────────────────────────────
    RoutePolicy { method: Method::GET,    path: "/admin/pages",              auth: Admin },
    RoutePolicy { method: Method::POST,   path: "/admin/pages",              auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/pages/templates",    auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/pages/{slug}",       auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/admin/pages/{slug}",       auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/pages/{slug}",       auth: Admin },

    // ── Admin: remixes ───────────────────────────────────────────────
    RoutePolicy { method: Method::POST,   path: "/admin/remixes",                   auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/remixes/by-file/{*filename}", auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/remixes/{id}",              auth: Admin },
    RoutePolicy { method: Method::PUT,    path: "/admin/remixes/{id}",              auth: Admin },
    RoutePolicy { method: Method::DELETE, path: "/admin/remixes/{id}",              auth: Admin },
    RoutePolicy { method: Method::GET,    path: "/admin/remixes/{id}/usage",        auth: Admin },
];

// ── Helpers ──────────────────────────────────────────────────────────

/// Build an AppState with auth enforcement enabled (NOT dev mode).
///
/// Sets `api_token_hash` to a real hash so the auth middleware enforces
/// authentication instead of injecting the `__dev__` fallback admin.
async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
    let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
    let token_hash =
        auth::hash_password("enforcement-test-global-token").expect("hash");
    Arc::new(AppState {
        api_token_hash: Some(token_hash),
        ..crate::serve::test_app_state(tmp, pool.clone()).await
    })
}

/// Create a user with the given role and return a raw session token.
async fn create_user_session(
    pool: &sakka_db::Pool,
    username: &str,
    role: sakka_db::users::Role,
) -> String {
    let hash = auth::hash_password("test-password-12345").expect("hash");
    let id = sakka_db::users::create(pool, username, &hash, role)
        .await
        .expect("create user");
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604800)
        .await
        .expect("create session");
    token
}

/// Convert an Axum route pattern to a concrete URI for testing.
///
/// Handlers check auth BEFORE processing path params, so the actual
/// values don't matter — we just need syntactically valid URIs.
fn test_uri(pattern: &str) -> String {
    pattern
        .replace("{space}", "s")
        .replace("{category}", "c")
        .replace("{slug}", "p")
        .replace("{name}", "n")
        .replace("{id}", "1")
        .replace("{token}", "tok")
        .replace("{token_hash}", "h")
        .replace("{ip}", "1.2.3.4")
        .replace("{filename}", "f.jpg")
        .replace("{commit_id}", "abc")
        .replace("{user_id}", "1")
        .replace("{identity}", "alice%40localhost")
        .replace("{scope}", "default")
        .replace("{key}", "k")
        .replace("{*path}", "a/b.txt")
        .replace("{*filename}", "f.jpg")
}

/// Build an HTTP request, optionally with a session cookie.
///
/// POST/PUT/PATCH/DELETE requests include `Content-Type: application/json`
/// with a `{}` body so Axum's `Json` extractor doesn't reject them with
/// 415 before the handler (and its role check) can run.
fn build_request(
    method: &Method,
    path: &str,
    cookie: Option<&str>,
) -> Request<Body> {
    let uri = test_uri(path);
    let mut builder = Request::builder().method(method.clone()).uri(&uri);
    if let Some(token) = cookie {
        builder = builder.header("cookie", format!("sakka_session={token}"));
    }
    let needs_body = method == Method::POST
        || method == Method::PUT
        || method == Method::PATCH
        || method == Method::DELETE;
    if needs_body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    }
}

// ── Tests ────────────────────────────────────────────────────────────

/// Every non-public route must return 401 when called without auth.
///
/// If this test fails, a route was placed on the public sub-router
/// that should have been on the protected sub-router.
#[tokio::test]
async fn protected_routes_reject_unauthenticated() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth != AuthLevel::Public) {
        let req = build_request(&p.method, p.path, None);
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status() != StatusCode::UNAUTHORIZED {
            failures.push(format!(
                "{} {} -> {} (expected 401)",
                p.method, p.path, resp.status()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Routes accessible without authentication:\n  {}",
        failures.join("\n  ")
    );
}

/// Admin routes must not return a success response when called by a viewer.
///
/// We check for non-2xx rather than exact 403 because some handlers
/// have Axum extractors (Json, Query) that reject malformed requests
/// with 400/415/422 before the handler body (and its `require_admin()`)
/// runs. Any non-success response means the viewer was denied.
///
/// If this test fails (a 2xx response), the admin handler is missing
/// its `require_admin(&auth_user)?;` call.
#[tokio::test]
async fn admin_routes_reject_viewer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(
        &state.pool,
        "viewer1",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (viewer must not get 2xx from admin route)",
                p.method, p.path, resp.status()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Admin routes returning success to viewer:\n  {}",
        failures.join("\n  ")
    );
}

/// Admin routes must also reject authors (not just viewers).
#[tokio::test]
async fn admin_routes_reject_author() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(
        &state.pool,
        "author1",
        sakka_db::users::Role::User,
    )
    .await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();

        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (author must not get 2xx from admin route)",
                p.method, p.path, resp.status()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Admin routes returning success to author:\n  {}",
        failures.join("\n  ")
    );
}

/// Admin routes must succeed (not 401/403) when called by an admin.
///
/// Non-auth errors (400, 404, 500) are fine — they mean auth passed
/// and the handler ran but the request was otherwise invalid (expected
/// in tests with placeholder paths and empty bodies).
#[tokio::test]
async fn admin_routes_accept_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(
        &state.pool,
        "admin1",
        sakka_db::users::Role::Admin,
    )
    .await;
    let app = router(state);

    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            failures.push(format!(
                "{} {} -> {} (should not be 401/403 for admin)",
                p.method, p.path, status
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "Admin routes rejecting admin user:\n  {}",
        failures.join("\n  ")
    );
}

/// Space-scoped routes must deny a plain authenticated user who holds no role
/// on the target space. Like `admin_routes_reject_viewer`, this uses the literal
/// `{space}` path: the per-space gate runs (the user has no role on "{space}")
/// and denies before the handler cares about the param value.
///
/// If this fails (a 2xx), the handler is missing its `require_space_*` call.
#[tokio::test]
async fn space_routes_reject_non_member() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let token = create_user_session(&state.pool, "outsider1", sakka_db::users::Role::User).await;
    let app = router(state);

    let space_levels = [SpaceAdmin, SpaceWrite, SpaceRead];
    let mut failures = Vec::new();

    for p in ROUTE_POLICIES.iter().filter(|p| space_levels.contains(&p.auth)) {
        let req = build_request(&p.method, p.path, Some(&token));
        let resp = app.clone().oneshot(req).await.unwrap();
        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (non-member must not get 2xx from a space-scoped route)",
                p.method, p.path, resp.status()
            ));
        }
    }
    assert!(failures.is_empty(),
        "Space-scoped routes returning success to a non-member:\n  {}",
        failures.join("\n  "));
}

/// Routes whose gate is bespoke (HandlerGated) and which HAVE a behavioral test
/// proving they deny the relevant unauthorized principal. Adding a route here is
/// the promise that such a test exists (in this file or rbac_http_test.rs).
const HANDLER_GATED_TESTED: &[(Method, &str)] = &[
    // POST /spaces/.../posts: write_no_space_role_post_create_denied
    (Method::POST,   "/spaces/{space}/{category}/posts"),
    // PUT /spaces/.../posts/{slug}: update_post_non_owner_non_editor_denied
    (Method::PUT,    "/spaces/{space}/{category}/posts/{slug}"),
    // DELETE /spaces/.../posts/{slug}: delete_post_non_owner_non_editor_denied
    (Method::DELETE, "/spaces/{space}/{category}/posts/{slug}"),
    // POST /spaces/.../posts/{slug}/move: move_post_non_owner_non_editor_denied
    (Method::POST,   "/spaces/{space}/{category}/posts/{slug}/move"),
    // GET /posts/readable: readable_excludes_private_space_not_joined
    (Method::GET,    "/posts/readable"),
    // GET /media: media_list_non_member_omits_private_space_files
    (Method::GET,    "/media"),
    // POST /media: media_upload_no_write_role_denied
    (Method::POST,   "/media"),
    // DELETE /media/{*filename}: media_delete_non_owner_denied
    (Method::DELETE, "/media/{*filename}"),
    // PUT /media/visibility/{*path}: media_visibility_non_owner_denied
    (Method::PUT,    "/media/visibility/{*path}"),
    // GET /git/history/...: git_history_no_role_private_space_gets_404
    (Method::GET,    "/git/history/{space}/{category}/{slug}"),
    // GET /git/version/...: git_version_no_role_private_space_gets_404
    (Method::GET,    "/git/version/{commit_id}/{space}/{category}/{slug}"),
    // GET /git/diff/...: git_diff_no_role_private_space_gets_404
    (Method::GET,    "/git/diff/{commit_id}/{space}/{category}/{slug}"),
    // POST /git/restore: git_restore_no_space_role_denied
    (Method::POST,   "/git/restore"),
    // POST /preview: preview_no_write_role_gets_403
    (Method::POST,   "/preview"),
    // GET /spaces/{space}/permissions/me: permissions_me_no_role_private_space_gets_404
    (Method::GET,    "/spaces/{space}/permissions/me"),
    // GET /spaces/{space}/members: space_members_reader_denied
    (Method::GET,    "/spaces/{space}/members"),
    // GET /spaces/.../shares: draft_author_can_share_non_author_cannot
    (Method::GET,    "/spaces/{space}/{category}/posts/{slug}/shares"),
    // POST /spaces/.../shares: draft_author_can_share_non_author_cannot
    (Method::POST,   "/spaces/{space}/{category}/posts/{slug}/shares"),
    // DELETE /spaces/.../shares/{username}: remove_share_non_author_gets_404
    (Method::DELETE, "/spaces/{space}/{category}/posts/{slug}/shares/{username}"),
    // POST /auth/lsp-ticket: lsp_ticket_no_write_role_gets_403
    (Method::POST,   "/auth/lsp-ticket"),
];

/// Every `HandlerGated` route in ROUTE_POLICIES must be registered in
/// `HANDLER_GATED_TESTED` — i.e. someone wrote a behavioral test for it. This is
/// what stops a bespoke gate from being silently dropped.
#[test]
fn handler_gated_routes_are_registered() {
    let policy: BTreeSet<(String, &str)> = ROUTE_POLICIES.iter()
        .filter(|p| matches!(p.auth, AuthLevel::HandlerGated(_)))
        .map(|p| (p.method.to_string(), p.path))
        .collect();
    let registered: BTreeSet<(String, &str)> = HANDLER_GATED_TESTED.iter()
        .map(|(m, path)| (m.to_string(), *path))
        .collect();

    let missing: Vec<_> = policy.difference(&registered).collect();
    let stale: Vec<_> = registered.difference(&policy).collect();
    assert!(missing.is_empty() && stale.is_empty(),
        "HandlerGated registry out of sync.\n  Missing a test (add after writing one): {missing:?}\n  Stale (route no longer HandlerGated): {stale:?}");
}

/// A `baitai`-scoped API token must be refused (401) on ordinary user
/// routes even when the token is valid and the owning user exists.
///
/// This exercises the real `auth_middleware` on an `AppState` with
/// `api_token_hash = Some(...)` so the dev-mode `__dev__` fallback is
/// skipped.  The positive control confirms that a `user`-scoped token
/// created the same way DOES authenticate the same route (not 401).
#[tokio::test]
async fn baitai_scoped_token_is_rejected_on_user_routes() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Create a user to own both tokens.
    let password_hash = auth::hash_password("test-password-12345").expect("hash");
    let uid = sakka_db::users::create(
        &state.pool,
        "baitai-test-user",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .expect("create user");

    // Mint a baitai-scoped token.
    let raw_baitai = "baitai-rejection-test-token";
    let hash_baitai = auth::sha256_hex(raw_baitai);
    sakka_db::api_tokens::create(
        &state.pool,
        uid,
        "encoder",
        &hash_baitai,
        "baitai",
        None,
    )
    .await
    .expect("create baitai token");

    let app = router(state.clone());

    // The baitai token must be rejected on /auth/me.
    let req = Request::builder()
        .method(Method::GET)
        .uri("/auth/me")
        .header("authorization", format!("Bearer {raw_baitai}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "baitai-scoped token must not authenticate /auth/me"
    );

    // Positive control: a user-scoped token for the same user must pass auth.
    let raw_user = "user-scoped-acceptance-token";
    let hash_user = auth::sha256_hex(raw_user);
    sakka_db::api_tokens::create(
        &state.pool,
        uid,
        "personal",
        &hash_user,
        "user",
        None,
    )
    .await
    .expect("create user token");

    let req = Request::builder()
        .method(Method::GET)
        .uri("/auth/me")
        .header("authorization", format!("Bearer {raw_user}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "user-scoped token must authenticate /auth/me (got {})",
        resp.status()
    );
    assert_ne!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "user-scoped token must not be forbidden on /auth/me (got {})",
        resp.status()
    );
}

// ── Route coverage ───────────────────────────────────────────────────

/// Extract all route path strings from the router function source.
///
/// Handles both single-line and multi-line `.route()` calls:
///   .route("/health", get(handler))           // single-line
///   .route(                                    // multi-line
///       "/spaces/{space}/categories",
///       get(handler),
///   )
fn extract_route_paths(source: &str) -> BTreeSet<String> {
    // Scope to the router function only — stop before test code.
    let fn_start = source
        .find("pub fn router(")
        .expect("pub fn router must exist in mod.rs");
    let rest = &source[fn_start..];
    // The router function ends before the next top-level item.
    let fn_end = rest
        .find("\n#[")               // #[derive], #[cfg(test)], etc.
        .or_else(|| rest.find("\npub struct "))
        .unwrap_or(rest.len());
    let fn_source = &rest[..fn_end];

    let mut paths = BTreeSet::new();
    let mut search_from = 0;
    while let Some(pos) = fn_source[search_from..].find(".route(") {
        let after_route = search_from + pos + 7; // skip .route(
        // Find the first quoted string after .route(.
        if let Some(q1) = fn_source[after_route..].find('"') {
            let path_start = after_route + q1 + 1;
            if let Some(q2) = fn_source[path_start..].find('"') {
                let path = &fn_source[path_start..path_start + q2];
                if path.starts_with('/') {
                    paths.insert(path.to_string());
                }
            }
        }
        search_from = after_route;
    }
    paths
}

/// Every `.route("...", ...)` path in the router must have a matching
/// entry in ROUTE_POLICIES.
///
/// If this test fails, you added a new route to `fn router()` in
/// `engine/src/api/mod.rs` without adding it to ROUTE_POLICIES.
/// Add the missing entry with the appropriate AuthLevel.
#[test]
fn all_routes_covered() {
    let source = include_str!("mod.rs");
    let registered = extract_route_paths(source);

    let policy_paths: BTreeSet<String> =
        ROUTE_POLICIES.iter().map(|p| p.path.to_string()).collect();

    let missing: Vec<&String> = registered
        .difference(&policy_paths)
        .collect();

    assert!(
        missing.is_empty(),
        "Routes registered in router() but missing from ROUTE_POLICIES:\n  {}\n\n\
         Add an entry for each missing route with the appropriate AuthLevel.",
        missing.iter().map(|p| format!("\"{}\"", p)).collect::<Vec<_>>().join("\n  ")
    );
}

/// No phantom entries in ROUTE_POLICIES that don't match a real route.
///
/// Catches stale policy entries after route removal or path changes.
#[test]
fn no_phantom_policies() {
    let source = include_str!("mod.rs");
    let registered = extract_route_paths(source);

    let phantoms: Vec<&str> = ROUTE_POLICIES
        .iter()
        .map(|p| p.path)
        .filter(|path| !registered.contains(*path))
        .collect();

    assert!(
        phantoms.is_empty(),
        "ROUTE_POLICIES entries with no matching route in router():\n  {}\n\n\
         Remove stale entries or fix the path to match the current router.",
        phantoms.iter().map(|p| format!("\"{}\"", p)).collect::<Vec<_>>().join("\n  ")
    );
}
