//! Route fixtures: which account sends which concrete request, built from the
//! seeded world. The fixtures and their tests live in one file per topic;
//! `all` and `no_write_all` list every one of them for the route walk.

use super::world::{Actor, World};
use axum::Router;
use axum::http::Method;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub(super) type Setup = for<'a> fn(&'a World) -> SetupFuture<'a>;
pub(super) type SetupFuture<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
/// Wraps the world's router before setup, for example to add a request
/// extension that replaces a network client.
pub(super) type RouterLayer = fn(Router) -> Router;

pub(super) enum RequestBody {
    Empty,
    Json(serde_json::Value),
    Raw {
        content_type: &'static str,
        bytes: Vec<u8>,
    },
}

pub(super) struct FixtureRequest {
    pub(super) uri: String,
    pub(super) body: RequestBody,
}

pub(super) struct Fixture {
    pub(super) method: Method,
    /// The route template exactly as it appears in `ROUTE_POLICIES`.
    pub(super) route: &'static str,
    pub(super) actor: Actor,
    pub(super) setup: Option<Setup>,
    /// Run on every run's world after it is restored, for anything that
    /// names the project directory's path, which differs in every run's
    /// world.
    pub(super) each_run: Option<Setup>,
    /// Build every run's world from scratch instead of restoring a captured
    /// one, for a setup that keeps state only in `AppState` memory, which a
    /// restore does not bring back.
    pub(super) fresh_worlds: bool,
    pub(super) request: fn(&World) -> FixtureRequest,
    pub(super) router: Option<RouterLayer>,
    /// The space whose permission a space-permission removal takes away,
    /// for a route whose path names no `{space}`.
    pub(super) space: Option<&'static str>,
    /// The second space a request acts in, for a request that names two:
    /// a move's destination when `{space}` or `space` is its source. The
    /// actor's role here is removed by `second-space-permission-removal`.
    pub(super) second_space: Option<&'static str>,
    /// A space the request does not name whose posts reference what it
    /// changes. The fixture's setup creates it, and the actor holds no role
    /// there, so a control run may change none of its files.
    pub(super) referenced_from: Option<&'static str>,
}

impl Fixture {
    /// Send the setup and every run through `layer(router)`.
    pub(super) fn with_router(self, layer: RouterLayer) -> Self {
        Self {
            router: Some(layer),
            ..self
        }
    }

    /// Run `setup` on every run's world, after the restore.
    pub(super) fn each_run(self, setup: Setup) -> Self {
        Self {
            each_run: Some(setup),
            ..self
        }
        .checked()
    }

    /// Build every run's world from scratch, setup included.
    pub(super) fn fresh_worlds(self) -> Self {
        Self {
            fresh_worlds: true,
            ..self
        }
        .checked()
    }

    /// A fresh world runs `setup` on every run and never `each_run`, so a
    /// fixture may not ask for both.
    fn checked(self) -> Self {
        assert!(
            !(self.fresh_worlds && self.each_run.is_some()),
            "{} {}: each_run and fresh_worlds cannot both be set; a fresh world runs \
             `setup` on every run and never `each_run`",
            self.method,
            self.route
        );
        assert!(
            self.second_space.is_none() || self.space.is_some() || self.route.contains("{space}"),
            "{} {}: a second space needs a first space, a {{space}} parameter or `in_space`",
            self.method,
            self.route
        );
        self
    }

    /// Name the space the request acts in when its path names none.
    pub(super) fn in_space(self, space: &'static str) -> Self {
        Self {
            space: Some(space),
            ..self
        }
    }

    /// Name the second space the request acts in. Call after `in_space`
    /// when the route's path names no `{space}`.
    pub(super) fn also_in_space(self, space: &'static str) -> Self {
        Self {
            second_space: Some(space),
            ..self
        }
        .checked()
    }

    /// Name a space whose posts reference what the request changes.
    pub(super) fn referenced_from(self, space: &'static str) -> Self {
        Self {
            referenced_from: Some(space),
            ..self
        }
    }
}

/// A request without a body.
pub(super) fn empty(uri: impl Into<String>) -> FixtureRequest {
    FixtureRequest {
        uri: uri.into(),
        body: RequestBody::Empty,
    }
}

/// A request with a raw body of `content_type`.
pub(super) fn raw(
    uri: impl Into<String>,
    content_type: &'static str,
    bytes: Vec<u8>,
) -> FixtureRequest {
    FixtureRequest {
        uri: uri.into(),
        body: RequestBody::Raw {
            content_type,
            bytes,
        },
    }
}

/// A request with a JSON body.
pub(super) fn body(uri: impl Into<String>, value: Value) -> FixtureRequest {
    FixtureRequest {
        uri: uri.into(),
        body: RequestBody::Json(value),
    }
}

pub(super) fn fixture(
    method: Method,
    route: &'static str,
    actor: Actor,
    setup: Option<Setup>,
    request: fn(&World) -> FixtureRequest,
) -> Fixture {
    Fixture {
        method,
        route,
        actor,
        setup,
        each_run: None,
        fresh_worlds: false,
        request,
        router: None,
        space: None,
        second_space: None,
        referenced_from: None,
    }
}

/// Every fixture attacked by `harness::check`.
pub(super) fn all() -> Vec<Fixture> {
    let mut fixtures = super::fixtures_access::all();
    fixtures.extend(super::fixtures_operations::all());
    fixtures.extend(super::fixtures_pages::all());
    fixtures.extend(super::fixtures_post_trash::all());
    fixtures.extend(super::fixtures_previews::all());
    fixtures.extend(super::fixtures_protected_a::all());
    fixtures.extend(super::fixtures_self_service::all());
    fixtures.extend(super::fixtures_site::all());
    fixtures.extend(super::fixtures_site_layout::all());
    fixtures.extend(super::fixtures_space_pages::all());
    fixtures.extend(super::fixtures_tag_lists::all());
    fixtures.extend(super::fixtures_theme_details::all());
    fixtures
}

/// Every fixture whose test proves, with `harness::check_no_write`, that its
/// route makes no lasting write.
pub(super) fn no_write_all() -> Vec<Fixture> {
    let mut fixtures = super::fixtures_access::no_write_all();
    fixtures.extend(super::fixtures_operations::no_write_all());
    fixtures.extend(super::fixtures_pages::no_write_all());
    fixtures.extend(super::fixtures_post_trash::no_write_all());
    fixtures.extend(super::fixtures_previews::no_write_all());
    fixtures.extend(super::fixtures_protected_a::no_write_all());
    fixtures.extend(super::fixtures_self_service::no_write_all());
    fixtures.extend(super::fixtures_site::no_write_all());
    fixtures.extend(super::fixtures_site_layout::no_write_all());
    fixtures.extend(super::fixtures_space_pages::no_write_all());
    fixtures.extend(super::fixtures_tag_lists::no_write_all());
    fixtures.extend(super::fixtures_theme_details::no_write_all());
    fixtures
}

/// One `harness::check` test per `test => fixture` line; attributes before a
/// line (such as `#[ignore]`) apply to its test.
macro_rules! refuses {
    ($($(#[$meta:meta])* $test:ident => $fixture:ident,)*) => {
        $(
            $(#[$meta])*
            #[tokio::test]
            async fn $test() {
                $crate::api::write_after_revocation::harness::check(&$fixture()).await;
            }
        )*
    };
}

/// One `harness::check_no_write` test per `test => fixture` line.
macro_rules! writes_nothing {
    ($($test:ident => $fixture:ident,)*) => {
        $(
            #[tokio::test]
            async fn $test() {
                $crate::api::write_after_revocation::harness::check_no_write(&$fixture()).await;
            }
        )*
    };
}

pub(super) use {refuses, writes_nothing};

fn no_request(_: &World) -> FixtureRequest {
    empty("/")
}

fn no_setup(_: &World) -> SetupFuture<'_> {
    Box::pin(async {})
}

/// A fresh world runs `setup` on every run and never `each_run`, so a
/// fixture cannot ask for both, in either order.
#[test]
#[should_panic(expected = "each_run and fresh_worlds")]
fn each_run_after_fresh_worlds_is_refused() {
    let _ = fixture(Method::GET, "/", Actor::Admin, None, no_request)
        .fresh_worlds()
        .each_run(no_setup);
}

#[test]
#[should_panic(expected = "each_run and fresh_worlds")]
fn fresh_worlds_after_each_run_is_refused() {
    let _ = fixture(Method::GET, "/", Actor::Admin, None, no_request)
        .each_run(no_setup)
        .fresh_worlds();
}

/// A second space without a first one would remove a role in one space
/// and never in the other.
#[test]
#[should_panic(expected = "a second space needs a first space")]
fn second_space_without_a_first_space_is_refused() {
    let _ = fixture(
        Method::POST,
        "/admin/media/move",
        Actor::Admin,
        None,
        no_request,
    )
    .also_in_space(super::world::PUBLIC_SPACE);
}
