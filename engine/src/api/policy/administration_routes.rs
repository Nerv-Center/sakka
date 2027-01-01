//! Account, instance administration and operational route policy entries.
use super::{AuthLevel::*, RoutePolicy};
use axum::http::Method;

pub(super) const ROUTES: &[RoutePolicy] = &[
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/investigations",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/investigations/prepare",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/investigations",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/investigations",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/investigations/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/investigations/{id}/end",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/investigations/{id}/content",
        auth: Admin,
    },
    // ── Admin: settings export/import ────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/settings/export",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/settings/import",
        auth: Operator,
    },
    // ── Admin: audit log ─────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/audit",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/logs",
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
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/git-remotes",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/git-remotes/status",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/git-remotes/{codename}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/git-remotes/{codename}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/git-remotes/{codename}/sync",
        auth: Operator,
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
        method: Method::PATCH,
        path: "/admin/users/{id}/access",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/users/{id}/upload-allowance",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/users/{id}/permissions",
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
        auth: HandlerGated("space-write or public-space admin"),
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
    // ── Admin: home Portal ───────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/admin/home/portal/editor",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/home/portal/editor",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/home/portal/catalog",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/home/portal/preview",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/home/portal/publish",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/home/portal/publications/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/pages",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/templates",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/editor/catalog",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/{slug}/editor",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/pages/{slug}/editor",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/pages/{slug}/publish",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/publications/{id}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/pages/{slug}/preview",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/pages/{slug}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/pages/{slug}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/pages/{slug}",
        auth: Operator,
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
    // ── Admin: tag lists ─────────────────────────────────────────────
    // Editor routes reach instance lists only; a space's list is edited
    // under /settings/space/{space}/tag-lists.
    RoutePolicy {
        method: Method::GET,
        path: "/admin/tag-lists",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/tag-lists",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/tag-lists/{list}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/admin/tag-lists/{list}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/tag-lists/{list}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/tag-lists/{list}/delete-impact",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/tag-lists/{list}/kinds",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/admin/tag-lists/{list}/kinds/{kind}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/tag-lists/{list}/tags",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/tag-lists/{list}/tags",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/admin/tag-lists/{list}/tags/{tag}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/tag-lists/{list}/tags/{tag}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/tag-lists/{list}/tags/{tag}/impact",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/tag-lists/{list}/tags/{tag}/merge",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/admin/tag-lists/{list}/spaces",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/admin/tag-lists/{list}/offers/{target}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/admin/tag-lists/{list}/offers/{target}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/admin/tag-lists/{list}/offered-to-all",
        auth: Admin,
    },
];
