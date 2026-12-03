//! Which mutating routes this suite attacks, and why the rest are exempt.
//!
//! Every POST, PUT, PATCH or DELETE route in `ROUTE_POLICIES` and
//! `OTHER_AUTHED_ROUTES` needs a fixture or an exemption. A route is exempt
//! only when another suite attacks it or when it makes no lasting write; the
//! second reason holds only while a no-write fixture proves it.

use super::fixtures;
use crate::api::policy::{OTHER_AUTHED_ROUTES, ROUTE_POLICIES};
use axum::http::Method;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    /// The route creates a session, account or token; the admission suite
    /// attacks it.
    Admission,
    /// The route is worker-plane; the job-authority suite attacks it.
    JobAuthority,
    /// The route makes no lasting write; a no-write fixture shows an empty
    /// snapshot diff after a 2xx control run.
    NoLastingWrite,
}

pub(super) struct Exemption {
    pub(super) method: Method,
    pub(super) path: &'static str,
    pub(super) reason: Reason,
    /// One line on what the route does that earns the reason.
    pub(super) why: &'static str,
}

fn exempt(method: Method, path: &'static str, reason: Reason, why: &'static str) -> Exemption {
    Exemption {
        method,
        path,
        reason,
        why,
    }
}

pub(super) fn exemptions() -> Vec<Exemption> {
    use Reason::*;
    vec![
        exempt(
            Method::POST,
            "/auth/login",
            Admission,
            "password sign-in creates a session",
        ),
        exempt(
            Method::POST,
            "/auth/register",
            Admission,
            "registration creates an account and session",
        ),
        exempt(
            Method::POST,
            "/auth/totp/verify",
            Admission,
            "second-factor sign-in creates a session",
        ),
        exempt(
            Method::POST,
            "/auth/passkey/authenticate/start",
            Admission,
            "starts a passkey sign-in",
        ),
        exempt(
            Method::POST,
            "/auth/passkey/authenticate/finish",
            Admission,
            "passkey sign-in creates a session",
        ),
        exempt(
            Method::POST,
            "/auth/oidc/exchange",
            Admission,
            "OIDC sign-in creates a session",
        ),
        exempt(
            Method::POST,
            "/v1/baitai/submit",
            JobAuthority,
            "submit-key job submission",
        ),
        exempt(
            Method::POST,
            "/v1/baitai/jobs/{id}/progress",
            JobAuthority,
            "worker progress report",
        ),
        exempt(
            Method::POST,
            "/v1/baitai/jobs/{id}/complete",
            JobAuthority,
            "worker completion report",
        ),
        exempt(
            Method::POST,
            "/v1/baitai/jobs/{id}/fail",
            JobAuthority,
            "worker failure report",
        ),
        exempt(
            Method::PUT,
            "/v1/baitai/jobs/{id}/variant/{format}",
            JobAuthority,
            "worker variant upload",
        ),
        exempt(
            Method::PUT,
            "/media-cap/{cap}",
            JobAuthority,
            "signed media capability upload",
        ),
        exempt(
            Method::POST,
            "/auth/tokens",
            Admission,
            "creates a personal API token",
        ),
        exempt(
            Method::POST,
            "/auth/passkey/register/finish",
            Admission,
            "verifies an authenticator attestation and creates a passkey credential",
        ),
        exempt(
            Method::POST,
            "/auth/passkey/register/start",
            NoLastingWrite,
            "keeps a registration challenge in memory only",
        ),
        exempt(
            Method::POST,
            "/auth/totp/setup/start",
            NoLastingWrite,
            "keeps a pending authenticator secret in memory only",
        ),
        exempt(
            Method::POST,
            "/auth/lsp-ticket",
            NoLastingWrite,
            "keeps a 60 second editor ticket in memory only",
        ),
        exempt(
            Method::POST,
            "/themes/{name}/card-preview",
            NoLastingWrite,
            "renders an unsaved card and returns the page",
        ),
        exempt(
            Method::POST,
            "/themes/{name}/section-preview",
            NoLastingWrite,
            "renders an unsaved section and returns the page",
        ),
        exempt(
            Method::POST,
            "/themes/{name}/hero-preview",
            NoLastingWrite,
            "renders a hero fragment from sample items",
        ),
        exempt(
            Method::POST,
            "/admin/investigations/prepare",
            NoLastingWrite,
            "normalizes a reference and returns a deadline",
        ),
        exempt(
            Method::POST,
            "/admin/media/download-zip",
            NoLastingWrite,
            "streams a zip of existing media",
        ),
        exempt(
            Method::POST,
            "/post-documents/{postId}/preview",
            NoLastingWrite,
            "renders a saved document with unsaved changes",
        ),
        exempt(
            Method::POST,
            "/addon-preview",
            NoLastingWrite,
            "returns the combined CSS of draft placements",
        ),
        exempt(
            Method::POST,
            "/preview",
            NoLastingWrite,
            "compiles an unsaved article body and returns the page",
        ),
        exempt(
            Method::POST,
            "/preview/html",
            NoLastingWrite,
            "holds the HTML in the short-lived in-memory preview store",
        ),
        exempt(
            Method::POST,
            "/admin/crawlers/canary/verify",
            NoLastingWrite,
            "checks a canary against the stored secret without creating one",
        ),
        exempt(
            Method::POST,
            "/admin/pages/{slug}/preview",
            NoLastingWrite,
            "renders a draft page from published inputs",
        ),
        exempt(
            Method::POST,
            "/admin/sidebars/{slug}/preview",
            NoLastingWrite,
            "renders a draft sidebar from published inputs",
        ),
        exempt(
            Method::POST,
            "/spaces/{space}/pages/{key}/preview",
            NoLastingWrite,
            "renders a draft space page from published inputs",
        ),
        exempt(
            Method::POST,
            "/spaces/{space}/navigation/preview",
            NoLastingWrite,
            "renders draft space navigation from published inputs",
        ),
        exempt(
            Method::POST,
            "/spaces/{space}/portal/preview",
            NoLastingWrite,
            "renders a draft space portal from published inputs",
        ),
        exempt(
            Method::POST,
            "/home-sections/preview",
            NoLastingWrite,
            "renders draft home sections from published inputs",
        ),
        exempt(
            Method::POST,
            "/home-sections/render",
            NoLastingWrite,
            "renders home sections from published inputs",
        ),
    ]
}

const MUTATING: [Method; 4] = [Method::POST, Method::PUT, Method::PATCH, Method::DELETE];

type Route = (String, &'static str);

fn mutating_routes() -> BTreeSet<Route> {
    ROUTE_POLICIES
        .iter()
        .map(|policy| (&policy.method, policy.path))
        .chain(
            OTHER_AUTHED_ROUTES
                .iter()
                .map(|route| (&route.method, route.path)),
        )
        .filter(|(method, _)| MUTATING.contains(method))
        .map(|(method, path)| (method.to_string(), path))
        .collect()
}

/// Missing and stale entries, as printable lines.
fn walk() -> (Vec<String>, Vec<String>) {
    let routes = mutating_routes();
    let attacked: BTreeSet<Route> = fixtures::all()
        .iter()
        .map(|fixture| (fixture.method.to_string(), fixture.route))
        .collect();
    let proven_no_write: BTreeSet<Route> = fixtures::no_write_all()
        .iter()
        .map(|fixture| (fixture.method.to_string(), fixture.route))
        .collect();
    let exemptions = exemptions();
    let exempted: BTreeSet<Route> = exemptions
        .iter()
        .map(|exemption| (exemption.method.to_string(), exemption.path))
        .collect();

    let missing = routes
        .iter()
        .filter(|route| !attacked.contains(*route) && !exempted.contains(*route))
        .map(|(method, path)| format!("{method} {path}"))
        .collect();

    let mut stale = Vec::new();
    for (method, path) in &attacked {
        if !routes.contains(&(method.clone(), *path)) {
            stale.push(format!("fixture {method} {path}: not a mutating route"));
        }
        if exempted.contains(&(method.clone(), *path)) {
            stale.push(format!(
                "{method} {path}: has both a fixture and an exemption"
            ));
        }
    }
    for exemption in &exemptions {
        let route = (exemption.method.to_string(), exemption.path);
        if !routes.contains(&route) {
            stale.push(format!(
                "exemption {} {}: not a mutating route",
                route.0, route.1
            ));
        }
        if exemption.reason == Reason::NoLastingWrite && !proven_no_write.contains(&route) {
            stale.push(format!(
                "exemption {} {}: no no-write fixture proves it",
                route.0, route.1
            ));
        }
    }
    for (method, path) in &proven_no_write {
        let exempt_as_no_write = exemptions.iter().any(|exemption| {
            exemption.method.as_str() == method
                && exemption.path == *path
                && exemption.reason == Reason::NoLastingWrite
        });
        if !exempt_as_no_write {
            stale.push(format!(
                "no-write fixture {method} {path}: no matching exemption"
            ));
        }
    }
    (missing, stale)
}

#[test]
fn every_mutating_route_has_a_fixture_or_exemption() {
    let (missing, stale) = walk();
    println!("Exempt mutating routes:");
    for exemption in exemptions() {
        println!(
            "  {} {}: {:?}, {}",
            exemption.method, exemption.path, exemption.reason, exemption.why
        );
    }
    println!(
        "{} mutating routes without a fixture or exemption:",
        missing.len()
    );
    for route in &missing {
        println!("  {route}");
    }
    println!("{} stale entries:", stale.len());
    for entry in &stale {
        println!("  {entry}");
    }
    assert!(
        missing.is_empty() && stale.is_empty(),
        "{} missing, {} stale",
        missing.len(),
        stale.len()
    );
}

#[test]
fn fixtures_and_exemptions_name_existing_mutating_routes() {
    let (_, stale) = walk();
    assert!(stale.is_empty(), "stale entries: {stale:#?}");
}
