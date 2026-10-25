//! Public and read-only route policy entries.
use axum::http::Method;
use super::{AuthLevel::*, RoutePolicy};

pub(super) const ROUTES: &[RoutePolicy] = &[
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
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/files/{*path}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/fonts",
        auth: Public,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/themes/{name}/manifest",
        auth: Admin,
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
        auth: Admin,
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
        auth: Admin,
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
        auth: Auth,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/lib/{name}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/bundles",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/snippets",
        auth: Admin,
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
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/portal/config",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/theme-assignments",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/theme-configs/{scope}/{key}",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/packages",
        auth: Admin,
    },
    RoutePolicy {
        method: Method::GET,
        path: "/lsp",
        auth: Public,
    },
];
