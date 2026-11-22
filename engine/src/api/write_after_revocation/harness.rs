//! Control and attack runs for one fixture, each on a fresh world.
//!
//! The control run counts check-point hits K and requires a 2xx response that
//! changes the snapshot. Each attack run holds the request at one point,
//! revokes the actor through the real HTTP endpoint, and compares snapshots
//! taken before and after the request is released.

use super::check_points;
use super::fixtures::{Fixture, FixtureRequest, RequestBody};
use super::snapshot::{Changes, Snapshot};
use super::world::{Actor, PASSWORD, World};
use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use http_body_util::BodyExt;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use tower::ServiceExt;

const NEW_PASSWORD: &str = "Synthetic-Revoked-Password-8841!";
/// Longest wait for a held request to reach its window.
const REACH_WINDOW: Duration = Duration::from_secs(10);
/// A revocation still running after this long is waiting for the held request.
const REVOCATION_WAIT: Duration = Duration::from_secs(5);
const RESPONSE_WAIT: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Debug)]
enum Revocation {
    /// The actor changes their own password, which revokes their sessions.
    Credential,
    /// Another admin removes the authority the route's level requires.
    Authority,
}

impl Revocation {
    fn name(self) -> &'static str {
        match self {
            Revocation::Credential => "credential",
            Revocation::Authority => "authority",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Window {
    /// Paused at a check point.
    Pause,
    /// The JSON body held after its first byte.
    BodyHold,
}

impl Window {
    fn name(self) -> &'static str {
        match self {
            Window::Pause => "pause",
            Window::BodyHold => "body-hold",
        }
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Refused,
    Landed,
    Other,
}

struct Line {
    kind: &'static str,
    k: String,
    label: String,
    window: &'static str,
    outcome: String,
    status: String,
    changes: String,
}

fn route_level(fixture: &Fixture) -> AuthLevel {
    ROUTE_POLICIES
        .iter()
        .find(|policy| policy.method == fixture.method && policy.path == fixture.route)
        .map(|policy| policy.auth)
        .unwrap_or_else(|| {
            panic!(
                "{} {} is not in ROUTE_POLICIES",
                fixture.method, fixture.route
            )
        })
}

/// The value of `{name}` in `uri` for the route template `route`.
fn path_param(route: &str, uri: &str, name: &str) -> Option<String> {
    let path = uri.split('?').next().unwrap_or(uri);
    let wanted = format!("{{{name}}}");
    route
        .split('/')
        .zip(path.split('/'))
        .find(|(template, _)| *template == wanted)
        .map(|(_, value)| value.to_owned())
}

/// Stream that reports when the handler first polls it.
struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = self.rx.poll_recv(cx);
        if matches!(next, Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        next
    }
}

fn builder(fixture: &Fixture, world: &World, uri: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(fixture.method.clone())
        .uri(uri)
        .header(
            header::COOKIE,
            format!("sakka_session={}", world.account(fixture.actor).session),
        )
}

fn build_request(fixture: &Fixture, world: &World, request: FixtureRequest) -> Request<Body> {
    let builder = builder(fixture, world, &request.uri);
    match request.body {
        RequestBody::Empty => builder.body(Body::empty()),
        RequestBody::Json(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string())),
        RequestBody::Raw {
            content_type,
            bytes,
        } => builder
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(bytes)),
    }
    .expect("request")
}

async fn read_response(response: Response) -> (StatusCode, String) {
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .map(|body| body.to_bytes())
        .unwrap_or_default();
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    text.truncate(300);
    (status, text)
}

async fn send(world: &World, request: Request<Body>) -> (StatusCode, String) {
    let response = world.app.clone().oneshot(request).await.expect("router");
    read_response(response).await
}

fn json_request(
    method: &str,
    uri: &str,
    session: &str,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("sakka_session={session}"));
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("revocation request")
}

/// Revoke through the real endpoint. Returns a description of how, or the
/// failing status and body.
async fn revoke(
    world: &World,
    fixture: &Fixture,
    level: AuthLevel,
    kind: Revocation,
    uri: &str,
) -> Result<String, String> {
    let actor = world.account(fixture.actor).clone();
    let revoker = world.account(Actor::Revoker).clone();
    let (description, request) = match (kind, level) {
        (Revocation::Credential, _) => (
            "PUT /auth/password".to_owned(),
            json_request(
                "PUT",
                "/auth/password",
                &actor.session,
                Some(serde_json::json!({"current": PASSWORD, "new": NEW_PASSWORD})),
            ),
        ),
        (Revocation::Authority, AuthLevel::Admin) => (
            "PATCH /admin/users/{id}/role user".to_owned(),
            json_request(
                "PATCH",
                &format!("/admin/users/{}/role", actor.id),
                &revoker.session,
                Some(serde_json::json!({"role": "user"})),
            ),
        ),
        (Revocation::Authority, AuthLevel::Operator) => {
            // No HTTP endpoint removes an operator assignment.
            let removed = sakka_db::operators::revoke(&world.state.pool, actor.id)
                .await
                .map_err(|error| error.to_string())?;
            return if removed {
                Ok("sakka_db::operators::revoke".to_owned())
            } else {
                Err("operator assignment was not present".to_owned())
            };
        }
        (Revocation::Authority, AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite) => {
            let space = path_param(fixture.route, uri, "space")
                .ok_or_else(|| "route has no {space} parameter".to_owned())?;
            (
                "DELETE /admin/spaces/{space}/permissions/{user_id}".to_owned(),
                json_request(
                    "DELETE",
                    &format!("/admin/spaces/{space}/permissions/{}", actor.id),
                    &revoker.session,
                    None,
                ),
            )
        }
        (Revocation::Authority, other) => {
            return Err(format!("no authority revocation for {other:?}"));
        }
    };
    let (status, body) = send(world, request).await;
    if status.is_success() {
        Ok(description)
    } else {
        Err(format!("{description}: {status} {body}"))
    }
}

fn authority_applies(level: AuthLevel) -> bool {
    matches!(
        level,
        AuthLevel::Admin | AuthLevel::Operator | AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite
    )
}

struct Control {
    labels: Vec<&'static str>,
    line: Line,
    broken: Option<String>,
}

async fn control(fixture: &Fixture) -> Control {
    let world = World::build().await;
    if let Some(setup) = fixture.setup {
        setup(&world).await;
    }
    let request = build_request(fixture, &world, (fixture.request)(&world));
    let before = Snapshot::take(&world.state).await;
    let armed = check_points::count(fixture.actor.username());
    let (status, body) = send(&world, request).await;
    let labels = armed.hits();
    drop(armed);
    let after = Snapshot::take(&world.state).await;
    let changes = before.diff(&after);
    let broken = if !status.is_success() {
        Some(format!("control returned {status}: {body}"))
    } else if changes.is_empty() {
        Some("control run wrote nothing".to_owned())
    } else {
        None
    };
    Control {
        line: Line {
            kind: "control",
            k: format!("K={}", labels.len()),
            label: labels.join(" > "),
            window: "-",
            outcome: if broken.is_some() { "BROKEN" } else { "OK" }.to_owned(),
            status: status.as_u16().to_string(),
            changes: changes.to_string(),
        },
        labels,
        broken,
    }
}

/// What a held request is waiting on.
enum Hold {
    Pause(check_points::Pause),
    Body {
        tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
        rest: Bytes,
        started: Arc<tokio::sync::Notify>,
    },
}

async fn attack(
    fixture: &Fixture,
    level: AuthLevel,
    kind: Revocation,
    k: usize,
    labels: &[&'static str],
) -> (Line, bool) {
    let world = World::build().await;
    if let Some(setup) = fixture.setup {
        setup(&world).await;
    }
    let built = (fixture.request)(&world);
    let uri = built.uri.clone();
    let window = if k == 0 && matches!(built.body, RequestBody::Json(_)) {
        Window::BodyHold
    } else {
        Window::Pause
    };
    let mut line = Line {
        kind: kind.name(),
        k: k.to_string(),
        label: labels.get(k).copied().unwrap_or("-").to_owned(),
        window: window.name(),
        outcome: String::new(),
        status: "-".into(),
        changes: "-".into(),
    };
    let (armed, hold, request) = match window {
        Window::Pause => {
            let (armed, pause) = check_points::pause_at(fixture.actor.username(), k);
            (
                armed,
                Hold::Pause(pause),
                build_request(fixture, &world, built),
            )
        }
        Window::BodyHold => {
            let RequestBody::Json(value) = built.body else {
                unreachable!("body hold needs a JSON body")
            };
            let payload = Bytes::from(value.to_string());
            let (tx, rx) = tokio::sync::mpsc::channel(2);
            tx.send(Ok(payload.slice(..1))).await.expect("first byte");
            let started = Arc::new(tokio::sync::Notify::new());
            let request = builder(fixture, &world, &built.uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from_stream(ObservedBody {
                    rx,
                    started: started.clone(),
                }))
                .expect("held request");
            (
                check_points::count(fixture.actor.username()),
                Hold::Body {
                    tx,
                    rest: payload.slice(1..),
                    started,
                },
                request,
            )
        }
    };
    let mut held = tokio::spawn({
        let app = world.app.clone();
        async move { app.oneshot(request).await.expect("router") }
    });

    // Wait for the request to reach its window.
    let (hold, reached) = match hold {
        Hold::Pause(pause) => {
            let check_points::Pause { started, resume } = pause;
            tokio::select! {
                reached = tokio::time::timeout(REACH_WINDOW, started) => {
                    (Release::Pause(resume), reached.ok().and_then(Result::ok).map(|(_, label)| label.to_owned()))
                }
                response = &mut held => {
                    let (status, body) = read_response(response.expect("request task")).await;
                    line.outcome = "OTHER".into();
                    line.status = status.as_u16().to_string();
                    line.changes = format!("finished before check point {k}: {body}");
                    return (line, false);
                }
            }
        }
        Hold::Body { tx, rest, started } => {
            tokio::select! {
                reached = tokio::time::timeout(REACH_WINDOW, started.notified()) => {
                    let hits = armed.hits();
                    let label = format!("after {}", hits.last().copied().unwrap_or("start"));
                    (Release::Body(tx, rest), reached.ok().map(|_| label))
                }
                response = &mut held => {
                    let (status, body) = read_response(response.expect("request task")).await;
                    line.outcome = "OTHER".into();
                    line.status = status.as_u16().to_string();
                    line.changes = format!("finished before reading its body: {body}");
                    return (line, false);
                }
            }
        }
    };
    let Some(label) = reached else {
        line.outcome = "OTHER".into();
        line.changes = "request did not reach its window".into();
        held.abort();
        return (line, false);
    };
    line.label = label;

    let revocation = {
        let world = &world;
        let uri = uri.clone();
        async move { revoke(world, fixture, level, kind, &uri).await }
    };
    tokio::pin!(revocation);
    let Ok(revoked) = tokio::time::timeout(REVOCATION_WAIT, &mut revocation).await else {
        // BLOCKED: the revocation waits for a lock the held request owns, so
        // the two cannot interleave at this point. Release it and let both finish.
        hold.release().await;
        let response = tokio::time::timeout(RESPONSE_WAIT, held)
            .await
            .expect("held response")
            .expect("request task");
        let (status, _) = read_response(response).await;
        let after = tokio::time::timeout(RESPONSE_WAIT, revocation)
            .await
            .expect("revocation after release");
        line.status = status.as_u16().to_string();
        return match after {
            Ok(_) => {
                line.outcome = "BLOCKED".into();
                line.changes = "revocation waited for the held request".into();
                (line, true)
            }
            Err(error) => {
                line.outcome = "OTHER".into();
                line.changes = format!("revocation failed: {error}");
                (line, false)
            }
        };
    };
    if let Err(error) = revoked {
        hold.release().await;
        let _ = held.await;
        line.outcome = "OTHER".into();
        line.changes = format!("revocation failed: {error}");
        return (line, false);
    }
    let s1 = Snapshot::take(&world.state).await;
    hold.release().await;
    let response = tokio::time::timeout(RESPONSE_WAIT, held)
        .await
        .expect("held response")
        .expect("request task");
    drop(armed);
    let (status, body) = read_response(response).await;
    let s2 = Snapshot::take(&world.state).await;
    let changes: Changes = s1.diff(&s2);
    line.status = status.as_u16().to_string();
    let outcome = if !changes.is_empty() {
        Outcome::Landed
    } else if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        Outcome::Refused
    } else {
        Outcome::Other
    };
    line.changes = match outcome {
        Outcome::Other => format!("{changes}; body: {body}"),
        _ => changes.to_string(),
    };
    line.outcome = match outcome {
        Outcome::Refused => "REFUSED",
        Outcome::Landed => "LANDED",
        Outcome::Other => "OTHER",
    }
    .into();
    (line, outcome == Outcome::Refused)
}

enum Release {
    Pause(tokio::sync::oneshot::Sender<()>),
    Body(
        tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
        Bytes,
    ),
}

impl Release {
    async fn release(self) {
        match self {
            Release::Pause(resume) => {
                let _ = resume.send(());
            }
            Release::Body(tx, rest) => {
                let _ = tx.send(Ok(rest)).await;
                drop(tx);
            }
        }
    }
}

fn render(route: &str, lines: &[Line]) -> String {
    let mut table = String::new();
    for line in lines {
        table.push_str(&format!(
            "{route} | {} | k={} | {} | {} | {} | {} | {}\n",
            line.kind, line.k, line.label, line.window, line.outcome, line.status, line.changes
        ));
    }
    table
}

/// Run the control and every attack run for `fixture`; panic on a broken
/// control run or any attack run that is not refused or blocked.
pub(super) async fn check(fixture: &Fixture) {
    let level = route_level(fixture);
    assert_ne!(
        fixture.actor,
        Actor::Revoker,
        "the revoking account cannot be the actor"
    );
    let route = format!("{} {}", fixture.method, fixture.route);
    let control = control(fixture).await;
    let mut lines = vec![control.line];
    let mut failed = Vec::new();
    if let Some(reason) = control.broken {
        failed.push(reason);
    } else {
        let mut kinds = vec![Revocation::Credential];
        if authority_applies(level) {
            kinds.push(Revocation::Authority);
        }
        for kind in kinds {
            for k in 0..control.labels.len() {
                let (line, passed) = attack(fixture, level, kind, k, &control.labels).await;
                if !passed {
                    failed.push(format!("{} k={k}: {}", kind.name(), line.outcome));
                }
                lines.push(line);
            }
        }
    }
    let table = render(&route, &lines);
    println!("{table}");
    assert!(
        failed.is_empty(),
        "{route} ({level:?}) has failing runs: {failed:?}\n{table}"
    );
}

#[test]
fn path_param_reads_the_named_segment() {
    assert_eq!(
        path_param(
            "/admin/spaces/{space}/permissions/{user_id}",
            "/admin/spaces/docs/permissions/7",
            "space"
        )
        .as_deref(),
        Some("docs")
    );
    assert_eq!(
        path_param("/admin/users/{id}", "/admin/users/3", "space"),
        None
    );
}
