//! Registers API routes and their authentication and request limits.

use crate::api::{
    AUTH_BURST, ApiState, RealClientIp, WRITE_BURST, addons, api_tokens_handler, audit_handler,
    auth, auth_middleware, baitai_admin_handler, baitai_control_handler, baitai_handler,
    build_handler, bundles, categories, components, crawlers_handler, effective_burst,
    encoding_handler, enforce_policy, firewall_handler, git_handler, git_remotes_handler,
    home_sections, honeypot_handler, investigations, invitations_handler, layout, lib_handler, lsp,
    media, media_cap_handler, media_config, oidc, operator_access, packages, pages_handler,
    password_handler, permissions_handler, post_access_handler, post_contributors_handler,
    post_shares_handler, posts, preview_handler, profile_handler, remix_handler, settings,
    settings_scoped, snippets, space_customization_policy_handler, space_invite_policy_handler,
    space_role_handler, spaces, stats, tags, theme_assignments_handler, theme_configs_handler,
    themes, totp_handler, trash, unauthorized_response, user_profile_handler, users_handler,
    webauthn_handler,
};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderValue, Method, Request, StatusCode, header},
    middleware::{self, Next},
    routing::{get, post},
};
use tower_governor::{GovernorLayer, governor::GovernorConfigBuilder};

pub fn router(state: ApiState) -> Router {
    let quota_burst = effective_burst(state.dev_mode, AUTH_BURST);
    router_with_auth_quota_burst(state, quota_burst)
}

pub(super) fn router_with_auth_quota_burst(state: ApiState, quota_burst: u32) -> Router {
    // Per-IP rate limits via tower_governor. GCRA semantics: replenishes one
    // token every `period`, allows bursts up to `burst_size`. Standard
    // `retry-after` + `x-ratelimit-after` headers on 429 responses.
    //
    // Idle client buckets are reclaimed every ten minutes on the blocking
    // pool. Each limiter awaits its scan before scheduling another.
    // Local-dev / e2e (dev_mode) runs the release binary but shares one loopback
    // bucket across all workers; inflate the burst so legitimate write-heavy
    // flows aren't throttled. Production (dev_mode off) keeps the base budget.
    let dev_mode = state.dev_mode;
    // The firewall + general per-IP rate limit are applied to the WHOLE app (not
    // just /api) by `apply_global_limits` in serve.rs, so a blocklisted or
    // rate-limited IP is denied the public reader site and /media too.
    let auth_governor = std::sync::Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(RealClientIp)
            .per_second(90) // 1 token / 90s = ~10 / 15min sustained
            .burst_size(effective_burst(dev_mode, AUTH_BURST))
            .finish()
            .expect("governor auth config: non-zero quota"),
    );
    let write_governor = std::sync::Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(RealClientIp)
            .per_second(1) // 60/min sustained
            .burst_size(effective_burst(dev_mode, WRITE_BURST))
            .methods(vec![
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
            ])
            .finish()
            .expect("governor write config: non-zero quota"),
    );

    // Reclaim idle auth and write buckets without resetting active budgets.
    crate::api::spawn_limiter_eviction(auth_governor.clone());
    crate::api::spawn_limiter_eviction(write_governor.clone());
    crate::api::auth_quota::spawn_cleanup(state.pool.clone());

    // Login and register: strict per-IP rate limit (auth tier, ~10/15min) +
    // Cache-Control: no-store to prevent session tokens from being cached.
    let auth_limited = Router::new()
        .route("/auth/login", post(auth::login))
        .route("/auth/register", post(auth::register))
        .route("/auth/totp/verify", post(totp_handler::verify))
        .layer(middleware::from_fn(
            |req: Request<axum::body::Body>, next: Next| async move {
                let mut res = next.run(req).await;
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-store, no-cache, must-revalidate"),
                );
                res
            },
        ))
        .layer(middleware::from_fn_with_state(
            (state.clone(), quota_burst),
            crate::api::auth_quota::admit,
        ))
        .layer(GovernorLayer::new(auth_governor.clone()));

    // Passkey authentication: strict rate limit + no-store cache, no auth.
    let passkey_auth = Router::new()
        .route(
            "/auth/passkey/authenticate/start",
            post(webauthn_handler::authenticate_start),
        )
        .route(
            "/auth/passkey/authenticate/finish",
            post(webauthn_handler::authenticate_finish),
        )
        .layer(middleware::from_fn(
            |req: Request<axum::body::Body>, next: Next| async move {
                let mut res = next.run(req).await;
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-store, no-cache, must-revalidate"),
                );
                res
            },
        ))
        .layer(middleware::from_fn_with_state(
            (state.clone(), quota_burst),
            crate::api::auth_quota::admit,
        ))
        .layer(GovernorLayer::new(auth_governor.clone()));

    // OIDC routes: start + callback redirect through the browser so they
    // can't carry Cache-Control; exchange is JSON and must not be cached.
    let oidc_routes = Router::new()
        .route("/auth/oidc/start/{name}", get(oidc::start))
        .route("/auth/oidc/callback", get(oidc::callback))
        .route("/auth/oidc/exchange", post(oidc::exchange))
        .layer(middleware::from_fn(
            |req: Request<axum::body::Body>, next: Next| async move {
                let mut res = next.run(req).await;
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-store, no-cache, must-revalidate"),
                );
                res
            },
        ))
        .layer(middleware::from_fn_with_state(
            (state.clone(), quota_burst),
            crate::api::auth_quota::admit,
        ))
        .layer(GovernorLayer::new(auth_governor.clone()));

    // Anonymous content routes receive the same UA/IP policy as reader pages.
    // Keep auth, admin and editor-control routes outside this layer.
    let public_content = Router::new()
        .route("/posts", get(posts::list_all))
        .route("/spaces", get(spaces::list))
        .route("/spaces/{space}", get(spaces::get_one))
        .route("/spaces/{space}/categories", get(categories::list))
        .route("/spaces/{space}/{category}/posts", get(posts::list))
        .route(
            "/spaces/{space}/{category}/posts/{slug}",
            get(posts::get_one),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}/contributors",
            get(post_contributors_handler::list_for_post),
        )
        .route("/users/{identity}", get(user_profile_handler::get_profile))
        .route("/tags", get(tags::list))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::serve::crawler_guard::api_middleware,
        ));

    // Read-only routes don't require auth
    let public = Router::new()
        .merge(auth_limited)
        .merge(passkey_auth)
        .merge(oidc_routes)
        .route("/auth/oidc/providers", get(oidc::list_providers))
        .route("/auth/bootstrap", get(auth::bootstrap_status))
        .route("/auth/login-theme", get(auth::login_theme))
        .route("/auth/invite-theme", get(auth::invite_theme))
        .route("/health", get(|| async { (StatusCode::OK, "ok") }))
        .route("/invite/{token}", get(invitations_handler::get_public))
        // Serve stored preview HTML (60s-TTL token is the auth).
        .route("/preview/html/{token}", get(preview_handler::get_preview))
        .route(
            "/preview/assets/{token}/{theme}/{*path}",
            get(preview_handler::get_preview_asset),
        )
        .merge(public_content)
        .route("/spaces/section-types", get(spaces::section_types))
        // NOTE: `/media` GET is intentionally NOT on the public router.
        // Anonymous callers used to receive a full filename listing — including
        // items marked private — because the handler enumerated the
        // filesystem without consulting the `media.is_private` DB column.
        // The listing endpoint is moved to the protected sub-router below
        // and filters results against `can_view_private_media`.
        .route("/settings", get(settings::get_settings))
        .route("/theme-tokens.css", get(themes::scope_tokens_css))
        .route("/addons.css", get(addons::addons_css))
        .route("/components", get(components::list_components))
        // LSP WebSocket proxy — inline auth via ?token= query param because
        // WebSocket connections cannot carry the Authorization header
        .route("/lsp", get(lsp::lsp_ws_handler));

    // Write routes require auth
    let protected = Router::new()
        .route("/auth/capabilities", get(operator_access::capabilities))
        .route("/media/backends", get(media::list_backends))
        .route("/spaces", post(spaces::create))
        .route(
            "/spaces/{space}",
            axum::routing::put(spaces::update_authorized),
        )
        .route("/spaces/{space}/categories", post(categories::create))
        .route(
            "/spaces/{space}/categories/{slug}",
            axum::routing::put(categories::update).delete(categories::delete),
        )
        .route("/spaces/{space}/{category}/posts", post(posts::create))
        .route(
            "/spaces/{space}/{category}/posts/{slug}",
            axum::routing::put(posts::update).delete(posts::delete),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}/move",
            post(posts::move_post),
        )
        // Read-only but auth-gated: drafts + private posts must not leak to anonymous callers.
        .route(
            "/spaces/{space}/posts/{slug}/backlinks",
            get(posts::list_backlinks),
        )
        .route(
            "/spaces/{space}/table-sources",
            get(crate::api::table_sources::list)
                .post(crate::api::table_sources::create)
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/spaces/{space}/table-sources/{id}",
            axum::routing::put(crate::api::table_sources::update)
                .delete(crate::api::table_sources::disable)
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/spaces/{space}/table-sources/{id}/snapshot",
            post(crate::api::table_sources::snapshot).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/spaces/{space}/post-documents/preview-context",
            get(crate::api::post_documents::preview_context),
        )
        .route(
            "/post-documents/{postId}/history/{revision}/document",
            get(crate::api::post_documents::revision_document),
        )
        .route(
            "/spaces/{space}/post-documents/preview",
            post(crate::api::post_documents::preview_new)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/spaces/{space}/post-documents",
            get(crate::api::post_documents::list)
                .post(crate::api::post_documents::create)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/post-documents/{postId}/schedule",
            axum::routing::put(crate::api::post_documents::schedule_post)
                .delete(crate::api::post_documents::cancel_schedule),
        )
        .route(
            "/spaces/{space}/post-documents/resolve/{category}/{slug}/source",
            get(crate::api::post_documents::download_source),
        )
        .route(
            "/spaces/{space}/post-documents/resolve/{category}/{slug}",
            get(crate::api::post_documents::resolve).post(crate::api::post_documents::adopt),
        )
        .route(
            "/post-documents/{postId}/location",
            axum::routing::put(crate::api::post_documents::move_document),
        )
        .route(
            "/post-documents/{postId}/publications/{operationId}",
            get(crate::api::post_documents::publication_status),
        )
        .route(
            "/post-documents/{postId}/publish",
            post(crate::api::post_documents::publish_post),
        )
        .route(
            "/post-documents/{postId}/proposals",
            get(crate::api::post_documents::proposals),
        )
        .route(
            "/post-documents/{postId}/proposals/{sourceHash}",
            get(crate::api::post_documents::proposal),
        )
        .route(
            "/post-documents/{postId}/proposals/{sourceHash}/accept",
            post(crate::api::post_documents::accept_proposal),
        )
        .route(
            "/post-documents/{postId}/export",
            get(crate::api::post_documents::export_revision),
        )
        .route(
            "/spaces/{space}/post-documents/import",
            post(crate::api::post_documents::restore_bundle)
                .layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/post-documents/{postId}/history",
            get(crate::api::post_documents::history),
        )
        .route(
            "/post-documents/{postId}/history/{revision}",
            get(crate::api::post_documents::revision),
        )
        .route(
            "/post-documents/{postId}/restore",
            post(crate::api::post_documents::restore),
        )
        .route(
            "/post-documents/{postId}/preview",
            post(crate::api::post_documents::preview)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/post-documents/{postId}",
            get(crate::api::post_documents::get)
                .put(crate::api::post_documents::save)
                .delete(crate::api::post_documents::tombstone)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route("/spaces/{space}/posts/light", get(posts::list_lightweight))
        // Per-space management list: full PostEntry rows, RBAC-scoped to what
        // the caller may read (own drafts + private members' content included).
        .route(
            "/spaces/{space}/posts",
            get(posts::list_in_space)
                .layer(middleware::map_response(posts::private_inventory_response)),
        )
        // Cross-space management list: the house-level counterpart to the
        // per-space list above. Same per-post RBAC, aggregated over every space
        // the caller can read (own drafts + joined private spaces included).
        .route(
            "/posts/readable",
            get(posts::list_readable)
                .layer(middleware::map_response(posts::private_inventory_response)),
        )
        .route(
            "/media",
            get(media::list)
                .post(media::upload)
                .layer(DefaultBodyLimit::max(55 * 1024 * 1024)),
        )
        .route("/media/{*filename}", axum::routing::delete(media::delete))
        .route(
            "/media/visibility/{*path}",
            axum::routing::put(media::set_visibility),
        )
        .route(
            "/settings/instance",
            get(settings_scoped::get_instance_settings)
                .patch(settings_scoped::patch_instance_settings),
        )
        .route(
            "/settings/instance/secrets/{key}",
            axum::routing::put(settings_scoped::put_instance_secret)
                .delete(settings_scoped::delete_instance_secret),
        )
        .route(
            "/settings/user",
            get(settings_scoped::get_user_settings).patch(settings_scoped::patch_user_settings),
        )
        .route(
            "/settings/space/{space}",
            get(settings_scoped::get_space_settings)
                .patch(settings_scoped::patch_space_settings_authorized),
        )
        .route("/themes", get(themes::list).post(themes::create))
        .route("/themes/{name}", axum::routing::delete(themes::delete))
        .route("/themes/{name}/files", get(themes::list_files))
        .route("/themes/{name}/manifest", get(themes::get_manifest))
        .route(
            "/themes/{name}/files/{*path}",
            get(themes::get_file).put(themes::update_file),
        )
        .route(
            "/themes/{name}/cards/{key}",
            get(themes::get_card)
                .put(themes::put_card)
                .delete(themes::delete_card),
        )
        // Live preview of an in-progress card (the editor POSTs {key, spec, css}).
        // Admin-gated in-handler; renders unsaved edits, unlike the GET catalog tile.
        .route("/themes/{name}/card-preview", post(themes::card_preview))
        .route(
            "/themes/{name}/sections/{key}",
            get(themes::get_section)
                .put(themes::put_section)
                .delete(themes::delete_section),
        )
        // Live preview of an in-progress section (the editor POSTs {key, spec, css}).
        // Admin-gated in-handler; the same restrictive CSP as the card-preview.
        .route(
            "/themes/{name}/section-preview",
            post(themes::section_preview),
        )
        // Live preview of a hero section's props: renders the real partial with
        // sample items and returns the bare fragment for the portal editor.
        // Auth-gated (editor feature, sample data only — not Admin).
        .route("/themes/{name}/hero-preview", post(themes::hero_preview))
        .route(
            "/themes/{name}/tokens",
            get(themes::get_tokens).put(themes::put_tokens),
        )
        .route(
            "/themes/{name}/structure",
            get(themes::get_structure).put(themes::put_structure),
        )
        .route(
            "/themes/{name}/background",
            get(themes::get_background).put(themes::put_background),
        )
        .route(
            "/themes/{name}/decoration",
            get(themes::get_decoration).put(themes::put_decoration),
        )
        .route(
            "/themes/{name}/fonts",
            get(themes::list_fonts)
                .post(themes::upload_font)
                .layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route("/themes/{name}/card-styles", get(themes::get_card_styles))
        .route(
            "/themes/{name}/card-styles/{style}/preview",
            get(themes::card_style_preview),
        )
        .route(
            "/themes/{name}/section-styles",
            get(themes::get_section_styles),
        )
        .route(
            "/themes/{name}/section-styles/{style}/preview",
            get(themes::section_style_preview),
        )
        .route("/themes/{name}/hero-styles", get(themes::get_hero_styles))
        .route(
            "/themes/{name}/hero-decorators",
            get(themes::get_hero_decorators),
        )
        .route(
            "/themes/{name}/hero-styles/{style}/preview",
            get(themes::hero_style_preview),
        )
        .route(
            "/themes/{name}/hero-decorators/{key}/preview",
            get(themes::hero_decorator_preview),
        )
        .route(
            "/themes/{name}/home-spaces-preview",
            get(themes::home_spaces_preview),
        )
        .route(
            "/themes/{name}/fonts/{filename}",
            axum::routing::delete(themes::delete_font),
        )
        // All scopes' token overrides for a theme — the customization-map audit
        // surface (admin-gated in-handler).
        .route("/themes/{name}/overrides", get(themes::get_overrides))
        // Export a theme directory as a downloadable zip (admin-gated in-handler).
        .route("/themes/{name}/export", get(themes::export))
        // Import a theme from an uploaded zip. 10 MB body cap (zip-bomb defense
        // continues inside the handler: uncompressed-size + entry-count caps).
        .route(
            "/themes/import",
            post(themes::import).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        // CSS-extension addon management (admin-gated in-handler) — drives the
        // /admin/addons editor.
        .route("/addon-slots", get(addons::list_slots))
        .route("/addons", get(addons::list_addon_types))
        .route("/addon-preview", post(addons::preview_addons))
        .route(
            "/addon-placements",
            get(addons::list_placements)
                .put(addons::put_placement)
                .delete(addons::delete_placement),
        )
        .route(
            "/trash/{space}/{category}/{slug}",
            post(trash::restore).delete(trash::destroy_route),
        )
        .route("/trash", get(trash::list))
        .route("/git/status", get(git_handler::get_status))
        .route(
            "/git/history/{space}/{category}/{slug}",
            get(git_handler::get_history),
        )
        .route(
            "/git/version/{commit_id}/{space}/{category}/{slug}",
            get(git_handler::get_version),
        )
        .route(
            "/git/diff/{commit_id}/{space}/{category}/{slug}",
            get(git_handler::get_diff),
        )
        .route("/build", post(build_handler::trigger_build))
        .route("/build/{id}", get(build_handler::build_status))
        .route("/preview", post(build_handler::preview))
        .route("/git/restore", post(git_handler::restore))
        .route("/git/sync", post(git_handler::trigger_sync))
        .route(
            "/git/config",
            get(git_handler::get_config).put(git_handler::update_config),
        )
        .route("/lib", get(lib_handler::list))
        .route("/bundles", get(bundles::list_bundles))
        .route("/packages", get(packages::search_packages))
        .route("/snippets", get(snippets::list_snippets))
        .route(
            "/lib/{name}",
            get(lib_handler::get_one)
                .put(lib_handler::update)
                .delete(lib_handler::delete),
        )
        .route(
            "/bundles/{slug}/freeze",
            axum::routing::put(bundles::freeze_bundle),
        )
        .route(
            "/media/config",
            get(media_config::get_config)
                .put(media_config::update_config)
                .delete(media_config::delete_backend),
        )
        .route(
            "/components/{name}/config",
            get(components::get_config).put(components::update_config),
        )
        .route("/components/{name}/fixture", get(components::fixture))
        .route(
            "/layout",
            get(layout::get_layout).put(layout::update_layout),
        )
        .route(
            "/home-sections",
            get(home_sections::get_home_sections).put(home_sections::update_home_sections),
        )
        .route("/home-sections/preview", post(home_sections::preview_home))
        .route(
            "/home-sections/render",
            post(home_sections::render_home_endpoint),
        )
        .route(
            "/portal/config",
            get(home_sections::get_portal_config).put(home_sections::update_portal_config),
        )
        .route(
            "/theme-assignments",
            get(theme_assignments_handler::list_assignments)
                .put(theme_assignments_handler::set_assignment),
        )
        .route(
            "/theme-assignments/{scope}",
            axum::routing::delete(theme_assignments_handler::delete_assignment),
        )
        .route(
            "/theme-configs/{scope}/{key}",
            get(theme_configs_handler::get_config).put(theme_configs_handler::set_config),
        )
        .route(
            "/profile",
            axum::routing::patch(profile_handler::update_profile),
        )
        .route("/admin/settings/export", get(settings::export_settings))
        .route("/admin/settings/import", post(settings::import_settings))
        .route("/admin/audit", get(audit_handler::list))
        .route("/admin/audit/user/{id}", get(audit_handler::list_for_user))
        .route(
            "/admin/audit/resource",
            get(audit_handler::list_for_resource),
        )
        .route(
            "/admin/invitations",
            get(invitations_handler::list).post(invitations_handler::create),
        )
        .route(
            "/admin/invitations/expired",
            axum::routing::delete(invitations_handler::purge_expired),
        )
        .route(
            "/admin/invitations/update",
            post(invitations_handler::update_invitation),
        )
        .route(
            "/admin/invitations/{token_hash}",
            axum::routing::delete(invitations_handler::revoke),
        )
        .route(
            "/admin/invitation-themes",
            get(invitations_handler::list_themes),
        )
        // Git remotes (named per-space content push targets) — admin only.
        .route(
            "/admin/git-remotes",
            get(git_remotes_handler::list).post(git_remotes_handler::create),
        )
        .route(
            "/admin/git-remotes/status",
            get(git_remotes_handler::status),
        )
        .route(
            "/admin/git-remotes/{codename}",
            axum::routing::put(git_remotes_handler::update).delete(git_remotes_handler::delete),
        )
        .route(
            "/admin/git-remotes/{codename}/sync",
            post(git_remotes_handler::sync),
        )
        .route("/admin/stats", get(stats::get_stats))
        .route("/admin/baitai/jobs", get(baitai_admin_handler::list_jobs))
        .route(
            "/admin/baitai/jobs/{id}/retry",
            post(baitai_admin_handler::retry_job),
        )
        .route(
            "/admin/baitai/jobs/{id}/cancel",
            post(baitai_admin_handler::cancel_job),
        )
        .route(
            "/admin/baitai/render",
            post(baitai_admin_handler::render_job),
        )
        .route(
            "/admin/encoding/catalog",
            get(encoding_handler::get_catalog),
        )
        .route(
            "/admin/encoding/presets",
            post(encoding_handler::create_preset),
        )
        .route(
            "/admin/encoding/presets/{id}",
            axum::routing::put(encoding_handler::update_preset)
                .delete(encoding_handler::delete_preset),
        )
        .route(
            "/admin/encoding/defaults",
            axum::routing::put(encoding_handler::set_default),
        )
        .route("/admin/encoding/submit", post(encoding_handler::submit))
        .route(
            "/admin/baitai/jobs/{id}/output/{format}",
            get(baitai_admin_handler::get_output),
        )
        .route("/admin/baitai/events", get(baitai_admin_handler::events))
        .route("/admin/media", get(media::list_admin))
        .route(
            "/admin/investigations/prepare",
            post(investigations::prepare),
        )
        .route(
            "/admin/investigations",
            get(investigations::list).post(investigations::create),
        )
        .route("/admin/investigations/{id}", get(investigations::get))
        .route("/admin/investigations/{id}/end", post(investigations::end))
        .route(
            "/spaces/{space}/investigations",
            get(investigations::space_activity),
        )
        .route(
            "/admin/investigations/{id}/content",
            get(investigations::read_content),
        )
        .route("/admin/media/bulk-delete", post(media::bulk_delete))
        .route("/admin/media/bulk-move", post(media::bulk_move))
        .route("/admin/media/move", post(media::move_file))
        .route("/admin/media/migrate", post(media::migrate))
        .route("/admin/media/download-zip", post(media::download_zip))
        .route("/admin/media/usage/{*filename}", get(media::usage))
        .route("/admin/remixes", post(remix_handler::create))
        .route(
            "/admin/remixes/by-file/{*filename}",
            get(remix_handler::list_for_file),
        )
        .route(
            "/admin/remixes/{id}",
            get(remix_handler::get_one)
                .put(remix_handler::update)
                .delete(remix_handler::delete),
        )
        .route("/admin/remixes/{id}/usage", get(remix_handler::usage))
        .route("/admin/honeypot", get(honeypot_handler::list))
        .route(
            "/admin/honeypot/{ip}",
            axum::routing::delete(honeypot_handler::unblock),
        )
        .route("/admin/firewall", get(firewall_handler::get_status))
        .route(
            "/admin/firewall/allowlist",
            get(firewall_handler::list_allowlist).post(firewall_handler::add_allowlist),
        )
        .route(
            "/admin/firewall/allowlist/{ip}",
            axum::routing::delete(firewall_handler::remove_allowlist),
        )
        .route(
            "/admin/firewall/blocklist",
            get(firewall_handler::list_blocklist).post(firewall_handler::add_blocklist),
        )
        .route(
            "/admin/firewall/blocklist/{ip}",
            axum::routing::delete(firewall_handler::remove_blocklist),
        )
        .route(
            "/admin/firewall/log",
            get(firewall_handler::get_connection_log),
        )
        .route(
            "/admin/firewall/move-to-allow",
            post(firewall_handler::move_to_allow),
        )
        .route(
            "/admin/crawlers/robots-preview",
            get(crawlers_handler::robots_preview),
        )
        .route(
            "/admin/crawlers/observation",
            get(crawlers_handler::observation_status),
        )
        .route(
            "/admin/crawlers/canary/verify",
            post(crawlers_handler::canary_verify),
        )
        .merge(pages_handler::routes())
        .merge(crate::api::space_portals::routes())
        .merge(crate::api::space_pages::routes())
        .merge(crate::api::space_navigation::routes())
        .route(
            "/auth/password",
            axum::routing::put(password_handler::change_password_handler),
        )
        .route("/admin/users", get(users_handler::list))
        .route(
            "/admin/users/{id}/role",
            axum::routing::patch(users_handler::update_role),
        )
        .route(
            "/admin/users/{id}/permissions",
            get(permissions_handler::list_for_user),
        )
        .route(
            "/admin/users/{id}",
            axum::routing::delete(users_handler::delete),
        )
        // Caller's own per-space role (any authenticated user, not admin-only)
        .route(
            "/spaces/{space}/permissions/me",
            get(space_role_handler::get_my_permission),
        )
        .route(
            "/admin/spaces/{space}/permissions",
            get(permissions_handler::list_for_space),
        )
        .route(
            "/admin/spaces/{space}/permissions/{user_id}",
            axum::routing::put(permissions_handler::set).delete(permissions_handler::delete),
        )
        // Per-space invite delegation ceiling — instance admin ONLY (enforced
        // by enforce_policy via the Admin classification in policy.rs; unlike
        // the permissions routes above, a space-admin of this space cannot
        // self-escalate their own ceiling). Governs the highest per-space
        // role a space-admin may grant, via a direct permission PUT
        // (permissions_handler::check_role_ceiling) or an invite token
        // (invitations_handler::create_for_space) — both share this ceiling.
        .route(
            "/admin/spaces",
            get(space_customization_policy_handler::list_admin_spaces),
        )
        .route(
            "/admin/spaces/{space}/invite-policy",
            get(space_invite_policy_handler::get_invite_policy)
                .put(space_invite_policy_handler::set_invite_policy),
        )
        .route(
            "/admin/spaces/{space}/customization-policy",
            get(space_customization_policy_handler::get_customization_policy)
                .put(space_customization_policy_handler::set_customization_policy),
        )
        // Space members — list (share suggestions, writers) + invite-by-username
        // (space-admin). The handlers gate themselves per-space.
        .route(
            "/spaces/{space}/members",
            get(permissions_handler::list_members).post(permissions_handler::invite_member),
        )
        // Space-scoped invitations — space-admin of this space (or instance
        // admin). The handlers enforce require_space_admin + the trust model
        // (forced scope, role ceiling, caps); this layer only needs Auth.
        .route(
            "/spaces/{space}/invitations",
            get(invitations_handler::list_for_space).post(invitations_handler::create_for_space),
        )
        .route(
            "/spaces/{space}/invitations/{token_hash}",
            axum::routing::delete(invitations_handler::revoke_for_space),
        )
        // Per-space media — readable-scoped contributor listing (the
        // non-admin counterpart to GET /admin/media?space=). The handler
        // gates on require_space_read (404 for unreadable private spaces).
        .route("/spaces/{space}/media", get(media::list_for_space))
        // Post access control
        .route(
            "/admin/posts/{space}/{category}/{slug}/access",
            get(post_access_handler::list_access).post(post_access_handler::grant_access),
        )
        .route(
            "/admin/posts/{space}/{category}/{slug}/access/{user_id}",
            axum::routing::delete(post_access_handler::revoke_access),
        )
        .route(
            "/admin/posts/{space}/{category}/{slug}/share",
            post(post_access_handler::create_share_link),
        )
        .route(
            "/admin/posts/{space}/{category}/{slug}/share/revoke",
            post(post_access_handler::revoke_share_links),
        )
        // Author-driven draft sharing (post_shares; author-gated per-handler)
        .route(
            "/spaces/{space}/{category}/posts/{slug}/shares",
            get(post_shares_handler::list_shares).post(post_shares_handler::add_share),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}/shares/{username}",
            axum::routing::delete(post_shares_handler::remove_share),
        )
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route(
            "/auth/passkey/register/start",
            post(webauthn_handler::register_start),
        )
        .route(
            "/auth/passkey/register/finish",
            post(webauthn_handler::register_finish),
        )
        .route("/auth/passkeys", get(webauthn_handler::list_passkeys))
        .route(
            "/auth/passkeys/{id}",
            axum::routing::delete(webauthn_handler::delete_passkey),
        )
        .route(
            "/auth/tokens",
            get(api_tokens_handler::list).post(api_tokens_handler::create),
        )
        .route(
            "/auth/tokens/{id}",
            axum::routing::delete(api_tokens_handler::delete),
        )
        // Issues a short-lived single-use ticket for the LSP WebSocket URL.
        // Prevents the session token from appearing in proxy logs / browser history.
        .route("/auth/lsp-ticket", post(auth::lsp_ticket))
        // Diagnostic: report whether the tinymist binary is resolvable.
        // Surfaced in the admin Content settings UI so operators can see the
        // resolved path without dropping to a terminal.
        .route("/lsp/status", get(lsp::lsp_status))
        // Store preview HTML and return a single-use token for the theme editor iframe.
        .route("/preview/html", post(preview_handler::store_preview))
        .route("/auth/totp/status", get(totp_handler::status))
        .route("/auth/totp/setup/start", post(totp_handler::setup_start))
        .route(
            "/auth/totp/setup/confirm",
            post(totp_handler::setup_confirm),
        )
        .route(
            "/auth/totp",
            axum::routing::delete(totp_handler::delete_totp),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            enforce_policy,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        // Write tier: 60/min per IP, restricted to mutation methods only.
        // The `methods()` filter on the GovernorConfig means GET/HEAD/OPTIONS
        // pass through without counting toward the burst.
        .layer(GovernorLayer::new(write_governor.clone()));

    // These sub-routers are merged OUTSIDE `protected`, so the `enforce_policy`
    // + `auth_middleware` layers above do NOT apply to them — each authenticates
    // by its own mechanism. Because their routes live in other files, the
    // `all_routes_covered` scan of `fn router()` cannot see them; every route
    // here MUST therefore be declared on `policy::OTHER_AUTHED_ROUTES` (enforced
    // by the `auth_enforcement` tests) so nothing lands silently ungoverned.
    public
        .merge(protected)
        .merge(baitai_handler::baitai_routes(state.clone()))
        .merge(baitai_control_handler::baitai_control_routes(state.clone()))
        // Byte plane: capability-authenticated media GET/PUT. No auth layer — the
        // signed cap in the path IS the authorization (presigned-URL pattern).
        .merge(media_cap_handler::media_cap_routes())
        // Unknown paths and wrong-method requests both return the same 401 as
        // missing-token requests on protected routes. Without this, an attacker
        // can probe `/api/admin/foo` (returns 401 from the auth middleware on
        // a real-but-unauthorized protected path) vs `/api/totally-fake`
        // (returns 404 from axum's default fallback) to map the public/protected
        // partition without ever authenticating. Same response everywhere closes
        // the oracle; resource-not-found 404s from inside handlers are
        // unaffected (those still return 404).
        .fallback(|| async { unauthorized_response() })
        .method_not_allowed_fallback(|| async { unauthorized_response() })
        // 2 MB default body limit (media upload overrides to 55 MB above)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        // NOTE: the ClientIp injection + firewall + reputation and the general
        // per-IP rate limit are NOT applied here — they wrap the whole app via
        // `apply_global_limits` (serve.rs) so they cover the public reader site
        // and /media, not only /api. The auth-tier and write-tier governors above
        // stay route-scoped.
        .with_state(state)
}
