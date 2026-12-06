//! Attack runs that end near the held request's route timeout. The timeout
//! starts when the held request is sent; once it passes, the request answers
//! 504 and its writes roll back, so the run no longer shows what the
//! revocation was ordered behind.

use super::{Attack, Line, Outcome, PreparedWorlds, attack, control, render};
use crate::api::web_config::ROUTE_TIMEOUT;
use crate::api::write_after_revocation::fixtures::{self, Fixture};
use crate::api::write_after_revocation::revocation::{Preparation, Revocation};
use crate::api::write_after_revocation::world::Credential;
use axum::Router;
use axum::extract::Request;
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use std::time::Duration;

/// The last check point before the request writes: inside its write
/// transaction on PostgreSQL, before it on SQLite.
#[cfg(feature = "postgres")]
const BEFORE_WRITE: &str = "write_authority::held";
#[cfg(not(feature = "postgres"))]
const BEFORE_WRITE: &str = "write_authority::begin";

fn fixture_for(method: Method, route: &str) -> Fixture {
    fixtures::all()
        .into_iter()
        .find(|fixture| fixture.method == method && fixture.route == route)
        .unwrap_or_else(|| panic!("no fixture for {method} {route}"))
}

/// Delay every password change until after the route timeout of a request
/// sent at the same moment.
async fn delay_password_change(request: Request, next: Next) -> Response {
    if request.method() == Method::PUT && request.uri().path() == "/auth/password" {
        tokio::time::sleep(ROUTE_TIMEOUT + Duration::from_secs(1)).await;
    }
    next.run(request).await
}

fn slow_password_change(router: Router) -> Router {
    router.layer(axum::middleware::from_fn(delay_password_change))
}

/// One attack run with the actor's session, held at check point `label`
/// (hit once in the control run) and revoked by a password change. Returns
/// the run's table row with it.
async fn attack_at(fixture: &Fixture, label: &str) -> (String, Line, Outcome) {
    let mut prepared = PreparedWorlds::new(fixture);
    let seeded = prepared.get(Preparation::Seeded).await;
    let control = control(
        fixture,
        Credential::Session,
        Preparation::Seeded,
        &prepared.worlds,
        seeded,
    )
    .await;
    assert_eq!(control.broken, None, "control run");
    let hits: Vec<usize> = (0..control.labels.len())
        .filter(|&k| control.labels[k] == label)
        .collect();
    let [k] = hits[..] else {
        panic!(
            "check point {label} is not hit exactly once: {:?}",
            control.labels
        )
    };
    let (line, outcome) = attack(Attack {
        fixture,
        worlds: &prepared.worlds,
        world: seeded,
        credential: Credential::Session,
        kind: Revocation::PasswordChange,
        k,
        labels: &control.labels,
    })
    .await;
    prepared.worlds.release().await;
    let route = format!("{} {}", fixture.method, fixture.route);
    let row = render(&route, std::slice::from_ref(&line));
    println!("{row}");
    (row, line, outcome)
}

#[tokio::test]
async fn a_revocation_slower_than_the_route_timeout_is_reported_before_the_held_request_times_out()
{
    let fixture = fixture_for(
        Method::POST,
        "/admin/posts/{space}/{category}/{slug}/access",
    )
    .with_router(slow_password_change);
    let (row, line, outcome) = attack_at(&fixture, BEFORE_WRITE).await;
    assert_ne!(
        line.status, "504",
        "the held request reached its route timeout before it was released:\n{row}"
    );
    assert_eq!(outcome, Outcome::Other, "{row}");
    assert!(
        line.changes.starts_with("revocation did not finish"),
        "{row}"
    );
}

/// A post creation owns the project gate exclusively while it writes, so the
/// password change waits for it. Once released, the request also takes the
/// gate shared after its write; the revocation queued ahead of it then has to
/// run for the request to answer.
#[tokio::test]
async fn a_request_released_after_a_gate_wait_answers_before_its_route_timeout() {
    let fixture = fixture_for(Method::POST, "/spaces/{space}/{category}/posts");
    let (row, line, outcome) = attack_at(&fixture, "request_policy::require_space_write").await;
    assert!(
        line.status.starts_with('2'),
        "the held request did not answer before its route timeout:\n{row}"
    );
    assert_eq!(outcome, Outcome::Blocked, "{row}");
}
