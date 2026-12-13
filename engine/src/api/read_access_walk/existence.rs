//! Existence walk: every route in `ROUTE_POLICIES`, every method, sent with a
//! hidden item and with a name that never existed, by every actor who may not
//! see the item. Both requests must answer with the same status and the same
//! body once the name is replaced.
//!
//! Each parameter is read through `policy::SCOPE_PARAMS`, so a route that
//! names a space, post or managed document is walked without a fixture.
//! Other parameters of a route that names a post or document get the public
//! space, so the hidden item is the only thing that differs.
//! Parameters that name nothing hidden get the same filler in both requests.
//! GET routes run on the shared world; other methods run on a world of their
//! own, so a write that wrongly succeeds cannot change what the GET fixtures
//! read. A write body is `{}`: a route that rejects the body before its scope
//! check answers the same for both requests, which this walk accepts.

use super::captured::restored_world;
use super::markers::{Actor, Kind, Marker, Space, may_see};
use super::walk::{runtime, with_world};
use super::world::{ABSENT, ABSENT_ID, CATEGORY, World, post_slug};
use crate::api::policy::{self, ROUTE_POLICIES, RoutePolicy, ScopeParam};
use axum::http::Method;
use serde_json::json;

/// One hidden item and the name that replaces it in the comparison request.
struct Hidden {
    item: Marker,
    real: String,
    fake: String,
}

/// Filler for a parameter that names nothing hidden.
fn filler(name: &str) -> String {
    match name {
        "filename" | "path" => "qzfill/qzfill.txt".to_owned(),
        "id" | "user_id" | "revision" | "version" | "slot" | "operationId" => "1".to_owned(),
        "commit_id" => "0000000000000000000000000000000000000000".to_owned(),
        _ => "qzfill".to_owned(),
    }
}

/// The URI for `route`, with `pick`'s value for each parameter it names and
/// the public space, the seeded category or filler for the rest.
fn uri(route: &RoutePolicy, pick: impl Fn(&str) -> Option<String>) -> String {
    let mut uri = String::new();
    for segment in route.path.split('/').filter(|segment| !segment.is_empty()) {
        uri.push('/');
        let name = segment
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
            .map(|name| name.trim_start_matches('*'));
        let Some(name) = name else {
            uri.push_str(segment);
            continue;
        };
        let value = pick(name).unwrap_or_else(|| match policy::scope_param(name) {
            Some(ScopeParam::Space) => Space::Public.slug(),
            Some(ScopeParam::PostPart) if name == "category" => CATEGORY.to_owned(),
            _ => filler(name),
        });
        uri.push_str(&value);
    }
    uri
}

/// The hidden items `route` can name, each with its request URI: a private
/// space; a draft, a scheduled and a private post in the public space; and
/// a managed draft in the public space.
fn cases(world: &World, route: &RoutePolicy) -> Vec<(String, Hidden)> {
    let names: Vec<_> = policy::path_params(route.path).collect();
    let names_class = |class: ScopeParam| {
        names
            .iter()
            .filter(|name| policy::scope_param(name) == Some(class))
            .count()
    };
    let mut cases = Vec::new();
    if names_class(ScopeParam::Space) > 0 {
        let space = Space::Private.slug();
        cases.push((
            uri(route, |name| (name == "space").then(|| space.clone())),
            Hidden {
                item: Marker::Item(Kind::Space, Space::Private),
                fake: ABSENT.to_owned(),
                real: space,
            },
        ));
    }
    // A post address is the space plus `category` and `slug`.
    if names_class(ScopeParam::Space) > 0 && names_class(ScopeParam::PostPart) == 2 {
        for kind in [Kind::Draft, Kind::Scheduled, Kind::PrivatePost] {
            let slug = post_slug(kind, Space::Public);
            cases.push((
                uri(route, |name| (name == "slug").then(|| slug.clone())),
                Hidden {
                    item: Marker::Item(kind, Space::Public),
                    fake: ABSENT.to_owned(),
                    real: slug,
                },
            ));
        }
    }
    if names_class(ScopeParam::Document) > 0 {
        let id = world.managed_posts[&(Kind::ManagedDraft, Space::Public)].clone();
        cases.push((
            uri(route, |name| {
                (policy::scope_param(name) == Some(ScopeParam::Document)).then(|| id.clone())
            }),
            Hidden {
                item: Marker::Item(Kind::ManagedDraft, Space::Public),
                fake: ABSENT_ID.to_owned(),
                real: id,
            },
        ));
    }
    cases
}

async fn walk(world: &World, methods: impl Fn(&Method) -> bool) -> Vec<String> {
    let mut failures = Vec::new();
    for route in ROUTE_POLICIES.iter().filter(|route| methods(&route.method)) {
        for (uri, hidden) in cases(world, route) {
            let fake_uri = uri.replace(&hidden.real, &hidden.fake);
            let body = (route.method != Method::GET).then(|| json!({}));
            for attacker in Actor::ATTACKERS {
                if may_see(attacker, hidden.item) {
                    continue;
                }
                let real = world
                    .call(attacker, route.method.clone(), &uri, body.clone())
                    .await;
                let fake = world
                    .call(attacker, route.method.clone(), &fake_uri, body.clone())
                    .await;
                let normal = |text: String, name: &str| text.replace(name, "{item}");
                if real.status != fake.status
                    || normal(real.text(), &hidden.real) != normal(fake.text(), &hidden.fake)
                {
                    failures.push(format!(
                        "EXISTENCE: {} {uri} as {attacker:?} answered {} \"{}\", a never-existing {} answered {} \"{}\" ({})",
                        route.method,
                        real.status,
                        real.text(),
                        hidden.fake,
                        fake.status,
                        fake.text(),
                        hidden.item.label()
                    ));
                }
            }
        }
    }
    failures
}

fn report(failures: &[String]) {
    assert!(
        failures.is_empty(),
        "{} existence failures:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

#[test]
fn hidden_scope_answers_like_missing_on_reads() {
    with_world(|world| {
        Box::pin(async move {
            report(&walk(world, |method| *method == Method::GET).await);
        })
    });
}

#[test]
fn hidden_scope_answers_like_missing_on_writes() {
    runtime().block_on(async {
        let world = restored_world().await;
        report(&walk(&world, |method| *method != Method::GET).await);
    });
}
