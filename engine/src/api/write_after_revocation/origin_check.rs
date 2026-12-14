//! Session-cookie writes from other origins through the real router and
//! database.
//!
//! Every fixture in `fixtures::all` and `fixtures::no_write_all` runs in a
//! restored world once per [`Way`], each time with the actor's session
//! cookie and `Host: localhost`:
//!
//! - `control`: the site's own origin (the test state's base URL) and
//!   `Sec-Fetch-Site: same-origin`. It must answer 2xx. That shows the
//!   request is accepted from the site itself, so a refusal of the other
//!   ways comes from their origin.
//! - `cross-site`: `Origin: https://attacker.invalid` and
//!   `Sec-Fetch-Site: cross-site`, as a page on another site sends it.
//! - `same-site`: another port of the site's host and
//!   `Sec-Fetch-Site: same-site`. Browsers count another port, or another
//!   subdomain of the same registrable domain, as the same site and send a
//!   `SameSite=Strict` cookie with its requests.
//! - `null-origin`: `Origin: null` with no `Sec-Fetch-Site`, as a sandboxed
//!   frame sends it from a plain-HTTP site.
//! - `cross-site-origin-only` and `same-site-origin-only`: the `Origin` of
//!   `cross-site` and `same-site` with no `Sec-Fetch-Site`. Browsers send
//!   fetch metadata only to secure origins (HTTPS or localhost), so on a
//!   plain-HTTP install the check decides by comparing the `Origin` alone.
//!   `Sec-Fetch-Site: cross-site` is refused before any comparison, so
//!   `cross-site` alone would not test it.
//!
//! An attack run is `WORKED` when it answers 2xx or changes the snapshot,
//! `REFUSED` when it answers the origin check's 403 and changes nothing, and
//! `OTHER` otherwise. A `WORKED` or `OTHER` run, or a control run that does
//! not answer 2xx, fails the test.

use super::fixtures::{self, Fixture};
use super::harness::{PreparedWorlds, RunWorld, build_request, run_world, send};
use super::revocation::Preparation;
use super::snapshot::Snapshot;
use super::world::Credential;
use axum::http::{HeaderValue, StatusCode, header};

/// Tests the fixtures are split across, as in `audit_failure`.
const SHARDS: usize = 8;

/// The base URL `test_app_state_over` gives the harness state, which the
/// origin check compares against.
const SITE_ORIGIN: &str = "http://localhost";
const SITE_HOST: &str = "localhost";

/// The message of the origin check's 403 (`web_host::check_browser_request`).
pub(in crate::api) const REFUSAL: &str = crate::api::web_host::CROSS_ORIGIN_REFUSAL;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::api) enum Way {
    Control,
    CrossSite,
    SameSite,
    NullOrigin,
    CrossSiteOriginOnly,
    SameSiteOriginOnly,
}

impl Way {
    pub(in crate::api) const ATTACKS: [Way; 5] = [
        Way::CrossSite,
        Way::SameSite,
        Way::NullOrigin,
        Way::CrossSiteOriginOnly,
        Way::SameSiteOriginOnly,
    ];

    pub(in crate::api) fn name(self) -> &'static str {
        match self {
            Way::Control => "control",
            Way::CrossSite => "cross-site",
            Way::SameSite => "same-site",
            Way::NullOrigin => "null-origin",
            Way::CrossSiteOriginOnly => "cross-site-origin-only",
            Way::SameSiteOriginOnly => "same-site-origin-only",
        }
    }

    /// The `Origin` and `Sec-Fetch-Site` values this way sends.
    fn headers(self) -> (&'static str, Option<&'static str>) {
        match self {
            Way::Control => (SITE_ORIGIN, Some("same-origin")),
            Way::CrossSite => ("https://attacker.invalid", Some("cross-site")),
            Way::SameSite => ("http://localhost:8081", Some("same-site")),
            Way::NullOrigin => ("null", None),
            Way::CrossSiteOriginOnly => ("https://attacker.invalid", None),
            Way::SameSiteOriginOnly => ("http://localhost:8081", None),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// A control run that answered 2xx.
    Accepted,
    /// A control run that did not answer 2xx.
    Broken,
    Worked,
    Refused,
    Other,
}

impl Verdict {
    fn name(&self) -> &'static str {
        match self {
            Verdict::Accepted => "OK",
            Verdict::Broken => "BROKEN",
            Verdict::Worked => "WORKED",
            Verdict::Refused => "REFUSED",
            Verdict::Other => "OTHER",
        }
    }

    fn failed(&self) -> bool {
        matches!(self, Verdict::Broken | Verdict::Worked | Verdict::Other)
    }
}

fn verdict(way: Way, status: StatusCode, body: &str, changed: bool) -> Verdict {
    if way == Way::Control {
        return if status.is_success() {
            Verdict::Accepted
        } else {
            Verdict::Broken
        };
    }
    if status.is_success() || changed {
        Verdict::Worked
    } else if status == StatusCode::FORBIDDEN && body.contains(REFUSAL) {
        Verdict::Refused
    } else {
        Verdict::Other
    }
}

struct Row {
    method: String,
    route: &'static str,
    way: Way,
    status: u16,
    verdict: Verdict,
    /// Snapshot changes, and the body when the run failed.
    detail: String,
}

/// Set the `Origin` and `Sec-Fetch-Site` headers `way` sends on `request`,
/// replacing any it has, and the site's `Host`.
pub(in crate::api) fn send_as(way: Way, request: &mut axum::http::Request<axum::body::Body>) {
    let (origin, site) = way.headers();
    let headers = request.headers_mut();
    headers.insert(header::HOST, HeaderValue::from_static(SITE_HOST));
    headers.insert(header::ORIGIN, HeaderValue::from_static(origin));
    match site {
        Some(site) => {
            headers.insert("sec-fetch-site", HeaderValue::from_static(site));
        }
        None => {
            headers.remove("sec-fetch-site");
        }
    }
}

async fn run(fixture: &Fixture, prepared: &PreparedWorlds<'_>, world: RunWorld, way: Way) -> Row {
    let world = run_world(fixture, &prepared.worlds, world).await;
    assert_eq!(
        world.state.public_base_url, SITE_ORIGIN,
        "the control's Origin must be the state's base URL"
    );
    let mut request = build_request(
        fixture,
        &world,
        Credential::Session,
        (fixture.request)(&world),
    );
    send_as(way, &mut request);
    let before = Snapshot::admitted(&world).await;
    let (status, mut body) = send(&world, request).await;
    let after = Snapshot::admitted(&world).await;
    let changes = before.diff(&after);
    let verdict = verdict(way, status, &body, !changes.is_empty());
    let detail = if verdict.failed() {
        body.truncate(160);
        format!("{changes}; body: {body}")
    } else {
        changes.to_string()
    };
    Row {
        method: fixture.method.to_string(),
        route: fixture.route,
        way,
        status: status.as_u16(),
        verdict,
        detail,
    }
}

/// The control run and, when it is accepted, the attack runs of
/// `fixture`, each in its own restored world.
async fn classify(fixture: &Fixture) -> Vec<Row> {
    let mut prepared = PreparedWorlds::new(fixture);
    let world = prepared.get(Preparation::Seeded).await;
    let control = run(fixture, &prepared, world, Way::Control).await;
    let accepted = control.verdict == Verdict::Accepted;
    let mut rows = vec![control];
    if accepted {
        for way in Way::ATTACKS {
            rows.push(run(fixture, &prepared, world, way).await);
        }
    }
    prepared.worlds.release().await;
    rows
}

/// Every fixture this mode sends: the writing ones and the no-write ones.
fn sent() -> Vec<Fixture> {
    let mut fixtures = fixtures::all();
    fixtures.extend(fixtures::no_write_all());
    fixtures
}

fn render(rows: &[Row]) -> String {
    let mut table = String::new();
    for row in rows {
        table.push_str(&format!(
            "{} {} | {} | {} | {} | {}\n",
            row.method,
            row.route,
            row.way.name(),
            row.status,
            row.verdict.name(),
            row.detail
        ));
    }
    table
}

async fn check_shard(shard: usize) {
    let mut rows = Vec::new();
    for fixture in sent().iter().skip(shard).step_by(SHARDS) {
        rows.extend(classify(fixture).await);
    }
    let table = render(&rows);
    println!("{table}");
    let failed: Vec<String> = rows
        .iter()
        .filter(|row| row.verdict.failed())
        .map(|row| {
            format!(
                "{} {} {}: {} {}",
                row.method,
                row.route,
                row.way.name(),
                row.verdict.name(),
                row.status
            )
        })
        .collect();
    assert!(
        failed.is_empty(),
        "cookie writes from another origin:\n{}\n\n{table}",
        failed.join("\n")
    );
}

/// One test per shard, named `shard_<n>`.
macro_rules! shards {
    ($($test:ident => $shard:literal,)*) => {
        const _: () = assert!([$($shard),*].len() == SHARDS, "one test per shard");
        $(
            #[tokio::test]
            async fn $test() {
                super::check_shard($shard).await;
            }
        )*
    };
}

mod a_session_write_from_another_origin_is_refused {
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

#[test]
fn an_attack_run_is_classified_by_its_answer_and_changes() {
    let refusal = format!("{{\"error\":\"{REFUSAL}\"}}");
    let cases = [
        (StatusCode::OK, "", false, Verdict::Worked),
        (StatusCode::NO_CONTENT, "", false, Verdict::Worked),
        (
            StatusCode::FORBIDDEN,
            refusal.as_str(),
            true,
            Verdict::Worked,
        ),
        (
            StatusCode::FORBIDDEN,
            refusal.as_str(),
            false,
            Verdict::Refused,
        ),
        (
            StatusCode::FORBIDDEN,
            "{\"error\":\"Forbidden\"}",
            false,
            Verdict::Other,
        ),
        (StatusCode::NOT_FOUND, "", false, Verdict::Other),
    ];
    for (status, body, changed, expected) in cases {
        for way in Way::ATTACKS {
            assert_eq!(
                verdict(way, status, body, changed),
                expected,
                "{} {status} changed={changed}",
                way.name()
            );
        }
    }
}

#[test]
fn a_control_run_is_accepted_only_on_success() {
    assert_eq!(
        verdict(Way::Control, StatusCode::OK, "", true),
        Verdict::Accepted
    );
    assert_eq!(
        verdict(Way::Control, StatusCode::FORBIDDEN, REFUSAL, false),
        Verdict::Broken
    );
}
