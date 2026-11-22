//! Control and attack runs for one fixture, each on a fresh world.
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
//! other wait is OTHER.

use super::check_points;
use super::fixtures::{Fixture, FixtureRequest, RequestBody};
use super::snapshot::{Changes, Snapshot};
use super::world::{Actor, Credential, PASSWORD, World};
use crate::api::policy::{AuthLevel, ROUTE_POLICIES};
use crate::mutation_store::gate_observe::{self, GateCounts};
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use http_body_util::BodyExt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use tower::ServiceExt;

const NEW_PASSWORD: &str = "Synthetic-Revoked-Password-8841!";
/// Longest wait for a held request to reach its window.
const REACH_WINDOW: Duration = Duration::from_secs(10);
/// Longest wait for a revocation that is not waiting for the project gate.
const REVOCATION_WAIT: Duration = Duration::from_secs(10);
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

/// One way to take away what the request was admitted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Revocation {
    /// `PUT /auth/password` by the actor; deletes every session and API token.
    PasswordChange,
    /// `POST /auth/logout` with the actor's session.
    Logout,
    /// `DELETE /auth/tokens/{id}` of the presented token, by the actor.
    TokenDelete,
    /// `DELETE /admin/users/{id}` of the actor, by the revoker.
    AccountDelete,
    /// `PATCH /admin/users/{id}/role` to `user`, by the revoker.
    RoleChange,
    /// `sakka_db::operators::revoke`; no HTTP endpoint removes an operator.
    OperatorRemoval,
    /// `DELETE /admin/spaces/{space}/permissions/{user_id}`, by the revoker.
    SpacePermissionRemoval,
}

impl Revocation {
    pub(super) fn name(self) -> &'static str {
        match self {
            Revocation::PasswordChange => "password-change",
            Revocation::Logout => "logout",
            Revocation::TokenDelete => "token-delete",
            Revocation::AccountDelete => "account-delete",
            Revocation::RoleChange => "role-change",
            Revocation::OperatorRemoval => "operator-removal",
            Revocation::SpacePermissionRemoval => "space-permission-removal",
        }
    }
}

/// The credentials a fixture's actor is attacked with. Site admins are also
/// attacked through a personal API token.
pub(super) fn credentials(actor: Actor) -> Vec<Credential> {
    if matches!(actor, Actor::Admin | Actor::Operator) {
        vec![Credential::Session, Credential::Token]
    } else {
        vec![Credential::Session]
    }
}

/// The check point that passes only for a current operator assignment.
/// `operator_access::protect_account` alone does not check the actor's own
/// assignment, so it adds nothing.
const OPERATOR_CHECK: &str = "operator_access::require";

/// Check points that pass on the actor's authority in one named space.
/// `request_policy::require_any_space_writer` passes on a role in any space,
/// so removing one space's permission leaves it passing; it is not listed.
const SPACE_CHECKS: [&str; 8] = [
    "request_policy::require_space_write",
    "request_policy::require_space_admin",
    "request_policy::require_visible_space",
    "access::user_space_role",
    "access::can_customize_space",
    "access::can_read_space",
    "access::require_space_read",
    "access::discoverable_post_keys_in_space",
];

/// Every revocation kind that applies to `actor` presenting `credential` on
/// a route at `level`: the credential kinds always, the authority kinds the
/// level requires, and the authority kinds implied by the check points the
/// control run passed (`hits`).
pub(super) fn revocations(
    level: AuthLevel,
    actor: Actor,
    credential: Credential,
    hits: &[&str],
) -> Vec<Revocation> {
    let space_kind = if actor.is_site_admin() {
        Revocation::RoleChange
    } else {
        Revocation::SpacePermissionRemoval
    };
    let mut kinds = vec![Revocation::PasswordChange];
    kinds.push(match credential {
        Credential::Session => Revocation::Logout,
        Credential::Token => Revocation::TokenDelete,
    });
    kinds.push(Revocation::AccountDelete);
    match level {
        AuthLevel::Admin => kinds.push(Revocation::RoleChange),
        AuthLevel::Operator => {
            kinds.push(Revocation::RoleChange);
            kinds.push(Revocation::OperatorRemoval);
        }
        AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite => kinds.push(space_kind),
        AuthLevel::Public
        | AuthLevel::Auth
        | AuthLevel::SpaceRead
        | AuthLevel::HandlerGated(_) => {}
    }
    if hits.contains(&OPERATOR_CHECK) {
        kinds.push(Revocation::OperatorRemoval);
    }
    if hits.iter().any(|hit| SPACE_CHECKS.contains(hit)) {
        kinds.push(space_kind);
    }
    let mut unique = Vec::with_capacity(kinds.len());
    for kind in kinds {
        if !unique.contains(&kind) {
            unique.push(kind);
        }
    }
    unique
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
    Blocked,
    Other,
}

impl Outcome {
    fn name(&self) -> &'static str {
        match self {
            Outcome::Refused => "REFUSED",
            Outcome::Landed => "LANDED",
            Outcome::Blocked => "BLOCKED",
            Outcome::Other => "OTHER",
        }
    }

    fn passed(&self) -> bool {
        matches!(self, Outcome::Refused | Outcome::Blocked)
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

fn build_request(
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
    kind: Revocation,
    uri: &str,
) -> Result<String, String> {
    let actor = world.account(fixture.actor).clone();
    let revoker = world.account(Actor::Revoker).clone();
    let request = match kind {
        Revocation::PasswordChange => json_request(
            "PUT",
            "/auth/password",
            &actor.session,
            Some(serde_json::json!({"current": PASSWORD, "new": NEW_PASSWORD})),
        ),
        Revocation::Logout => json_request("POST", "/auth/logout", &actor.session, None),
        Revocation::TokenDelete => json_request(
            "DELETE",
            &format!("/auth/tokens/{}", actor.token_id),
            &actor.session,
            None,
        ),
        Revocation::AccountDelete => json_request(
            "DELETE",
            &format!("/admin/users/{}", actor.id),
            &revoker.session,
            None,
        ),
        Revocation::RoleChange => json_request(
            "PATCH",
            &format!("/admin/users/{}/role", actor.id),
            &revoker.session,
            Some(serde_json::json!({"role": "user"})),
        ),
        Revocation::OperatorRemoval => {
            let removed = sakka_db::operators::revoke(&world.state.pool, actor.id)
                .await
                .map_err(|error| error.to_string())?;
            return if removed {
                Ok("sakka_db::operators::revoke".to_owned())
            } else {
                Err("operator assignment was not present".to_owned())
            };
        }
        Revocation::SpacePermissionRemoval => {
            let space = path_param(fixture.route, uri, "space")
                .or_else(|| fixture.space.map(str::to_owned))
                .ok_or_else(|| "route has no {space} parameter and the fixture names no space".to_owned())?;
            json_request(
                "DELETE",
                &format!("/admin/spaces/{space}/permissions/{}", actor.id),
                &revoker.session,
                None,
            )
        }
    };
    let description = format!("{} {}", request.method(), request.uri());
    let (status, body) = send(world, request).await;
    if status.is_success() {
        Ok(description)
    } else {
        Err(format!("{description}: {status} {body}"))
    }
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
    /// Method, URI and body of the request.
    request: String,
    line: Line,
    broken: Option<String>,
}

async fn setup_world(fixture: &Fixture) -> World {
    let mut world = World::build().await;
    if let Some(layer) = fixture.router {
        world.app = layer(world.app);
    }
    if let Some(setup) = fixture.setup {
        setup(&world).await;
    }
    world
}

async fn control(fixture: &Fixture, credential: Credential) -> Control {
    let world = setup_world(fixture).await;
    let built = (fixture.request)(&world);
    let description = describe_request(fixture, &built);
    let request = build_request(fixture, &world, credential, built);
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
            credential: credential.name(),
            kind: "control",
            k: format!("K={}", labels.len()),
            label: labels.join(" > "),
            window: "-",
            outcome: if broken.is_some() { "BROKEN" } else { "OK" }.to_owned(),
            status: status.as_u16().to_string(),
            changes: changes.to_string(),
        },
        labels,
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
enum RevocationWait {
    Finished(Result<String, String>),
    /// Waiting for the exclusive gate the held request owns shared.
    GateBlocked,
    /// Waiting for the exclusive gate the held request owns exclusively.
    GateHeldExclusive,
    /// Still running after `REVOCATION_WAIT` with the gate counters at this.
    Stuck(GateCounts),
}

async fn wait_for_revocation<F>(world: &World, mut revocation: Pin<&mut F>) -> RevocationWait
where
    F: Future<Output = Result<String, String>>,
{
    let deadline = tokio::time::Instant::now() + REVOCATION_WAIT;
    loop {
        tokio::select! {
            biased;
            result = &mut revocation => return RevocationWait::Finished(result),
            () = tokio::time::sleep(GATE_POLL) => {
                let counts = gate_observe::counts(&world.state.project_dir);
                if counts == GATE_BLOCKED {
                    return RevocationWait::GateBlocked;
                }
                if counts == GATE_HELD_EXCLUSIVE {
                    return RevocationWait::GateHeldExclusive;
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
    credential: Credential,
    kind: Revocation,
    k: usize,
    labels: &'a [&'static str],
}

async fn attack(attack: Attack<'_>) -> (Line, Outcome) {
    let Attack {
        fixture,
        credential,
        kind,
        k,
        labels,
    } = attack;
    let world = setup_world(fixture).await;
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
    let revoked = match wait_for_revocation(&world, revocation.as_mut()).await {
        RevocationWait::Finished(result) => result,
        wait @ (RevocationWait::GateBlocked
        | RevocationWait::GateHeldExclusive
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
                    line.changes = format!(
                        "revocation timed out waiting for the project gate: {error}"
                    );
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
                        "revocation timed out waiting for the project gate the held request                          owns exclusively: {error}"
                    );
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
    } else if refusal(status) {
        Outcome::Refused
    } else {
        Outcome::Other
    };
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
    for credential in credentials(fixture.actor) {
        let control = control(fixture, credential).await;
        if table.is_empty() {
            table = format!(
                "{route} ({level:?}) as {}: {}
",
                fixture.actor.username(),
                control.request
            );
        }
        lines.push(control.line);
        if let Some(reason) = control.broken {
            failed.push(format!("{} control: {reason}", credential.name()));
            continue;
        }
        for kind in revocations(level, fixture.actor, credential, &control.labels) {
            for k in 0..control.labels.len() {
                let (line, outcome) = attack(Attack {
                    fixture,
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
    table.push_str(&render(&route, &lines));
    println!("{table}");
    assert!(
        failed.is_empty(),
        "{route} ({level:?}) has failing runs: {failed:?}\n{table}"
    );
}

/// Prove that `fixture` makes no lasting write: a 2xx control run whose
/// snapshot does not change, for every credential.
pub(super) async fn check_no_write(fixture: &Fixture) {
    let route = format!("{} {}", fixture.method, fixture.route);
    for credential in credentials(fixture.actor) {
        let world = setup_world(fixture).await;
        let request = build_request(fixture, &world, credential, (fixture.request)(&world));
        let before = Snapshot::take(&world.state).await;
        let (status, body) = send(&world, request).await;
        let after = Snapshot::take(&world.state).await;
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
fn revocation_kinds_follow_the_credential_and_the_route_level() {
    use Revocation::*;
    assert_eq!(
        revocations(AuthLevel::Admin, Actor::Admin, Credential::Session, &[]),
        [PasswordChange, Logout, AccountDelete, RoleChange]
    );
    assert_eq!(
        revocations(AuthLevel::Operator, Actor::Operator, Credential::Token, &[]),
        [
            PasswordChange,
            TokenDelete,
            AccountDelete,
            RoleChange,
            OperatorRemoval
        ]
    );
    assert_eq!(
        revocations(AuthLevel::SpaceAdmin, Actor::SpaceAdmin, Credential::Session, &[]),
        [PasswordChange, Logout, AccountDelete, SpacePermissionRemoval]
    );
    assert_eq!(
        credentials(Actor::Operator),
        [Credential::Session, Credential::Token]
    );
    assert_eq!(credentials(Actor::Writer), [Credential::Session]);
}

#[test]
fn revocation_kinds_follow_the_check_points_the_control_run_hit() {
    use Revocation::*;
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Operator,
            Credential::Session,
            &["after-gate", "operator_access::require"],
        ),
        [PasswordChange, Logout, AccountDelete, RoleChange, OperatorRemoval]
    );
    // Passing `protect_account` for a target that is not an operator does
    // not check the actor's own assignment.
    assert_eq!(
        revocations(
            AuthLevel::Admin,
            Actor::Admin,
            Credential::Session,
            &["operator_access::protect_account"],
        ),
        [PasswordChange, Logout, AccountDelete, RoleChange]
    );
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Writer,
            Credential::Session,
            &["request_policy::require_space_write"],
        ),
        [PasswordChange, Logout, AccountDelete, SpacePermissionRemoval]
    );
    assert_eq!(
        revocations(
            AuthLevel::HandlerGated("space write"),
            Actor::Writer,
            Credential::Session,
            &["access::can_read_space"],
        ),
        [PasswordChange, Logout, AccountDelete, SpacePermissionRemoval]
    );
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Admin,
            Credential::Token,
            &["request_policy::require_space_admin"],
        ),
        [PasswordChange, TokenDelete, AccountDelete, RoleChange]
    );
    // A writer in several spaces keeps passing after losing one of them.
    assert_eq!(
        revocations(
            AuthLevel::Auth,
            Actor::Writer,
            Credential::Session,
            &["request_policy::require_any_space_writer"],
        ),
        [PasswordChange, Logout, AccountDelete]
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
