//! Route coverage: every registered route has a policy entry, and
//! serve.rs's top-level router stays pinned to its allowlist.

use super::*;

// ── Route coverage ───────────────────────────────────────────────────

/// Extract (METHOD, path) pairs from every `.route("...", <methodrouter>)` in
/// the router-builder function named by `fn_marker` (e.g. `"pub fn router("`,
/// or `"pub fn baitai_routes("` for a merged sub-router in another file). A path
/// can register multiple methods via chaining (`get(h).post(h2)`); each becomes
/// its own pair. Quote-aware paren-matching bounds each `.route(...)` so a later
/// route's method isn't misattributed. The function body is bounded by the next
/// `\n#[` (attribute, e.g. `#[cfg(test)]`) or `\npub struct ` — the item that
/// follows every router-builder fn in these files.
fn extract_route_methods(source: &str, fn_marker: &str) -> BTreeSet<(String, String)> {
    let fn_start = source
        .find(fn_marker)
        .unwrap_or_else(|| panic!("{fn_marker} must exist in the given source"));
    let rest = &source[fn_start..];
    let fn_end = rest
        .find("\n#[")
        .or_else(|| rest.find("\npub struct "))
        .unwrap_or(rest.len());
    let fn_source = &rest[..fn_end];
    let bytes = fn_source.as_bytes();

    let mut out = BTreeSet::new();
    let mut i = 0usize;
    while let Some(pos) = fn_source[i..].find(".route(") {
        let open = i + pos + ".route(".len() - 1; // index of the '('
        // Quote-aware paren-match to this .route(...)'s closing ')'.
        let (mut depth, mut j, mut in_str, mut esc, mut close) = (0i32, open, false, false, open);
        while j < bytes.len() {
            let c = bytes[j] as char;
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
            } else {
                match c {
                    '"' => in_str = true,
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = j;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            j += 1;
        }
        let seg = &fn_source[open..=close]; // ("path", <methodrouter>)
        if let Some(q1) = seg.find('"')
            && let Some(q2) = seg[q1 + 1..].find('"')
        {
            let path = &seg[q1 + 1..q1 + 1 + q2];
            if path.starts_with('/') {
                for (tok, m) in [
                    ("get(", "GET"),
                    ("post(", "POST"),
                    ("put(", "PUT"),
                    ("delete(", "DELETE"),
                    ("patch(", "PATCH"),
                ] {
                    if seg.contains(tok) {
                        out.insert((m.to_string(), path.to_string()));
                    }
                }
            }
        }
        i = close + 1;
    }
    out
}

/// Every `.route("...", ...)` path+method in the router must have a matching
/// entry in ROUTE_POLICIES.
///
/// If this test fails, you added a new route to `fn router()` in
/// `engine/src/api/mod.rs` without adding it to ROUTE_POLICIES.
/// Add the missing entry with the appropriate AuthLevel.
#[test]
fn all_routes_covered() {
    let registered = protected_route_methods();
    let policy: BTreeSet<(String, String)> = ROUTE_POLICIES
        .iter()
        .map(|p| (p.method.to_string(), p.path.to_string()))
        .collect();
    let missing: Vec<_> = registered.difference(&policy).collect();
    assert!(
        missing.is_empty(),
        "Router (method, path) missing from ROUTE_POLICIES (would fail-closed 403 at runtime):\n  {missing:?}"
    );
}

fn protected_route_methods() -> BTreeSet<(String, String)> {
    let mut routes = extract_route_methods(include_str!("../routes.rs"), "fn build_api(");
    routes.extend(extract_route_methods(
        include_str!("../pages_handler/routes.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("../space_portals.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("../home_portal.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("../space_pages.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("../space_navigation.rs"),
        "pub fn routes(",
    ));
    routes.extend(extract_route_methods(
        include_str!("../tag_lists.rs"),
        "pub fn routes(",
    ));
    routes
}

/// (METHOD, path) pairs served by the sub-routers merged into `router()` OUTSIDE
/// the `protected` router — the baitai worker plane, the baitai control plane,
/// and the media-cap byte plane. These are defined in their own files, so the
/// `extract_route_methods(mod.rs, "pub fn router(")` scan above never sees them;
/// they bypass `enforce_policy` entirely and authenticate by their own mechanism.
fn merged_subrouter_routes() -> BTreeSet<(String, String)> {
    let mut out = extract_route_methods(
        include_str!("../baitai_handler.rs"),
        "pub fn baitai_routes(",
    );
    out.extend(extract_route_methods(
        include_str!("../baitai_control_handler.rs"),
        "pub fn baitai_control_routes(",
    ));
    out.extend(extract_route_methods(
        include_str!("../media_cap_handler.rs"),
        "pub fn media_cap_routes(",
    ));
    out
}

/// The merged sub-routers bypass `enforce_policy`, so each of their routes must
/// be declared on the `policy::OTHER_AUTHED_ROUTES` allowlist (with its real auth
/// mechanism) instead of in `ROUTE_POLICIES`. This test pins the allowlist to be
/// EXACTLY the set of routes those merged modules actually serve — no more, no
/// less.
///
/// This closes the coverage hole `all_routes_covered` left open: it scans only
/// `fn router()`, so a route added to a merged module (e.g. a new
/// `/v1/baitai/...` endpoint) escaped the policy manifest silently. Now such a
/// route fails here until it is consciously allowlisted or moved onto the
/// protected router. A removed merged route trips the `stale` arm.
#[test]
fn merged_subrouter_routes_are_exactly_allowlisted() {
    let served = merged_subrouter_routes();

    // Every exemption must document WHY it is off session policy and how it
    // authenticates — an allowlist entry with an empty reason is an undocumented
    // hole, which is exactly what this whole mechanism exists to prevent.
    let undocumented: Vec<_> = policy::OTHER_AUTHED_ROUTES
        .iter()
        .filter(|r| r.auth_mechanism.trim().is_empty())
        .map(|r| (r.method.to_string(), r.path))
        .collect();
    assert!(
        undocumented.is_empty(),
        "OTHER_AUTHED_ROUTES entries missing an auth_mechanism reason: {undocumented:?}"
    );

    let allowlist: BTreeSet<(String, String)> = policy::OTHER_AUTHED_ROUTES
        .iter()
        .map(|r| (r.method.to_string(), r.path.to_string()))
        .collect();

    let missing: Vec<_> = served.difference(&allowlist).collect();
    let stale: Vec<_> = allowlist.difference(&served).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "Merged sub-router routes out of sync with policy::OTHER_AUTHED_ROUTES.\n  \
         Merged route NOT on the allowlist — it bypasses enforce_policy and is \
         currently ungoverned; add it to OTHER_AUTHED_ROUTES with its auth \
         mechanism, or move it onto the protected router + ROUTE_POLICIES: {missing:?}\n  \
         Stale allowlist entry (no matching served route): {stale:?}"
    );
}

/// End-to-end coverage honesty: EVERY route the app serves — those built in
/// `fn router()` AND those on the merged sub-routers — is accounted for by
/// EITHER `ROUTE_POLICIES` (session-policy enforced by `enforce_policy`) OR
/// `policy::OTHER_AUTHED_ROUTES` (authenticated by another mechanism). No route
/// may be silently outside both.
///
/// This is the guarantee `all_routes_covered` only appeared to give: because it
/// scanned `fn router()` alone, a session-authed route added to a merged module
/// would get a green parity test and no `enforce_policy` gate. Here the union of
/// every served route is diffed against the union of both manifests, so any such
/// route fails the build.
#[test]
fn every_served_route_is_governed() {
    let mut served = protected_route_methods();
    served.extend(merged_subrouter_routes());

    let mut governed: BTreeSet<(String, String)> = ROUTE_POLICIES
        .iter()
        .map(|p| (p.method.to_string(), p.path.to_string()))
        .collect();
    governed.extend(
        policy::OTHER_AUTHED_ROUTES
            .iter()
            .map(|r| (r.method.to_string(), r.path.to_string())),
    );

    let ungoverned: Vec<_> = served.difference(&governed).collect();
    assert!(
        ungoverned.is_empty(),
        "Served routes governed by NEITHER ROUTE_POLICIES nor \
         policy::OTHER_AUTHED_ROUTES (silently ungated at runtime):\n  {ungoverned:?}"
    );
}

// ── Top-level serve.rs router coverage ───────────────────────────────

/// A route registered on serve/bootstrap.rs's TOP-LEVEL `app` router — the surface
/// OUTSIDE the `/api` nest. These routes sit in front of `auth_middleware` /
/// `enforce_policy` entirely, so each one must carry a written justification
/// for why it is safe without session governance.
struct TopLevelRoute {
    method: Method,
    path: &'static str,
    /// Why this route is ungoverned-by-design (public or self-gating).
    why_ungoverned: &'static str,
}

/// The complete, human-classified set of literal-path routes on the top-level
/// `app` router (and the `crawler_routes` sub-router merged into it). All are
/// GET + public or self-gating today. `top_level_app_router_is_exactly_allowlisted`
/// pins the served set to EXACTLY this list, so any route added to serve.rs
/// fails the build until a human classifies it here (or governs it under `/api`).
///
/// Not listed here but pinned by the same test:
///   - `GET crate::CRAWLER_TRAP_PATH` (`/_sakka/crawler-trap`) — a
///     constant, not a string literal, so the textual route extraction cannot
///     see it; asserted separately. Deliberately public: it exists to be
///     crawled, and a hit only feeds the honeypot IP blocklist.
///   - `.nest("/api", ...)` — governed by `all_routes_covered`,
///     `merged_subrouter_routes_are_exactly_allowlisted`, and
///     `every_served_route_is_governed` above.
///   - `.fallback_service(...)` — the published static reader site
///     (`ServeDir` over the build output + 404.html). Public by definition:
///     it serves only what `sakka build` rendered for anonymous readers.
const TOP_LEVEL_APP_ROUTES: &[TopLevelRoute] = &[
    TopLevelRoute {
        method: Method::GET,
        path: "/robots.txt",
        why_ungoverned: "public by design: dynamic robots.txt assembled from the DB \
                         crawler policy; read-only site metadata, no user data",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/media/{*path}",
        why_ungoverned: "self-gating handler: serve_media canonicalizes the path \
                         (symlink-escape regression test in api/mod.rs) and gates \
                         private rows per-request via can_view_private_media \
                         (session + space role), serving them Cache-Control: \
                         private,no-store; public rows are the published site's assets",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/_kanri",
        why_ungoverned: "public SPA shell: serves only the embedded kanri index.html; \
                         every data operation the SPA performs goes through /api/* \
                         which IS policy-governed",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/_kanri/",
        why_ungoverned: "public SPA shell: trailing-slash variant of /_kanri; same \
                         static-asset-only surface",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/_kanri/{*path}",
        why_ungoverned: "public SPA shell assets (JS/CSS/fonts) + client-side route \
                         rewrite to index.html; no data access outside governed /api/*",
    },
    TopLevelRoute {
        method: Method::GET,
        path: "/invite/{token}",
        why_ungoverned: "public invite landing page: serves the SPA shell via URL \
                         rewrite; the token is only validated and redeemed through \
                         governed /api routes (GET /api/invite/{token} is Public in \
                         ROUTE_POLICIES, redemption runs through the auth flow)",
    },
];

/// Slice serve/bootstrap.rs down to the region that builds the top-level routing
/// surface: from the `crawler_routes` builder through the `app` builder's
/// route section, ending at the app's first `.layer(` call. Both markers are
/// `expect`ed — if serve/bootstrap.rs is restructured, this test fails loudly instead of
/// silently scanning the wrong region.
fn serve_rs_top_level_region() -> &'static str {
    let source = include_str!("../../serve/bootstrap.rs");
    let start = source.find("let crawler_routes = Router::new()").expect(
        "serve/bootstrap.rs must build `crawler_routes` — update serve_rs_top_level_region()",
    );
    let end = start
        + source[start..]
            .find(".layer(")
            .expect("the top-level `app` builder must end in .layer(...) calls");
    &source[start..end]
}

/// The body of `reader_routes` (media and the published site), which the
/// top-level `app` router merges.
fn serve_rs_reader_region() -> &'static str {
    let source = include_str!("../../serve/bootstrap.rs");
    let start = source
        .find("fn reader_routes(")
        .expect("serve/bootstrap.rs must build `reader_routes`: update serve_rs_reader_region()");
    let end = start
        + source[start..]
            .find("\n}\n")
            .expect("reader_routes must end");
    &source[start..end]
}

/// serve/bootstrap.rs's TOP-LEVEL `app` router must serve EXACTLY the routes classified
/// in `TOP_LEVEL_APP_ROUTES` (plus the honeypot constant, asserted here).
///
/// This closes the last enumeration gap: `all_routes_covered` and friends
/// govern everything nested under `/api`, but the top-level router — mounted
/// in front of `auth_middleware` — was previously scanned by NO test. All of
/// its routes are GET + public/self-gating today, so there is no live hole;
/// this gate exists so a future sensitive or mutating route added to the `app`
/// builder FAILS THE BUILD until a human either moves it under `/api` (+ a
/// ROUTE_POLICIES entry) or allowlists it above with a `why_ungoverned`
/// justification.
///
/// Reuses the same `extract_route_methods` textual scan as the `/api` parity
/// gates, pointed at the serve.rs region; structural pins (counts of
/// `.route(` / `Router::new()` / `.merge(` / `.nest(` / `.fallback_service(`
/// across the WHOLE file) catch what a literal-string scan cannot — routes
/// with constant paths, routes appended after the `.layer(` chain, or a new
/// router built elsewhere in serve/bootstrap.rs.
#[test]
fn top_level_app_router_is_exactly_allowlisted() {
    let source = include_str!("../../serve/bootstrap.rs");
    let region = serve_rs_top_level_region();
    let reader = serve_rs_reader_region();

    // 0. Documentation honesty: an allowlist entry without a reason is an
    //    undocumented hole — the exact thing this gate exists to prevent.
    let undocumented: Vec<_> = TOP_LEVEL_APP_ROUTES
        .iter()
        .filter(|r| r.why_ungoverned.trim().is_empty())
        .map(|r| (r.method.to_string(), r.path))
        .collect();
    assert!(
        undocumented.is_empty(),
        "TOP_LEVEL_APP_ROUTES entries missing a why_ungoverned reason: {undocumented:?}"
    );

    // 1. Literal-path routes served == allowlist, exactly.
    let mut served = extract_route_methods(region, "let crawler_routes");
    served.extend(extract_route_methods(reader, "fn reader_routes("));
    let allowlist: BTreeSet<(String, String)> = TOP_LEVEL_APP_ROUTES
        .iter()
        .map(|r| (r.method.to_string(), r.path.to_string()))
        .collect();
    let missing: Vec<_> = served.difference(&allowlist).collect();
    let stale: Vec<_> = allowlist.difference(&served).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "serve.rs top-level router out of sync with TOP_LEVEL_APP_ROUTES.\n  \
         Route served but NOT classified — it bypasses auth_middleware/enforce_policy \
         entirely; either move it under the /api nest (+ ROUTE_POLICIES entry) or add \
         it to TOP_LEVEL_APP_ROUTES with a why_ungoverned justification: {missing:?}\n  \
         Stale allowlist entry (no matching served route): {stale:?}"
    );

    // 2. Constant-path routes: exactly ONE `.route(` call in the region takes
    //    a non-literal path, and it must be the crawler honeypot. A second
    //    constant-path route (which the literal scan in step 1 cannot see)
    //    changes this count and fails here.
    let region_route_calls = region.matches(".route(").count();
    let region_literal_calls = region.matches(".route(\"").count();
    assert_eq!(
        region_route_calls - region_literal_calls,
        1,
        "expected exactly one constant-path .route() call (the crawler honeypot) on \
         the top-level router; a new constant-path route must be classified in \
         TOP_LEVEL_APP_ROUTES and asserted here"
    );
    assert!(
        region.contains(".route(crate::CRAWLER_TRAP_PATH"),
        "the single constant-path route must be the crawler honeypot \
         (GET crate::CRAWLER_TRAP_PATH — public trap by design; \
         hits only feed the honeypot IP blocklist)"
    );

    // 3. Structural pins over the WHOLE of serve.rs: no routing surface may
    //    exist outside the scanned region.
    assert_eq!(
        source.matches(".route(").count(),
        region_route_calls + reader.matches(".route(").count(),
        ".route() call found in serve.rs OUTSIDE the scanned top-level region — \
         it escapes this gate; register it inside the crawler_routes/app builders \
         (before the .layer() chain) and classify it in TOP_LEVEL_APP_ROUTES"
    );
    assert_eq!(
        source.matches("Router::new()").count(),
        3,
        "serve/bootstrap.rs must build exactly three routers (crawler_routes, \
         reader_routes and app); a new router is an ungoverned routing surface until \
         classified by this gate"
    );
    assert_eq!(
        source.matches(".merge(").count(),
        2,
        "exactly two .merge() calls (crawler_routes and reader_routes, which this \
         gate scans); merging another sub-router into `app` would smuggle in \
         unclassified routes"
    );
    assert!(
        region.contains(".merge(reader_routes("),
        "the second .merge() must mount reader_routes, the router this gate scans"
    );
    assert_eq!(
        source.matches(".nest(").count(),
        1,
        "exactly one .nest() expected in serve.rs (the /api sub-router)"
    );
    assert!(
        region.contains(".nest(\"/api\""),
        "the single .nest() must mount /api — that surface is governed by \
         ROUTE_POLICIES + OTHER_AUTHED_ROUTES via the parity tests above"
    );
    assert_eq!(
        source.matches(".fallback_service(").count(),
        1,
        "exactly one .fallback_service() (the published static reader site — \
         ServeDir over the build output; public by definition)"
    );
    assert!(
        reader.contains(".fallback_service("),
        "the published site must be the fallback of reader_routes"
    );
    assert_eq!(
        source.matches(".route_service(").count() + source.matches(".nest_service(").count(),
        0,
        "no .route_service()/.nest_service() expected in serve.rs; adding one \
         creates a routing surface this gate must be taught to classify"
    );
}

/// No phantom entries in ROUTE_POLICIES that don't match a real route.
///
/// Catches stale policy entries after route removal or path changes.
#[test]
fn no_phantom_policies() {
    let registered = protected_route_methods();
    let policy: BTreeSet<(String, String)> = ROUTE_POLICIES
        .iter()
        .map(|p| (p.method.to_string(), p.path.to_string()))
        .collect();
    let phantoms: Vec<_> = policy.difference(&registered).collect();
    assert!(
        phantoms.is_empty(),
        "ROUTE_POLICIES (method, path) with no matching route in router():\n  {phantoms:?}"
    );
}

/// Every entry in ROUTE_POLICIES must be resolvable by `policy::lookup` both
/// with and without the `/api` prefix. This guards against the HashMap key
/// format drifting from the paths stored in the table.
#[test]
fn every_policy_entry_resolves_and_api_prefix_is_stripped() {
    for p in policy::ROUTE_POLICIES.iter() {
        assert_eq!(
            policy::lookup(&p.method, p.path),
            Some(p.auth),
            "un-prefixed lookup must resolve {} {}",
            p.method,
            p.path
        );
        let prefixed = format!("/api{}", p.path);
        assert_eq!(
            policy::lookup(&p.method, &prefixed),
            Some(p.auth),
            "prefixed lookup must resolve {} {}",
            p.method,
            prefixed
        );
    }
}
