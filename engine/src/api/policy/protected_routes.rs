//! Authenticated and administrative route policy entries.
use super::{AuthLevel::*, RoutePolicy};
use axum::http::Method;

pub(super) const ROUTES: &[RoutePolicy] = &[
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
        method: Method::GET,
        path: "/themes/{name}/tokens",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/tokens",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/structure",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/structure",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/background",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/background",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/decoration",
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
        method: Method::GET,
        path: "/layout",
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
