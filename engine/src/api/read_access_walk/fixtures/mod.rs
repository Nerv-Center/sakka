//! Route fixtures, one test per route. A fixture names its route template
//! and builds concrete cases from the seeded world.
//!
//! A route whose walk shows a leak keeps its fixture and is marked
//! `#[ignore = "LEAKED: <route> <actor> <marker kind>"]`, so the suite stays
//! green while `--include-ignored` still shows the leak.

/// Declares fixtures: the route list `ROUTES`, the fixture list `all` and
/// one test per fixture.
macro_rules! fixtures {
    ($( $(#[$meta:meta])* $name:ident: $route:literal => $cases:expr; )*) => {
        pub(in crate::api::read_access_walk) const ROUTES: &[&str] = &[$($route),*];

        /// Every fixture of this file.
        pub(in crate::api::read_access_walk) fn all() -> Vec<crate::api::read_access_walk::walk::Fixture> {
            vec![$(
                crate::api::read_access_walk::walk::Fixture {
                    route: $route,
                    cases: $cases,
                }
            ),*]
        }
        $(
            $(#[$meta])*
            #[test]
            fn $name() {
                crate::api::read_access_walk::walk::check(
                    crate::api::read_access_walk::walk::Fixture {
                        route: $route,
                        cases: $cases,
                    },
                );
            }
        )*
    };
}

mod admin;
mod content;
mod editors;
mod site;
mod tag_lists;
mod themes;

use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::post_slug;

pub(super) const POST_KINDS: [Kind; 4] = [
    Kind::Published,
    Kind::Draft,
    Kind::Scheduled,
    Kind::PrivatePost,
];

pub(super) fn item(kind: Kind, space: Space) -> Marker {
    Marker::Item(kind, space)
}

/// One case per space; the private space also gets an existence comparison.
pub(super) fn per_space(
    path: impl Fn(&str) -> String,
    shows: impl Fn(Space) -> Option<Marker>,
) -> Vec<Case> {
    Space::ALL
        .into_iter()
        .map(|space| {
            let uri = path(&space.slug());
            let case = match shows(space) {
                Some(marker) => Case::shows(uri, Actor::Owner, marker),
                None => Case::answers(uri, Actor::Owner, "lists no seeded marker"),
            };
            case.absent(item(Kind::Space, space), space.slug())
        })
        .collect()
}

/// One case per space and post kind, compared against a never-existing slug.
pub(super) fn per_post(path: impl Fn(&str, &str) -> String, shows: bool) -> Vec<Case> {
    let mut cases = Vec::new();
    for space in Space::ALL {
        for kind in POST_KINDS {
            let slug = post_slug(kind, space);
            let uri = path(&space.slug(), &slug);
            let case = if shows {
                Case::shows(uri, Actor::Owner, item(kind, space))
            } else {
                Case::answers(uri, Actor::Owner, "names no seeded marker")
            };
            cases.push(case.absent(item(kind, space), slug));
        }
    }
    cases
}

/// Every fixture of every file.
pub(super) fn all() -> Vec<crate::api::read_access_walk::walk::Fixture> {
    [
        admin::all(),
        content::all(),
        editors::all(),
        site::all(),
        tag_lists::all(),
        themes::all(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Every route template some fixture covers.
pub(super) fn covered_routes() -> Vec<&'static str> {
    [
        admin::ROUTES,
        content::ROUTES,
        editors::ROUTES,
        site::ROUTES,
        tag_lists::ROUTES,
        themes::ROUTES,
    ]
    .concat()
}
