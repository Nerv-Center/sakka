//! Translate Sakka's runtime policy inventory into shared route protection.
//! Worker keys and signed media capabilities retain their own handler proofs.
use crate::api::{
    ApiState, auth,
    auth_quota::AttemptBudget,
    policy::{self, AuthLevel},
    web_host::SakkaWebHost,
};
use kiban::{
    axum::{Router, http::Method, middleware::from_fn_with_state},
    limits::{RateLimit, RouteQuota},
    policy::{AccessRequirement, RouteSpec},
    server::{Maintenance, ProtectedApp, WebConfig, WebServices, protect},
};
use std::{sync::Arc, time::Duration};
/// How long a route may run before it answers 504 Gateway Timeout.
pub(crate) const ROUTE_TIMEOUT: Duration = Duration::from_secs(30);
/// How large the whole request of a media upload may be.
pub(crate) const UPLOAD_BODY_BYTES: usize = 55 * 1024 * 1024;
/// How long a media upload may run. It ends earlier once the client stops
/// sending, see [`BODY_IDLE_TIMEOUT`].
pub(crate) const UPLOAD_ROUTE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How long a request body that is received piece by piece may go without a
/// byte.
pub(crate) const BODY_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a request that moves, deletes or reads stored files may run. S3
/// storage ends each request by itself, and a batch stops at the first one
/// without an answer, so this is only above the longest batch that goes on.
pub(crate) const STORAGE_ROUTE_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);
/// The limit around every route and its access checks. Above the longest route
/// limit, so that limit is the one that ends a request.
pub(crate) const REQUEST_TIMEOUT: Duration = STORAGE_ROUTE_TIMEOUT.saturating_add(ROUTE_TIMEOUT);
/// Whether a request is a media upload. `path` has no `/api` in front.
fn is_media_upload(method: &Method, path: &str) -> bool {
    method == Method::POST && path == "/media"
}
/// The time limit of a route or of a request to it. `path` is the pattern or
/// the path of the request, without `/api` in front.
pub(crate) fn route_timeout(method: &Method, path: &str) -> Duration {
    match (method.as_str(), path) {
        _ if is_media_upload(method, path) => UPLOAD_ROUTE_TIMEOUT,
        ("DELETE", "/media/config") => ROUTE_TIMEOUT,
        ("DELETE", path) if path.starts_with("/media/") => STORAGE_ROUTE_TIMEOUT,
        (
            "POST",
            "/admin/media/bulk-delete"
            | "/admin/media/bulk-move"
            | "/admin/media/move"
            | "/admin/media/migrate"
            | "/admin/media/download-zip",
        ) => STORAGE_ROUTE_TIMEOUT,
        _ => ROUTE_TIMEOUT,
    }
}
fn spec(method: Method, path: &str, access: AccessRequirement) -> RouteSpec {
    let body_limit = match (method.as_str(), path) {
        _ if is_media_upload(&method, path) => UPLOAD_BODY_BYTES,
        ("PUT", "/media-cap/{cap}") => crate::api::media_cap_handler::MAX_CAP_BODY_BYTES,
        ("PUT", "/v1/baitai/jobs/{id}/variant/{format}") => {
            crate::api::baitai_handler::MAX_VARIANT_BYTES
        }
        ("POST", "/themes/{name}/fonts") => 15 * 1024 * 1024,
        ("POST", "/themes/import") => 10 * 1024 * 1024,
        ("POST", "/spaces/{space}/post-documents")
        | ("POST", "/spaces/{space}/post-documents/preview")
        | ("POST", "/post-documents/{postId}/preview")
        | ("PUT", "/post-documents/{postId}") => 64 * 1024 * 1024,
        ("POST", "/spaces/{space}/post-documents/import") => 16 * 1024 * 1024,
        ("POST", "/spaces/{space}/table-sources/{id}/snapshot") => 64 * 1024,
        _ => 2 * 1024 * 1024,
    };
    let timeout = route_timeout(&method, path);
    RouteSpec {
        method,
        pattern: path.into(),
        access,
        body_limit,
        timeout,
    }
}
pub(super) fn route_specs() -> Vec<RouteSpec> {
    let mut specs: Vec<_> = policy::ROUTE_POLICIES
        .iter()
        .map(|route| {
            let access = if route.auth == AuthLevel::Public {
                AccessRequirement::Public
            } else {
                AccessRequirement::HostPolicy("sakka-route".into())
            };
            spec(route.method.clone(), route.path, access)
        })
        .collect();
    for route in policy::OTHER_AUTHED_ROUTES {
        debug_assert!(!route.auth_mechanism.trim().is_empty());
        // Public at the session boundary; the existing worker/capability guard
        // still verifies its distinct proof before releasing any data.
        specs.push(spec(
            route.method.clone(),
            route.path,
            AccessRequirement::Public,
        ));
    }
    let keys: std::collections::HashSet<_> = specs
        .iter()
        .map(|route| (route.method.clone(), route.pattern.as_str()))
        .collect();
    let heads: Vec<_> = specs
        .iter()
        .filter(|route| {
            route.method == Method::GET && !keys.contains(&(Method::HEAD, route.pattern.as_str()))
        })
        .map(|route| spec(Method::HEAD, &route.pattern, route.access.clone()))
        .collect();
    specs.extend(heads);
    specs
}
pub(super) fn protect_api(
    routes: Router,
    state: ApiState,
    attempts: AttemptBudget,
    maintenance: Vec<Maintenance>,
    write_limit: Option<RateLimit>,
) -> ProtectedApp {
    let specs = route_specs();
    let routes = routes.layer(from_fn_with_state(
        state.clone(),
        crate::api::rest_of_body::read_on_signed_in,
    ));
    let mut services = services(state, attempts);
    services.maintenance = maintenance;
    if let Some(limit) = write_limit {
        let routes = specs
            .iter()
            .filter(|route| route.access != AccessRequirement::Public)
            .map(|route| (route.method.clone(), route.pattern.clone()))
            .collect();
        services.route_limits.push(RouteQuota { limit, routes });
    }
    protect(routes, &specs, services).expect("static Sakka route policy and limits")
}

pub(super) fn services(state: ApiState, attempts: AttemptBudget) -> WebServices<SakkaWebHost> {
    let config = WebConfig {
        cookie_name: Some(auth::session_cookie_name(state.is_https).into()),
        route_prefix: "/api".into(),
        network_checks: false,
        compression: false,
        request_timeout: REQUEST_TIMEOUT,
        ..WebConfig::default()
    };
    WebServices::new(
        Arc::new(SakkaWebHost::with_attempts(state, attempts)),
        config,
    )
}

pub(crate) fn general_limit(state: &ApiState) -> RateLimit {
    RateLimit::new(
        state.trusted_proxies.clone(),
        Duration::from_millis(100),
        crate::api::network_boundary::effective_burst(
            state.dev_mode,
            crate::api::network_boundary::GENERAL_BURST,
        ),
        None,
    )
    .expect("nonzero general quota")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_limit(method: Method, path: &str) -> usize {
        route_specs()
            .into_iter()
            .find(|route| route.method == method && route.pattern == path)
            .unwrap_or_else(|| panic!("{method} {path} has no route spec"))
            .body_limit
    }

    #[test]
    fn only_uploads_and_work_on_stored_files_run_longer_than_the_route_timeout() {
        const DAY: u64 = 24 * 60 * 60;
        let specs = route_specs();
        let mut longer = std::collections::HashMap::from([
            ((Method::POST, "/media"), 30 * 60),
            ((Method::DELETE, "/media/{*filename}"), DAY),
            ((Method::POST, "/admin/media/bulk-delete"), DAY),
            ((Method::POST, "/admin/media/bulk-move"), DAY),
            ((Method::POST, "/admin/media/move"), DAY),
            ((Method::POST, "/admin/media/migrate"), DAY),
            ((Method::POST, "/admin/media/download-zip"), DAY),
        ]);
        for route in &specs {
            let limit = longer
                .remove(&(route.method.clone(), route.pattern.as_str()))
                .unwrap_or(30);
            assert_eq!(
                route.timeout,
                Duration::from_secs(limit),
                "{} {}",
                route.method,
                route.pattern
            );
            assert!(route.timeout < REQUEST_TIMEOUT);
        }
        assert!(longer.is_empty(), "no such routes: {longer:?}");
    }

    // A path in `spec` that matches no route falls through to the 2 MB default
    // and rejects larger documents, so each one is checked against the inventory.
    #[test]
    fn document_routes_keep_their_own_body_limits() {
        const MIB: usize = 1024 * 1024;
        for (method, path, limit) in [
            (Method::POST, "/spaces/{space}/post-documents", 64 * MIB),
            (
                Method::POST,
                "/spaces/{space}/post-documents/preview",
                64 * MIB,
            ),
            (Method::POST, "/post-documents/{postId}/preview", 64 * MIB),
            (Method::PUT, "/post-documents/{postId}", 64 * MIB),
            (
                Method::POST,
                "/spaces/{space}/post-documents/import",
                16 * MIB,
            ),
            (
                Method::POST,
                "/spaces/{space}/table-sources/{id}/snapshot",
                64 * 1024,
            ),
            (Method::POST, "/spaces/{space}/table-sources", 2 * MIB),
            (Method::PUT, "/spaces/{space}/table-sources/{id}", 2 * MIB),
        ] {
            assert_eq!(body_limit(method.clone(), path), limit, "{method} {path}");
        }
    }
}
