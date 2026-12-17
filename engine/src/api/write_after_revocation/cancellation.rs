//! Write requests that are cancelled part-way, through the real router and
//! database.
//!
//! A route timeout, a client disconnect or a stream reset drops the handler
//! future at its next `Pending`. [`DropAfterPending`] does the same at a
//! chosen `Pending`; [`CountPending`] counts them for a run that is not
//! dropped.
//!
//! Two modes run over every fixture in `fixtures::all`, with the actor's
//! session, in the seeded world:
//!
//! - Dropped at a check point, then revoked. The request is paused at check
//!   point hit k (counted from 0) of its control run, its task is aborted, and the actor is
//!   revoked through each kind `harness::check` uses in the seeded world.
//!   Work the request started that is still paused (in an owner task) is
//!   then released and the world settled. WORKED when anything changed
//!   after the revocation finished; UNWAITED when nothing changed but the
//!   revocation finished while work the dropped request started was still
//!   paused in an owner task, so only a later check kept it from writing;
//!   BLOCKED when the revocation waited for the project gate or the write
//!   transaction the paused work holds; CLEAN when nothing changed and the
//!   paused code was gone with the request; OTHER when the request never
//!   reached the check point or the revocation failed. A revocation that
//!   waited is classified as `harness::attack` classifies it, with no
//!   request status. WORKED, UNWAITED and OTHER fail.
//! - Dropped at every `Pending`, then settled. The settled state must be the
//!   state before the request (CLEAN) or the state its control run reached
//!   (WHOLE, or COMPLETED when the request answered first). A different
//!   state is PARTIAL; a recovery journal left under
//!   `.sakka-mutations/operations/` is JOURNAL; a world still changing at the
//!   settle limit is UNSETTLED. Each PARTIAL, JOURNAL and UNSETTLED run is run
//!   again with a longer quiet wait, and fails only when it repeats.
//!
//! Drop points count polls, not named awaits, so one drop point can land on
//! a slightly different await from one run to the next.

use super::check_points;
use super::fixtures::{self, Fixture};
use super::harness::revocation_wait::{
    RevocationWait, Waited, classify_wait, revocation_deadline, wait_for_revocation,
};
use super::harness::{
    Control, IN_TRANSACTION_CHECKS, Line, PreparedWorlds, REVOKES_OWN_CREDENTIALS, RunWorld,
    build_request, control, read_response, render, route_level, run_world,
};
use super::revocation::{Preparation, Revocation, revocations, revoke};
use super::settle::{QUIET, Settled, settle};
use super::snapshot::Snapshot;
use super::world::{Credential, World};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use sakka_db::test_support::HANG_LIMIT;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tower::ServiceExt;

/// Most drop points one fixture is run at.
pub(super) const MAX_DROP_POINTS: usize = 64;
/// Longest wait for a paused request to reach its check point.
const REACH_CHECK_POINT: Duration = Duration::from_secs(10);
/// Where the mutation store keeps the journal of an unfinished operation,
/// relative to the project directory.
pub(super) fn journal_dir() -> String {
    format!("{}/operations/", crate::project_lock::STORE)
}

/// How a future run under [`DropAfterPending`] ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ended<T> {
    Completed(T),
    /// Dropped right after its n-th `Pending`.
    Dropped,
}

/// Polls `inner`; drops it right after its `after`-th `Pending`.
pub(super) struct DropAfterPending<F> {
    inner: Option<Pin<Box<F>>>,
    after: usize,
    pending: usize,
}

impl<F> DropAfterPending<F> {
    pub(super) fn new(inner: F, after: usize) -> Self {
        assert!(after >= 1, "a drop point counts from 1");
        Self {
            inner: Some(Box::pin(inner)),
            after,
            pending: 0,
        }
    }
}

impl<F: Future> Future for DropAfterPending<F> {
    type Output = Ended<F::Output>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let inner = this.inner.as_mut().expect("polled after it ended");
        match inner.as_mut().poll(cx) {
            Poll::Ready(output) => {
                this.inner = None;
                Poll::Ready(Ended::Completed(output))
            }
            Poll::Pending => {
                this.pending += 1;
                if this.pending >= this.after {
                    this.inner = None;
                    Poll::Ready(Ended::Dropped)
                } else {
                    Poll::Pending
                }
            }
        }
    }
}

/// Polls `inner` to the end; its output and how many times it was `Pending`.
pub(super) struct CountPending<F> {
    inner: Pin<Box<F>>,
    pending: usize,
}

impl<F> CountPending<F> {
    pub(super) fn new(inner: F) -> Self {
        Self {
            inner: Box::pin(inner),
            pending: 0,
        }
    }
}

impl<F: Future> Future for CountPending<F> {
    type Output = (F::Output, usize);

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        match this.inner.as_mut().poll(cx) {
            Poll::Ready(output) => Poll::Ready((output, this.pending)),
            Poll::Pending => {
                this.pending += 1;
                Poll::Pending
            }
        }
    }
}

/// The request sent through `world`'s router and its answer read, as one
/// future a drop can cut anywhere.
fn request_future(
    world: &World,
    request: Request<Body>,
) -> impl Future<Output = (StatusCode, String)> + Send + 'static {
    let app = world.app.clone();
    async move { read_response(app.oneshot(request).await.expect("router")).await }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RevokedVerdict {
    Worked,
    Unwaited,
    Blocked,
    Clean,
    Other,
}

impl RevokedVerdict {
    fn name(self) -> &'static str {
        match self {
            RevokedVerdict::Worked => "WORKED",
            RevokedVerdict::Unwaited => "UNWAITED",
            RevokedVerdict::Blocked => "BLOCKED",
            RevokedVerdict::Clean => "CLEAN",
            RevokedVerdict::Other => "OTHER",
        }
    }

    fn failed(self) -> bool {
        matches!(
            self,
            RevokedVerdict::Worked | RevokedVerdict::Unwaited | RevokedVerdict::Other
        )
    }
}

/// One run of the drop-then-revoke mode: pause at check point hit `k`
/// (counted from 0), abort the request, revoke through `kind`, release the
/// pause and settle.
async fn drop_then_revoke(
    fixture: &Fixture,
    prepared: &PreparedWorlds<'_>,
    run: RunWorld,
    kind: Revocation,
    k: usize,
    labels: &[&'static str],
) -> (Line, RevokedVerdict) {
    let world = run_world(fixture, &prepared.worlds, run).await;
    let built = (fixture.request)(&world);
    let uri = built.uri.clone();
    let mut line = Line {
        credential: Credential::Session.name(),
        kind: kind.name(),
        k: format!("k={k}"),
        label: labels.get(k).copied().unwrap_or("-").to_owned(),
        window: "pause-drop",
        outcome: String::new(),
        status: "-".into(),
        changes: "-".into(),
    };
    let finish = |mut line: Line, verdict: RevokedVerdict| {
        line.outcome = verdict.name().into();
        (line, verdict)
    };
    let (armed, pause) = check_points::pause_at(fixture.actor.username(), k);
    let request = build_request(fixture, &world, Credential::Session, built);
    let sent = tokio::time::Instant::now();
    let mut held = tokio::spawn({
        let app = world.app.clone();
        async move { app.oneshot(request).await.expect("router") }
    });
    let check_points::Pause { started, resume } = pause;
    let reached = tokio::select! {
        reached = tokio::time::timeout(REACH_CHECK_POINT, started) => {
            reached.ok().and_then(Result::ok).map(|(_, label)| label)
        }
        response = &mut held => {
            line.changes = match response {
                Ok(response) => {
                    let (status, body) = read_response(response).await;
                    line.status = status.as_u16().to_string();
                    format!("finished before check point {k}: {body}")
                }
                Err(error) => format!("request task failed: {error}"),
            };
            return finish(line, RevokedVerdict::Other);
        }
    };
    let Some(label) = reached else {
        held.abort();
        let _ = resume.send(());
        line.changes = "request did not reach its check point".into();
        return finish(line, RevokedVerdict::Other);
    };
    line.label = label.to_owned();

    // Drop the request where it is paused, as a timeout or a disconnect
    // drops it. Paused work in an owner task stays paused.
    held.abort();
    match held.await {
        Err(error) if error.is_cancelled() => line.status = "dropped".into(),
        Ok(response) => {
            let _ = resume.send(());
            let (status, body) = read_response(response).await;
            line.status = status.as_u16().to_string();
            line.changes = format!("finished before it was dropped: {body}");
            return finish(line, RevokedVerdict::Other);
        }
        Err(error) => {
            let _ = resume.send(());
            line.changes = format!("request task failed: {error}");
            return finish(line, RevokedVerdict::Other);
        }
    }

    let revocation = revoke(&world, fixture, kind, &uri);
    tokio::pin!(revocation);
    let held_backend = IN_TRANSACTION_CHECKS
        .contains(&line.label.as_str())
        .then(|| armed.held_backend())
        .flatten();
    let wait = wait_for_revocation(
        &world.state.project_dir,
        &world.state.pool,
        revocation.as_mut(),
        held_backend,
        revocation_deadline(sent),
    )
    .await;
    match wait {
        RevocationWait::Finished(Ok(_)) => {}
        RevocationWait::Finished(Err(error)) => {
            let _ = resume.send(());
            line.changes = format!("revocation failed: {error}");
            return finish(line, RevokedVerdict::Other);
        }
        wait => {
            let _ = resume.send(());
            let after = tokio::time::timeout(HANG_LIMIT, revocation)
                .await
                .expect("revocation after release");
            let revokes_own =
                REVOKES_OWN_CREDENTIALS.contains(&(fixture.method.as_str(), fixture.route));
            return match classify_wait(wait, after, None, revokes_own) {
                Waited::Blocked(changes) => {
                    line.changes = changes;
                    finish(line, RevokedVerdict::Blocked)
                }
                Waited::Other(changes) => {
                    line.changes = changes;
                    finish(line, RevokedVerdict::Other)
                }
            };
        }
    }

    // The pause is still open when the paused code ran in an owner task the
    // dropped request started: that work outlived the request, and the
    // revocation finished without waiting for it.
    let outlived = !resume.is_closed();
    let s1 = Snapshot::take(&world).await;
    // Fails when the pause was in the dropped request future itself.
    let _ = resume.send(());
    let settled = settle(&world, QUIET).await;
    drop(armed);
    match settled {
        Settled::Unsettled(changes) => {
            line.changes = format!("did not settle: {changes}");
            finish(line, RevokedVerdict::Other)
        }
        Settled::Stable(s2) => {
            let changes = s1.diff(&s2);
            line.changes = changes.to_string();
            if !changes.is_empty() {
                finish(line, RevokedVerdict::Worked)
            } else if outlived {
                line.changes = "work the dropped request started was still paused".into();
                finish(line, RevokedVerdict::Unwaited)
            } else {
                finish(line, RevokedVerdict::Clean)
            }
        }
    }
}

/// The control run and every drop-then-revoke run of `fixture`; the lines
/// and the failed runs.
async fn check_points_dropped(fixture: &Fixture) -> (Vec<Line>, Vec<String>) {
    let route = format!("{} {}", fixture.method, fixture.route);
    let level = route_level(&fixture.method, fixture.route);
    let mut prepared = PreparedWorlds::new(fixture);
    let run = prepared.get(Preparation::Seeded).await;
    let Control {
        labels,
        target_space,
        line,
        broken,
        ..
    } = control(
        fixture,
        Credential::Session,
        Preparation::Seeded,
        &prepared.worlds,
        run,
    )
    .await;
    let mut lines = vec![line];
    let mut failed = Vec::new();
    if let Some(reason) = broken {
        failed.push(format!("{route} control: {reason}"));
    } else {
        let kinds: Vec<Revocation> = revocations(
            level,
            fixture.actor,
            Credential::Session,
            &labels,
            target_space,
            fixture.second_space.is_some(),
        )
        .into_iter()
        .filter(|kind| kind.preparation() == Preparation::Seeded)
        .collect();
        for kind in kinds {
            for k in 0..labels.len() {
                let (line, verdict) =
                    drop_then_revoke(fixture, &prepared, run, kind, k, &labels).await;
                if verdict.failed() {
                    failed.push(format!("{route} {} k={k}: {}", kind.name(), verdict.name()));
                }
                lines.push(line);
            }
        }
    }
    prepared.worlds.release().await;
    (lines, failed)
}

async fn check_points_shard(shard: usize) {
    let mut table = String::new();
    let mut failed = Vec::new();
    for fixture in fixtures::all().iter().skip(shard).step_by(super::SHARDS) {
        let route = format!("{} {}", fixture.method, fixture.route);
        let (lines, fixture_failed) = check_points_dropped(fixture).await;
        table.push_str(&render(&route, &lines));
        failed.extend(fixture_failed);
    }
    println!("{table}");
    assert!(
        failed.is_empty(),
        "dropped requests changed something after the revocation:\n{}\n\n{table}",
        failed.join("\n")
    );
}

mod part_way;

shards! {
    check_points_shard;
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_0 => 0,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_1 => 1,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_2 => 2,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_3 => 3,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_4 => 4,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_5 => 5,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_6 => 6,
    a_request_dropped_at_a_check_point_writes_nothing_after_revocation_7 => 7,
}

/// A future that counts the yields it completes and returns `"done"`
/// after `yields` of them, each one `Pending`.
async fn yielding(
    yields: usize,
    completed: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> &'static str {
    for _ in 0..yields {
        tokio::task::yield_now().await;
        completed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    "done"
}

#[tokio::test]
async fn a_future_is_dropped_right_after_its_nth_pending() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    struct Flag(Arc<AtomicBool>);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    // Exactly two `Pending`s then `Ready`: dropping one `Pending` late
    // would let it complete.
    let completed = Arc::new(AtomicUsize::new(0));
    let ended = DropAfterPending::new(yielding(2, completed.clone()), 2).await;
    assert_eq!(ended, Ended::Dropped);
    assert_eq!(
        completed.load(Ordering::SeqCst),
        1,
        "polled again after its second Pending"
    );

    // The inner future is dropped when the wrapper ends, not when the
    // wrapper itself is dropped.
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = Flag(dropped.clone());
    let mut wrapper = DropAfterPending::new(
        async move {
            let _flag = flag;
            for _ in 0..3 {
                tokio::task::yield_now().await;
            }
        },
        1,
    );
    assert_eq!((&mut wrapper).await, Ended::Dropped);
    assert!(dropped.load(Ordering::SeqCst));
    drop(wrapper);

    let completed = Arc::new(AtomicUsize::new(0));
    let ended = DropAfterPending::new(yielding(2, completed.clone()), 3).await;
    assert_eq!(ended, Ended::Completed("done"));
    assert_eq!(completed.load(Ordering::SeqCst), 2);

    let (output, pending) = CountPending::new(yielding(3, Arc::new(AtomicUsize::new(0)))).await;
    assert_eq!((output, pending), ("done", 3));
}
