//! Every route fixture's GET requests, sent as a page on a sibling origin
//! (another port or subdomain of the same site) makes a signed-in browser
//! send them: with the actor's credential, which for the signed-in actors
//! of the fixtures is the `SameSite=Strict` session cookie,
//! `Sec-Fetch-Site: same-site` and no `Origin`, as for an image or a link.
//! GET skips the origin check, so a GET that changes a table row or a
//! project file is a change such a page can make in the actor's name.
//!
//! The fixtures are split into shards. Each shard sends its requests one
//! after another on its own restored copy of the seeded world
//! (`captured.rs`), with a snapshot after each. A change fails the test
//! unless [`CHANGES_BY_DESIGN`] lists it for the route, and a listed route
//! that changes nothing fails too. A request must answer 2xx, or the
//! status [`OTHER_ANSWERS`] lists for its route, so that every handler
//! runs. A write a handler leaves to a spawned task is seen only if it
//! lands before the next snapshot.
//!
//! Each case is sent once, as the actor of its control (the owner or an
//! anonymous visitor), to the URI it names. The other actors of the read
//! walk and the URIs naming a missing item are not sent, so a GET that
//! writes only when it refuses a caller or finds nothing is not seen here.

use super::captured::restored_world;
use super::fixtures::{self, item};
use super::markers::{Actor, Kind, Space};
use super::walk::Control;
use crate::api::write_after_revocation::snapshot::Snapshot;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};

const SHARDS: usize = 8;

/// A GET route that changes the world on purpose.
struct ByDesign {
    route: &'static str,
    /// Each change one request makes, as the snapshot diff prints it.
    changes: &'static [&'static str],
    why: &'static str,
}

const CHANGES_BY_DESIGN: &[ByDesign] = &[ByDesign {
    route: "/admin/investigations/{id}/content",
    changes: &["main.investigation_events: +1 -0"],
    why: "each view of investigated content is recorded before its bytes are sent; a page on \
          another origin cannot name a view, as the grant id is a random UUID only its \
          administrator holds",
}];

/// Routes that answer other than 2xx on a restored copy, as
/// `(route, status, why)`.
const OTHER_ANSWERS: &[(&str, u16, &str)] = &[(
    "/build/{id}",
    404,
    "the copy lacks the captured world's in-memory build records",
)];

/// A request to the public site keeps the generation it serves alive with
/// one lease file per generation, which the next build removes. Changes
/// under this prefix from site requests are not counted.
const SITE_LEASES: &str = "+public/.sakka-public/leases/";

struct Row {
    route: &'static str,
    uri: String,
    actor: Actor,
    status: u16,
    /// Snapshot diff lines, without site lease files.
    changes: Vec<String>,
}

impl Row {
    fn changes(&self) -> String {
        if self.changes.is_empty() {
            "-".to_owned()
        } else {
            self.changes.join(", ")
        }
    }
}

/// The rows that fail: an answer neither 2xx nor listed in
/// `other_answers` for the row's route, a change `by_design` does not list
/// for the row's route, and a listed route of `rows` none of whose requests
/// changed anything.
fn failures(
    rows: &[Row],
    by_design: &[ByDesign],
    other_answers: &[(&str, u16, &str)],
) -> Vec<String> {
    let listed = |route: &str| by_design.iter().find(|entry| entry.route == route);
    let mut failed = Vec::new();
    for row in rows {
        let expected = (200..300).contains(&row.status)
            || other_answers
                .iter()
                .any(|(route, status, _)| *route == row.route && *status == row.status);
        if !expected {
            failed.push(format!(
                "GET {} as {:?} answered {}",
                row.uri, row.actor, row.status
            ));
        }
        let allowed = listed(row.route).map_or(&[][..], |entry| entry.changes);
        let unlisted: Vec<&str> = row
            .changes
            .iter()
            .map(String::as_str)
            .filter(|change| !allowed.contains(change))
            .collect();
        if !unlisted.is_empty() {
            failed.push(format!(
                "GET {} as {:?} answered {} and changed {}",
                row.uri,
                row.actor,
                row.status,
                unlisted.join(", ")
            ));
        }
    }
    for entry in by_design {
        let sent = rows.iter().filter(|row| row.route == entry.route);
        if sent.clone().next().is_some() && sent.clone().all(|row| row.changes.is_empty()) {
            failed.push(format!(
                "GET {}: listed as changing the world ({}), but no request changed anything",
                entry.route, entry.why
            ));
        }
    }
    failed
}

/// The headers a page on a sibling origin makes the browser send with an
/// image or a link.
fn as_sibling_page(headers: &mut HeaderMap) {
    headers.insert(header::HOST, HeaderValue::from_static("localhost"));
    headers.insert("sec-fetch-site", HeaderValue::from_static("same-site"));
    headers.insert("sec-fetch-mode", HeaderValue::from_static("no-cors"));
}

async fn check_shard(shard: usize) {
    let world = restored_world().await;
    let mut rows = Vec::new();
    let mut before = Snapshot::of_state(&world.state).await;
    for fixture in fixtures::all().into_iter().skip(shard).step_by(SHARDS) {
        for case in (fixture.cases)(&world) {
            let actor = match case.control {
                Control::Shows(actor, _) | Control::Answers(actor, _) => actor,
            };
            let (path, site) = match case.uri.strip_prefix("site:") {
                Some(path) => (path, true),
                None => (case.uri.as_str(), false),
            };
            let mut request = world.request(actor, Method::GET, path, None);
            as_sibling_page(request.headers_mut());
            let reply = world.send(request, site).await;
            let after = Snapshot::of_state(&world.state).await;
            let changes = before
                .diff(&after)
                .lines()
                .filter(|line| !(site && line.starts_with(SITE_LEASES)))
                .map(str::to_owned)
                .collect();
            rows.push(Row {
                route: fixture.route,
                uri: case.uri.clone(),
                actor,
                status: reply.status.as_u16(),
                changes,
            });
            before = after;
        }
    }
    let table: String = rows
        .iter()
        .map(|row| {
            format!(
                "GET {} | {} | {:?} | {} | {}\n",
                row.route,
                row.uri,
                row.actor,
                row.status,
                row.changes()
            )
        })
        .collect();
    println!("{table}");
    let failed = failures(&rows, CHANGES_BY_DESIGN, OTHER_ANSWERS);
    assert!(
        failed.is_empty(),
        "GET requests that changed the world:\n{}\n\n{table}",
        failed.join("\n")
    );
}

/// One test per shard, named `shard_<n>`.
macro_rules! shards {
    ($($test:ident => $shard:literal,)*) => {
        const _: () = assert!([$($shard),*].len() == SHARDS, "one test per shard");
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $test() {
                super::check_shard($shard).await;
            }
        )*
    };
}

mod no_get_request_changes_the_world {
    use super::SHARDS;

    shards! {
        shard_0 => 0,
        shard_1 => 1,
        shard_2 => 2,
        shard_3 => 3,
        shard_4 => 4,
        shard_5 => 5,
        shard_6 => 6,
        shard_7 => 7,
    }
}

/// The theme export writes an audit row, so it takes a POST, which the
/// origin check covers. A GET to its path is not routed: the router answers
/// a wrong method like an unknown path, with 401, and nothing changes.
#[tokio::test(flavor = "multi_thread")]
async fn a_get_to_the_theme_export_is_not_routed() {
    let world = restored_world().await;
    let theme = item(Kind::Theme, Space::Private).name();
    let before = Snapshot::of_state(&world.state).await;
    let mut request = world.request(
        Actor::Owner,
        Method::GET,
        &format!("/themes/{theme}/export"),
        None,
    );
    as_sibling_page(request.headers_mut());
    let reply = world.send(request, false).await;
    let changes = before.diff(&Snapshot::of_state(&world.state).await);
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(
        changes.is_empty(),
        "{}",
        changes.lines().collect::<Vec<_>>().join(", ")
    );
}

#[test]
fn every_listed_route_has_a_fixture() {
    let routes = fixtures::covered_routes();
    let listed = CHANGES_BY_DESIGN
        .iter()
        .map(|entry| entry.route)
        .chain(OTHER_ANSWERS.iter().map(|(route, _, _)| *route));
    for route in listed {
        assert!(
            routes.contains(&route),
            "{route} is listed but has no read walk fixture"
        );
    }
}

#[test]
fn unlisted_answers_and_changes_fail_and_a_listed_route_must_change() {
    let row = |route: &'static str, changes: &[&str]| Row {
        route,
        uri: route.to_owned(),
        actor: Actor::Owner,
        status: 200,
        changes: changes.iter().map(|change| (*change).to_owned()).collect(),
    };
    let answered = |route: &'static str, status: u16| Row {
        status,
        ..row(route, &[])
    };
    let rows = [
        row("/quiet", &[]),
        answered("/missing", 404),
        answered("/listed-missing", 404),
        answered("/listed-missing", 500),
        row("/writes", &["main.audit_log: +1 -0"]),
        row("/listed", &["main.audit_log: +1 -0"]),
        row(
            "/listed-more",
            &["main.audit_log: +1 -0", "main.sessions: +1 -0"],
        ),
        row("/listed-quiet", &[]),
    ];
    let entry = |route| ByDesign {
        route,
        changes: &["main.audit_log: +1 -0"],
        why: "why",
    };
    let by_design = [
        entry("/listed"),
        entry("/listed-more"),
        entry("/listed-quiet"),
        entry("/not-in-this-shard"),
    ];
    let other_answers = [("/listed-missing", 404, "why")];
    assert_eq!(
        failures(&rows, &by_design, &other_answers),
        [
            "GET /missing as Owner answered 404",
            "GET /listed-missing as Owner answered 500",
            "GET /writes as Owner answered 200 and changed main.audit_log: +1 -0",
            "GET /listed-more as Owner answered 200 and changed main.sessions: +1 -0",
            "GET /listed-quiet: listed as changing the world (why), but no request changed anything",
        ]
    );
}
