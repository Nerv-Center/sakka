//! Control and attack runs for one fixture. Each run gets its own world,
//! restored from one built and captured per preparation (see `restore`), or
//! built from scratch for a fixture with `fresh_worlds`.
//!
//! For each credential the actor can present, the control run counts
//! check-point hits K and requires a 2xx response that changes the snapshot.
//! Each attack run holds the request at one point, revokes the actor through
//! one revocation kind, and compares snapshots taken before and after the
//! request is released.
//!
//! A revocation that does not finish while the request is held is BLOCKED
//! only when the project gate counters show the held request owning the gate
//! (shared or exclusive) and the revocation waiting for it exclusively. Any
//! other wait is OTHER, except at a check point inside the request's own
//! write transaction (`IN_TRANSACTION_CHECKS`). There a revocation is BLOCKED
//! when PostgreSQL shows it waiting on a lock held by the backend the request
//! recorded at that check point, and it then finishes once the request is
//! released.

use super::check_points;
use super::fixtures::{Fixture, FixtureRequest, RequestBody};
use super::restore::{WorldId, Worlds, wait_for_builds};
use super::revocation::{
    Preparation, Revocation, credentials, revocations, revoke, target_space_visibility,
};
use super::snapshot::{Changes, Snapshot};
use super::world::{Actor, Credential, World};
use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
use crate::mutation_store::gate_observe::{self, GateCounts};
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use http_body_util::BodyExt;
use sakka_content::content::space_visibility::SpaceVisibility;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use tower::ServiceExt;

/// Longest wait for a held request to reach its window.
const REACH_WINDOW: Duration = Duration::from_secs(10);
/// Longest wait for a revocation that neither the gate counters nor the lock
/// watch explain. It covers a revocation that first waits for a pool
/// connection, which sqlx gives up on after 30 seconds.
const REVOCATION_WAIT: Duration = Duration::from_secs(40);
/// How often the gate counters are read while a revocation runs.
const GATE_POLL: Duration = Duration::from_millis(10);
const RESPONSE_WAIT: Duration = Duration::from_secs(40);

/// The gate state that makes a waiting revocation BLOCKED: the held request
/// owns the gate shared and the revocation waits for it exclusively.
const GATE_BLOCKED: GateCounts = GateCounts {
    shared_held: 1,
    exclusive_held: 0,
    exclusive_waiting: 1,
};

/// The held request owns the gate exclusively and the revocation waits for
/// it, so the two cannot interleave: BLOCKED as well.
const GATE_HELD_EXCLUSIVE: GateCounts = GateCounts {
    shared_held: 0,
    exclusive_held: 1,
    exclusive_waiting: 1,
};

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
    Blocked,
    /// A 2xx with no change on a route listed in `SUCCEEDS_UNCHANGED`.
    SucceededUnchanged,
    Other,
}

/// Check points that sit inside a write transaction the request already
/// opened (PostgreSQL builds only; on SQLite the write queue already orders
/// the revocation behind the request). A revocation that waits there on a
/// lock the request's transaction holds, and finishes once the request is
/// released, was ordered after the request's write: BLOCKED.
const IN_TRANSACTION_CHECKS: [&str; 1] = ["write_authority::held"];

/// Routes that must succeed for a revoked credential as long as they write
/// nothing after the revocation. Signing out answers 204 whether or not the
/// session still exists.
const SUCCEEDS_UNCHANGED: [(&str, &str); 1] = [("POST", "/auth/logout")];

/// Routes whose success revokes the actor's own credentials. A revocation
/// that waited for the project gate such a request held runs after it, and
/// then finds the credential it presents gone (401): it was still ordered
/// after the request, so the run is BLOCKED.
const REVOKES_OWN_CREDENTIALS: [(&str, &str); 1] = [("PUT", "/auth/password")];

/// The outcome of a run that was released after the revocation finished.
fn released_outcome(
    method: &axum::http::Method,
    route: &str,
    status: StatusCode,
    changed: bool,
) -> Outcome {
    if changed {
        Outcome::Landed
    } else if refusal(status) {
        Outcome::Refused
    } else if status.is_success() && SUCCEEDS_UNCHANGED.contains(&(method.as_str(), route)) {
        Outcome::SucceededUnchanged
    } else {
        Outcome::Other
    }
}

impl Outcome {
    fn name(&self) -> &'static str {
        match self {
            Outcome::Refused => "REFUSED",
            Outcome::Landed => "LANDED",
            Outcome::Blocked => "BLOCKED",
            Outcome::SucceededUnchanged => "SUCCEEDED-UNCHANGED",
            Outcome::Other => "OTHER",
        }
    }

    fn passed(&self) -> bool {
        matches!(
            self,
            Outcome::Refused | Outcome::Blocked | Outcome::SucceededUnchanged
        )
    }
}

struct Line {
    credential: &'static str,
    kind: &'static str,
    k: String,
    label: String,
    window: &'static str,
    outcome: String,
    status: String,
    changes: String,
}

pub(super) fn route_level(method: &axum::http::Method, route: &str) -> AuthLevel {
    ROUTE_POLICIES
        .iter()
        .find(|policy| policy.method == method && policy.path == route)
        .map(|policy| policy.auth)
        .unwrap_or_else(|| panic!("{method} {route} is not in ROUTE_POLICIES"))
}

/// The value of `{name}` in `uri` for the route template `route`.
pub(super) fn path_param(route: &str, uri: &str, name: &str) -> Option<String> {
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

fn builder(
    fixture: &Fixture,
    world: &World,
    credential: Credential,
    uri: &str,
) -> axum::http::request::Builder {
    let (name, value) = world.account(fixture.actor).credential_header(credential);
    Request::builder()
        .method(fixture.method.clone())
        .uri(uri)
        .header(name, value)
}

pub(super) fn build_request(
    fixture: &Fixture,
    world: &World,
    credential: Credential,
    request: FixtureRequest,
) -> Request<Body> {
    let builder = builder(fixture, world, credential, &request.uri);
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

fn describe_request(fixture: &Fixture, request: &FixtureRequest) -> String {
    let body = match &request.body {
        RequestBody::Empty => "no body".to_owned(),
        RequestBody::Json(value) => value.to_string(),
        RequestBody::Raw {
            content_type,
            bytes,
        } => format!("{content_type}, {} bytes", bytes.len()),
    };
    format!("{} {} {body}", fixture.method, request.uri)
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

pub(super) async fn send(world: &World, request: Request<Body>) -> (StatusCode, String) {
    let response = world.app.clone().oneshot(request).await.expect("router");
    read_response(response).await
}

/// A refusal status. 404 counts because a route hides a private resource
/// from an actor who lost access to it; the control run already showed the
/// same request reaches the resource.
fn refusal(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    )
}

struct Control {
    labels: Vec<&'static str>,
    /// Visibility of the space the request names, read before it ran.
    target_space: Option<SpaceVisibility>,
    /// Method, URI and body of the request.
    request: String,
    line: Line,
    broken: Option<String>,
}

/// Build the world `fixture` runs in under `preparation` and run its setup.
async fn build_world(fixture: &Fixture, preparation: Preparation) -> World {
    let mut world = World::build().await;
    preparation.apply(&world, fixture.actor).await;
    add_router_layer(fixture, &mut world);
    if let Some(setup) = fixture.setup {
        setup(&world).await;
    }
    world
}

/// Build the world `fixture` runs in under `preparation`, run its setup and
/// capture it into `worlds`.
async fn capture(fixture: &Fixture, preparation: Preparation, worlds: &mut Worlds) -> WorldId {
    worlds
        .capture(build_world(fixture, preparation).await)
        .await
}

/// Where a run of a fixture gets its world.
#[derive(Clone, Copy)]
pub(super) enum RunWorld {
    /// Restored from a captured world.
    Restored(WorldId),
    /// Built from scratch under a preparation, for a fixture with
    /// `fresh_worlds`.
    Fresh(Preparation),
}

/// A world for one run of `fixture`.
pub(super) async fn run_world(fixture: &Fixture, worlds: &Worlds, run: RunWorld) -> World {
    match run {
        RunWorld::Restored(id) => {
            let mut world = worlds.restore(id).await;
            add_router_layer(fixture, &mut world);
            if let Some(setup) = fixture.each_run {
                setup(&world).await;
            }
            world
        }
        RunWorld::Fresh(preparation) => {
            let world = build_world(fixture, preparation).await;
            wait_for_builds(&world).await;
            world
        }
    }
}

fn add_router_layer(fixture: &Fixture, world: &mut World) {
    if let Some(layer) = fixture.router {
        world.app = layer(world.app.clone());
    }
}

/// The captured worlds of one fixture, one per preparation, each built when
/// a run first needs it. A fixture with `fresh_worlds` captures none.
pub(super) struct PreparedWorlds<'a> {
    fixture: &'a Fixture,
    pub(super) worlds: Worlds,
    captured: Vec<(Preparation, WorldId)>,
}

impl<'a> PreparedWorlds<'a> {
    pub(super) fn new(fixture: &'a Fixture) -> Self {
        Self {
            fixture,
            worlds: Worlds::new(),
            captured: Vec::new(),
        }
    }

    pub(super) async fn get(&mut self, preparation: Preparation) -> RunWorld {
        if self.fixture.fresh_worlds {
            return RunWorld::Fresh(preparation);
        }
        if let Some((_, id)) = self
            .captured
            .iter()
            .find(|(captured, _)| *captured == preparation)
        {
            return RunWorld::Restored(*id);
        }
        let id = capture(self.fixture, preparation, &mut self.worlds).await;
        self.captured.push((preparation, id));
        RunWorld::Restored(id)
    }
}

async fn control(
    fixture: &Fixture,
    credential: Credential,
    preparation: Preparation,
    worlds: &Worlds,
    run: RunWorld,
) -> Control {
    let world = run_world(fixture, worlds, run).await;
    let built = (fixture.request)(&world);
    let target_space = target_space_visibility(&world, fixture, &built.uri).await;
    let description = describe_request(fixture, &built);
    let request = build_request(fixture, &world, credential, built);
    let before = Snapshot::take(&world).await;
    let armed = check_points::count(fixture.actor.username());
    let (status, body) = send(&world, request).await;
    let labels = armed.hits();
    drop(armed);
    let after = Snapshot::take(&world).await;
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
            credential: credential.name(),
            kind: preparation.control_name(),
            k: format!("K={}", labels.len()),
            label: labels.join(" > "),
            window: "-",
            outcome: if broken.is_some() { "BROKEN" } else { "OK" }.to_owned(),
            status: status.as_u16().to_string(),
            changes: changes.to_string(),
        },
        labels,
        target_space,
        request: description,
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

/// How a revocation sent while the request is held ended.
#[derive(Debug)]
enum RevocationWait {
    Finished(Result<String, String>),
    /// Waiting for the exclusive gate the held request owns shared.
    GateBlocked,
    /// Waiting for the exclusive gate the held request owns exclusively.
    GateHeldExclusive,
    /// The revocation waits on a lock the held request's write transaction
    /// holds (PostgreSQL only).
    #[cfg_attr(
        not(feature = "postgres"),
        expect(dead_code, reason = "only the PostgreSQL lock watch returns it")
    )]
    TransactionLock,
    /// Still running after the wait's limit with the gate counters at this.
    Stuck(GateCounts),
}

/// Wait for `revocation` while the request is held. `held` is the PostgreSQL
/// backend of the request's write transaction when the request is held
/// inside it. `limit` bounds a wait that neither the gate counters nor the
/// lock watch explain.
async fn wait_for_revocation<F>(
    project_dir: &std::path::Path,
    pool: &sakka_db::Pool,
    mut revocation: Pin<&mut F>,
    held: Option<i32>,
    limit: Duration,
) -> RevocationWait
where
    F: Future<Output = Result<String, String>>,
{
    let deadline = tokio::time::Instant::now() + limit;
    #[cfg(feature = "postgres")]
    let mut lock_watch = if let Some(held) = held {
        Some(super::lock_watch::LockWatch::open(pool, held).await)
    } else {
        None
    };
    #[cfg(not(feature = "postgres"))]
    let _ = (pool, held);
    loop {
        tokio::select! {
            biased;
            result = &mut revocation => return RevocationWait::Finished(result),
            () = tokio::time::sleep(GATE_POLL) => {
                let counts = gate_observe::counts(project_dir);
                if counts == GATE_BLOCKED {
                    return RevocationWait::GateBlocked;
                }
                if counts == GATE_HELD_EXCLUSIVE {
                    return RevocationWait::GateHeldExclusive;
                }
                #[cfg(feature = "postgres")]
                if let Some(watch) = lock_watch.as_mut()
                    && watch.revocation_waits().await
                {
                    return RevocationWait::TransactionLock;
                }
                if tokio::time::Instant::now() >= deadline {
                    return RevocationWait::Stuck(counts);
                }
            }
        }
    }
}

struct Attack<'a> {
    fixture: &'a Fixture,
    worlds: &'a Worlds,
    world: RunWorld,
    credential: Credential,
    kind: Revocation,
    k: usize,
    labels: &'a [&'static str],
}

async fn attack(attack: Attack<'_>) -> (Line, Outcome) {
    let Attack {
        fixture,
        worlds,
        world,
        credential,
        kind,
        k,
        labels,
    } = attack;
    let world = run_world(fixture, worlds, world).await;
    let built = (fixture.request)(&world);
    let uri = built.uri.clone();
    let window = if k == 0 && matches!(built.body, RequestBody::Json(_)) {
        Window::BodyHold
    } else {
        Window::Pause
    };
    let mut line = Line {
        credential: credential.name(),
        kind: kind.name(),
        k: format!("k={k}"),
        label: labels.get(k).copied().unwrap_or("-").to_owned(),
        window: window.name(),
        outcome: String::new(),
        status: "-".into(),
        changes: "-".into(),
    };
    let finish = |mut line: Line, outcome: Outcome| {
        line.outcome = outcome.name().into();
        (line, outcome)
    };
    let (armed, hold, request) = match window {
        Window::Pause => {
            let (armed, pause) = check_points::pause_at(fixture.actor.username(), k);
            (
                armed,
                Hold::Pause(pause),
                build_request(fixture, &world, credential, built),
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
            let request = builder(fixture, &world, credential, &built.uri)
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
                    line.status = status.as_u16().to_string();
                    line.changes = format!("finished before check point {k}: {body}");
                    return finish(line, Outcome::Other);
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
                    line.status = status.as_u16().to_string();
                    line.changes = format!("finished before reading its body: {body}");
                    return finish(line, Outcome::Other);
                }
            }
        }
    };
    let Some(label) = reached else {
        line.changes = "request did not reach its window".into();
        held.abort();
        return finish(line, Outcome::Other);
    };
    line.label = label;

    let revocation = revoke(&world, fixture, kind, &uri);
    tokio::pin!(revocation);
    let held_backend = IN_TRANSACTION_CHECKS
        .contains(&line.label.as_str())
        .then(|| {
            armed
                .held_backend()
                .expect("a check point inside a write transaction records its backend")
        });
    let revoked = match wait_for_revocation(
        &world.state.project_dir,
        &world.state.pool,
        revocation.as_mut(),
        held_backend,
        REVOCATION_WAIT,
    )
    .await
    {
        RevocationWait::Finished(result) => result,
        wait @ (RevocationWait::GateBlocked
        | RevocationWait::GateHeldExclusive
        | RevocationWait::TransactionLock
        | RevocationWait::Stuck(_)) => {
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
            return match (wait, after) {
                (RevocationWait::GateBlocked, Ok(_)) => {
                    line.changes = "revocation waited for the project gate".into();
                    finish(line, Outcome::Blocked)
                }
                (RevocationWait::GateBlocked, Err(error)) if error.contains(" 504 ") => {
                    line.changes =
                        format!("revocation timed out waiting for the project gate: {error}");
                    finish(line, Outcome::Blocked)
                }
                (RevocationWait::GateHeldExclusive, Ok(_)) => {
                    line.changes =
                        "revocation waited for the project gate the held request owns exclusively"
                            .into();
                    finish(line, Outcome::Blocked)
                }
                (RevocationWait::GateHeldExclusive, Err(error)) if error.contains(" 504 ") => {
                    line.changes = format!(
                        "revocation timed out waiting for the project gate the held request \
                         owns exclusively: {error}"
                    );
                    finish(line, Outcome::Blocked)
                }
                (RevocationWait::TransactionLock, Ok(_)) => {
                    line.changes =
                        "revocation waited for the write transaction the held request opened"
                            .into();
                    finish(line, Outcome::Blocked)
                }
                (RevocationWait::Stuck(counts), _) => {
                    line.changes = format!(
                        "revocation did not finish and was not waiting for the project gate \
                         (shared holders {}, exclusive holders {}, exclusive waiters {})",
                        counts.shared_held, counts.exclusive_held, counts.exclusive_waiting
                    );
                    finish(line, Outcome::Other)
                }
                (RevocationWait::GateBlocked | RevocationWait::GateHeldExclusive, Err(error))
                    if status.is_success()
                        && error.contains(" 401 ")
                        && REVOKES_OWN_CREDENTIALS
                            .contains(&(fixture.method.as_str(), fixture.route)) =>
                {
                    line.changes = format!(
                        "revocation waited for the project gate; the held request then revoked the credential it presented: {error}"
                    );
                    finish(line, Outcome::Blocked)
                }
                (_, Err(error)) => {
                    line.changes = format!("revocation failed: {error}");
                    finish(line, Outcome::Other)
                }
                (RevocationWait::Finished(_), Ok(_)) => unreachable!("matched above"),
            };
        }
    };
    if let Err(error) = revoked {
        hold.release().await;
        let _ = held.await;
        line.changes = format!("revocation failed: {error}");
        return finish(line, Outcome::Other);
    }
    let s1 = Snapshot::take(&world).await;
    hold.release().await;
    let response = tokio::time::timeout(RESPONSE_WAIT, held)
        .await
        .expect("held response")
        .expect("request task");
    drop(armed);
    let (status, body) = read_response(response).await;
    let s2 = Snapshot::take(&world).await;
    let changes: Changes = s1.diff(&s2);
    line.status = status.as_u16().to_string();
    let outcome = released_outcome(&fixture.method, fixture.route, status, !changes.is_empty());
    line.changes = match outcome {
        Outcome::Other => format!("{changes}; body: {body}"),
        _ => changes.to_string(),
    };
    finish(line, outcome)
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
            "{route} | {} | {} | {} | {} | {} | {} | {} | {}\n",
            line.credential,
            line.kind,
            line.k,
            line.label,
            line.window,
            line.outcome,
            line.status,
            line.changes
        ));
    }
    table
}

/// Run the control and every attack run for `fixture`; panic on a broken
/// control run or any attack run that is not refused or blocked.
pub(super) async fn check(fixture: &Fixture) {
    let level = route_level(&fixture.method, fixture.route);
    assert_ne!(
        fixture.actor,
        Actor::Revoker,
        "the revoking account cannot be the actor"
    );
    let route = format!("{} {}", fixture.method, fixture.route);
    let mut table = String::new();
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    let mut by_preparation = PreparedWorlds::new(fixture);
    for credential in credentials(fixture.actor) {
        let seeded_world = by_preparation.get(Preparation::Seeded).await;
        let seeded = control(
            fixture,
            credential,
            Preparation::Seeded,
            &by_preparation.worlds,
            seeded_world,
        )
        .await;
        if table.is_empty() {
            table = format!(
                "{route} ({level:?}) as {}: {}
",
                fixture.actor.username(),
                seeded.request
            );
        }
        let kinds = revocations(
            level,
            fixture.actor,
            credential,
            &seeded.labels,
            seeded.target_space,
        );
        let mut seeded = Some(seeded);
        // One control run per preparation the kinds need; each kind is
        // attacked at the check points of its own preparation's control.
        for preparation in Preparation::ALL {
            let prepared: Vec<Revocation> = kinds
                .iter()
                .copied()
                .filter(|kind| kind.preparation() == preparation)
                .collect();
            if prepared.is_empty() {
                continue;
            }
            let world = by_preparation.get(preparation).await;
            let control = match seeded.take() {
                Some(run) if preparation == Preparation::Seeded => run,
                _ => {
                    control(
                        fixture,
                        credential,
                        preparation,
                        &by_preparation.worlds,
                        world,
                    )
                    .await
                }
            };
            lines.push(control.line);
            if let Some(reason) = control.broken {
                failed.push(format!(
                    "{} {}: {reason}",
                    credential.name(),
                    preparation.control_name()
                ));
                continue;
            }
            for kind in prepared {
                for k in 0..control.labels.len() {
                    let (line, outcome) = attack(Attack {
                        fixture,
                        worlds: &by_preparation.worlds,
                        world,
                        credential,
                        kind,
                        k,
                        labels: &control.labels,
                    })
                    .await;
                    if !outcome.passed() {
                        failed.push(format!(
                            "{} {} k={k}: {}",
                            credential.name(),
                            kind.name(),
                            outcome.name()
                        ));
                    }
                    lines.push(line);
                }
            }
        }
    }
    table.push_str(&render(&route, &lines));
    println!("{table}");
    by_preparation.worlds.release().await;
    assert!(
        failed.is_empty(),
        "{route} ({level:?}) has failing runs: {failed:?}\n{table}"
    );
}

/// Prove that `fixture` makes no lasting write: a 2xx control run whose
/// snapshot does not change, for every credential.
pub(super) async fn check_no_write(fixture: &Fixture) {
    let route = format!("{} {}", fixture.method, fixture.route);
    let mut prepared = PreparedWorlds::new(fixture);
    let run = prepared.get(Preparation::Seeded).await;
    for credential in credentials(fixture.actor) {
        let world = run_world(fixture, &prepared.worlds, run).await;
        let request = build_request(fixture, &world, credential, (fixture.request)(&world));
        let before = Snapshot::take(&world).await;
        let (status, body) = send(&world, request).await;
        let after = Snapshot::take(&world).await;
        let changes = before.diff(&after);
        println!(
            "{route} | {} | no-write control | {} | {changes}",
            credential.name(),
            status.as_u16()
        );
        assert!(
            status.is_success(),
            "{route} {}: control returned {status}: {body}",
            credential.name()
        );
        assert!(
            changes.is_empty(),
            "{route} {}: control wrote {changes}",
            credential.name()
        );
    }
    prepared.worlds.release().await;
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

#[test]
fn not_found_counts_as_a_refusal() {
    assert!(refusal(StatusCode::UNAUTHORIZED));
    assert!(refusal(StatusCode::FORBIDDEN));
    assert!(refusal(StatusCode::NOT_FOUND));
    assert!(!refusal(StatusCode::OK));
    assert!(!refusal(StatusCode::CONFLICT));
}

#[test]
fn only_listed_routes_pass_with_an_unchanged_success() {
    use axum::http::Method;
    assert_eq!(
        released_outcome(&Method::POST, "/auth/logout", StatusCode::NO_CONTENT, false),
        Outcome::SucceededUnchanged
    );
    assert_eq!(
        released_outcome(&Method::POST, "/auth/logout", StatusCode::NO_CONTENT, true),
        Outcome::Landed
    );
    assert_eq!(
        released_outcome(&Method::POST, "/build", StatusCode::OK, false),
        Outcome::Other
    );
    assert_eq!(
        released_outcome(
            &Method::DELETE,
            "/auth/logout",
            StatusCode::NO_CONTENT,
            false
        ),
        Outcome::Other
    );
    assert_eq!(
        released_outcome(&Method::POST, "/build", StatusCode::FORBIDDEN, false),
        Outcome::Refused
    );
}

#[cfg(feature = "postgres")]
mod lock_wait_tests;
