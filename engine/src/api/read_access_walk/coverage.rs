//! Every GET route has a fixture or a written exemption.

use super::fixtures::covered_routes;
use crate::api::policy::{OTHER_AUTHED_ROUTES, ROUTE_POLICIES};
use axum::http::Method;
use std::collections::BTreeSet;

/// Public site paths served outside the API router. Their fixtures request
/// them through the public site router.
pub(super) const SITE_ROUTES: &[&str] = &[
    "site:/",
    "site:/blogs/",
    "site:/blogs/{space}/",
    "site:/blogs/{space}/{category}/",
    "site:/blogs/{space}/{category}/{slug}/",
    "site:/blogs/{space}/tags/{tag}/",
    "site:/blogs/{space}/feed.xml",
    "site:/feed.xml",
    "site:/sitemap.xml",
    "site:/search-index.json",
    "site:/media/{*path}",
];

/// GET routes the walk does not request, with the reason.
pub(super) const EXEMPT: &[(&str, &str)] = &[
    (
        "/packages",
        "searches the public Typst package index; the test instance has none configured, and the route returns no seeded data",
    ),
    (
        "/auth/oidc/start/{name}",
        "redirects to a configured OpenID provider; the test instance has none, and the route returns no seeded data",
    ),
    (
        "/auth/oidc/callback",
        "completes a provider sign-in from provider state; the test instance has no provider",
    ),
    (
        "/lsp",
        "WebSocket upgrade; the walk sends plain GET requests",
    ),
    (
        "/preview/html/{token}",
        "60-second capability token for HTML its creator sent; it expires before the shared world's fixtures run",
    ),
    (
        "/preview/assets/{token}/{theme}/{*path}",
        "60-second capability token for preview assets; it expires before the shared world's fixtures run",
    ),
    (
        "/admin/baitai/jobs/{id}/output/{format}",
        "needs a finished encoding job, which needs a running baitai worker",
    ),
    (
        "/v1/baitai/jobs/next",
        "worker plane: needs a baitai-scoped worker token, which no walk actor holds",
    ),
    (
        "/v1/baitai/jobs/{id}/source",
        "worker plane: needs a baitai-scoped worker token and a leased job",
    ),
    (
        "/v1/baitai/status/{id}",
        "control plane: needs a submit-role baitai API key, which no walk actor holds",
    ),
    (
        "/media-cap/{cap}",
        "the signed capability in the path is the authorization; no walk actor holds one",
    ),
];

fn get_routes() -> BTreeSet<&'static str> {
    ROUTE_POLICIES
        .iter()
        .filter(|policy| policy.method == Method::GET)
        .map(|policy| policy.path)
        .chain(
            OTHER_AUTHED_ROUTES
                .iter()
                .filter(|route| route.method == Method::GET)
                .map(|route| route.path),
        )
        .chain(SITE_ROUTES.iter().copied())
        .collect()
}

#[test]
fn every_get_route_has_a_fixture_or_an_exemption() {
    let routes = get_routes();
    let covered: BTreeSet<&str> = covered_routes().into_iter().collect();
    let exempt: BTreeSet<&str> = EXEMPT.iter().map(|(route, _)| *route).collect();
    for (route, reason) in EXEMPT {
        assert!(
            !reason.trim().is_empty(),
            "exemption of {route} has no reason"
        );
    }
    let missing: Vec<_> = routes
        .iter()
        .filter(|route| !covered.contains(*route) && !exempt.contains(*route))
        .collect();
    let unknown: Vec<_> = covered
        .iter()
        .chain(exempt.iter())
        .filter(|route| !routes.contains(*route))
        .collect();
    let both: Vec<_> = covered.intersection(&exempt).collect();
    assert!(
        missing.is_empty() && unknown.is_empty() && both.is_empty(),
        "{} of {} GET routes have a fixture, {} are exempt.\n\
         Without fixture or exemption ({}): {missing:#?}\n\
         Fixture or exemption for an unknown route: {unknown:#?}\n\
         Both a fixture and an exemption: {both:#?}",
        covered.len(),
        routes.len(),
        exempt.len(),
        missing.len(),
    );
}
