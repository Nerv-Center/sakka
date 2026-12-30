//! Authenticated and administrative route policy entries.
use super::{AuthLevel::*, RoutePolicy};
use axum::http::Method;

pub(super) const ROUTES: &[RoutePolicy] = &[
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/table-sources",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/table-sources",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/spaces/{space}/table-sources/{id}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/spaces/{space}/table-sources/{id}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/table-sources/{id}/snapshot",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/auth/capabilities",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/post-documents",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/post-documents/{postId}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/post-documents/preview",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/post-documents",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/history",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/versions",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/versions/published/{version}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/versions/drafts/{slot}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/live",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/history/{revision}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/post-documents/{postId}/restore",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/post-documents/{postId}/preview",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/post-documents/{postId}/schedule",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/post-documents/{postId}/schedule",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/post-documents/resolve/{category}/{document_slug}",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/post-documents/resolve/{category}/{document_slug}",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/post-documents/{postId}/location",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/post-documents/{postId}/publish",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/post-documents/{postId}/unpublish",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/post-documents/{postId}/discard",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/post-documents/{postId}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/post-documents/preview-context",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/history/{revision}/document",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/export",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/post-documents/import",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/post-documents/{postId}/publications/{operationId}",
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/post-documents/resolve/{category}/{document_slug}/source",
        auth: SpaceWrite,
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
        method: Method::GET,
        path: "/spaces/{space}/categories/{slug}/deletion/count",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/categories/{slug}/deletion/stop",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/categories/{slug}/deletion/resume",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/spaces/{space}/categories/{slug}/deletion/keep",
        auth: SpaceWrite,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/spaces/{space}/category-deletions",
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
        auth: HandlerGated("require_any_space_writer + conditional space-write"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media/upload-usage",
        auth: HandlerGated("require_any_space_writer"),
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/media/{*filename}",
        auth: HandlerGated("owner-or-admin + scoped space-write"),
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/media-visibility/{*path}",
        auth: HandlerGated("inline space-write or upload-ownership"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media-metadata/{*path}",
        auth: HandlerGated("inline media-list visibility"),
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/media-metadata/{*path}",
        auth: HandlerGated("inline space-write or upload-ownership"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media-tags/{*path}",
        auth: HandlerGated("inline media tag read rule"),
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/media-tags/{*path}",
        auth: HandlerGated("inline space-write or upload-ownership"),
    },
    RoutePolicy {
        method: Method::POST,
        path: "/media-tag-options",
        auth: HandlerGated("inline space-write or upload-ownership per file"),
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
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/settings/instance/secrets/{key}",
        auth: Operator,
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
    // ── Protected: a space's tag lists ───────────────────────────────
    // The attachment routes reach lists the space uses or is offered; the
    // editor routes reach only lists the space owns.
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/settings/space/{space}/tag-lists",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists/{list}/attachment",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/settings/space/{space}/tag-lists/{list}/attachment",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/settings/space/{space}/tag-lists/{list}/attachment",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists/{list}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/settings/space/{space}/tag-lists/{list}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/settings/space/{space}/tag-lists/{list}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists/{list}/delete-impact",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/settings/space/{space}/tag-lists/{list}/kinds",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/settings/space/{space}/tag-lists/{list}/kinds/{kind}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists/{list}/tags",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/settings/space/{space}/tag-lists/{list}/tags",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/settings/space/{space}/tag-lists/{list}/tags/{tag}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/settings/space/{space}/tag-lists/{list}/tags/{tag}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists/{list}/tags/{tag}/impact",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/settings/space/{space}/tag-lists/{list}/tags/{tag}/merge",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/settings/space/{space}/tag-lists/{list}/spaces",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/settings/space/{space}/tag-lists/{list}/offers/{target}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/settings/space/{space}/tag-lists/{list}/offers/{target}",
        auth: SpaceAdmin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/themes/{name}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/files/{*path}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/tokens",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/tokens",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/structure",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/structure",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/background",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/background",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/decoration",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/themes/{name}/decoration",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/{name}/fonts",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/themes/{name}/fonts/{filename}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/overrides",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/{name}/export",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/themes/import",
        auth: Operator,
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
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/addon-placements",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/addon-placements",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/addon-placements",
        auth: Operator,
    },
    // ── Protected: trash ─────────────────────────────────────────────
    RoutePolicy {
        method: Method::GET,
        path: "/trash",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::POST,
        path: "/trash/{space}/{category}/{trashed_slug}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/trash/{space}/{category}/{trashed_slug}",
        auth: Admin,
    },
    // ── Protected: git ───────────────────────────────────────────────
    // GET /git/status: editorial grant plus admin-only remote URL.
    RoutePolicy {
        method: Method::GET,
        path: "/git/status",
        auth: HandlerGated("require_any_space_writer + admin-only remote URL"),
    },
    // Historical revisions can contain earlier private drafts even when the
    // current post is public. Owners see only the current file incarnation;
    // admins retain full history for recovery after the space and post gates.
    RoutePolicy {
        method: Method::GET,
        path: "/git/history/{space}/{category}/{slug}",
        auth: HandlerGated("space-read + post-read + owner-or-admin"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/git/version/{commit_id}/{space}/{category}/{slug}",
        auth: HandlerGated("space-read + post-read + owner-or-admin"),
    },
    RoutePolicy {
        method: Method::GET,
        path: "/git/diff/{commit_id}/{space}/{category}/{slug}",
        auth: HandlerGated("space-read + post-read + owner-or-admin"),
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
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/git/config",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/git/config",
        auth: Operator,
    },
    // ── Protected: build & preview ───────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/build",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/build/{id}",
        auth: Operator,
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
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/lib/{name}",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/bundles/{slug}/freeze",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/media/config",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/media/config",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::DELETE,
        path: "/media/config",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PATCH,
        path: "/media/config",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/components/{name}/config",
        auth: Operator,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/layout",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::PUT,
        path: "/layout",
        auth: Operator,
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
        auth: Operator,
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
        auth: Admin,
    },
    // ── Protected: preview & TOTP ────────────────────────────────────
    RoutePolicy {
        method: Method::POST,
        path: "/preview/html",
        auth: HandlerGated("require_any_space_writer before preview allocation"),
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
];
