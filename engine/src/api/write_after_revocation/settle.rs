//! Wait until a world stops changing after a request ended.
//!
//! A request that was dropped, or that finished, can leave work running: an
//! owner task holding the project gate, a site build, media follow-up work
//! holding a conversion permit and a pending `media_uploads` claim, or a
//! detached task that holds none of these (page publish tasks, trash file
//! removal, media claim cleanup). The first ones are waited for directly. The
//! rest show only as changes, so a world counts as settled once
//! `STABLE_RUN` snapshots in a row are the same, each taken after nothing
//! was running and `quiet` had passed, and nothing was running after it
//! either. A snapshot after which something was running again starts the
//! run anew.
//!
//! Settling waits for the gate without taking it: taking the exclusive
//! gate through the mutation store's recovery would also finish any
//! journal left under `.sakka-mutations/operations/`, which is a state the
//! cancellation checks report.

use super::snapshot::{Changes, Snapshot};
use super::world::World;
use crate::mutation_store::gate_observe::{self, GateCounts};
use std::time::Duration;
use tokio::time::Instant;

/// Longest time a world may take to settle.
pub(super) const SETTLE_LIMIT: Duration = Duration::from_secs(30);
/// Wait between nothing running and each snapshot.
pub(super) const QUIET: Duration = Duration::from_millis(150);
/// The longer wait a run is repeated with before its result is reported.
pub(super) const RECHECK_QUIET: Duration = Duration::from_secs(2);
/// Snapshots in a row that must be the same.
const STABLE_RUN: usize = 3;
/// How often the running work is checked while waiting for it.
const POLL: Duration = Duration::from_millis(10);
/// The media conversion permits a harness world's state starts with
/// (`serve::test_app_state_over`). Media follow-up work holds one until it
/// ends.
const CONVERSION_PERMITS: usize = 2;

/// How a world ended up after a request.
pub(super) enum Settled {
    /// `STABLE_RUN` snapshots in a row were the same; the last of them.
    Stable(Snapshot),
    /// Still changing at `SETTLE_LIMIT`: the changes between the last two
    /// snapshots, or what was still running.
    Unsettled(Changes),
}

/// Wait until `world` stops changing, waiting `quiet` before each snapshot,
/// with snapshots that leave out what a refused request may change
/// (`Snapshot::take`).
pub(super) async fn settle(world: &World, quiet: Duration) -> Settled {
    settle_with(world, quiet, false).await
}

/// [`settle`] with snapshots that leave out only the columns token
/// authentication sets (`Snapshot::admitted`).
pub(super) async fn settle_admitted(world: &World, quiet: Duration) -> Settled {
    settle_with(world, quiet, true).await
}

async fn settle_with(world: &World, quiet: Duration, admitted: bool) -> Settled {
    let deadline = Instant::now() + SETTLE_LIMIT;
    let mut previous: Option<Snapshot> = None;
    let mut last_changes: Option<Changes> = None;
    let mut same = 0;
    loop {
        if let Err(running) = wait_until_nothing_runs(world, deadline).await {
            return Settled::Unsettled(unsettled(last_changes, &running));
        }
        tokio::time::sleep(quiet).await;
        let snapshot = if admitted {
            Snapshot::admitted(world).await
        } else {
            Snapshot::take(world).await
        };
        if let Some(running) = running_work(world).await {
            // Work started while the snapshot was read: it may not have
            // written yet, so this snapshot proves nothing.
            previous = None;
            same = 0;
            if Instant::now() >= deadline {
                return Settled::Unsettled(unsettled(last_changes, &running));
            }
            continue;
        }
        match &previous {
            Some(before) => {
                let changes = before.diff(&snapshot);
                if changes.is_empty() {
                    same += 1;
                } else {
                    same = 1;
                }
                last_changes = Some(changes);
            }
            None => same = 1,
        }
        if same >= STABLE_RUN {
            return Settled::Stable(snapshot);
        }
        previous = Some(snapshot);
        if Instant::now() >= deadline {
            return Settled::Unsettled(unsettled(last_changes, "nothing running"));
        }
    }
}

/// What an unsettled world reports: the changes between the last two
/// snapshots, with a note saying when those were equal or there were not
/// two, and what was running.
fn unsettled(last_changes: Option<Changes>, running: &str) -> Changes {
    let note = match &last_changes {
        Some(changes) if changes.is_empty() => {
            format!("(still changing; the last two snapshots were equal; {running})")
        }
        Some(_) => format!("({running})"),
        None => format!("(still changing; fewer than two snapshots were taken; {running})"),
    };
    let mut changes = last_changes.unwrap_or_default();
    changes.files.push(note);
    changes
}

/// Wait until [`running_work`] finds nothing, or say what still ran at
/// `deadline`.
async fn wait_until_nothing_runs(world: &World, deadline: Instant) -> Result<(), String> {
    loop {
        let Some(running) = running_work(world).await else {
            return Ok(());
        };
        if Instant::now() >= deadline {
            return Err(format!("still running: {running}"));
        }
        tokio::time::sleep(POLL).await;
    }
}

/// What is running in `world` now, if anything: a site build, a holder of or
/// waiter for the project gate, media work holding a conversion permit, or
/// a pending `media_uploads` claim.
async fn running_work(world: &World) -> Option<String> {
    let state = &world.state;
    // `idle` answers at once when no build runs; a zero timeout polls it
    // once before it expires.
    if tokio::time::timeout(Duration::ZERO, state.build_queue.idle())
        .await
        .is_err()
    {
        return Some("a site build".to_owned());
    }
    let counts = gate_observe::counts(&state.project_dir);
    if counts != GateCounts::default() {
        return Some(format!(
            "project gate shared holders {}, exclusive holders {}, exclusive waiters {}",
            counts.shared_held, counts.exclusive_held, counts.exclusive_waiting
        ));
    }
    let free = state.conversion_semaphore.available_permits();
    if free < CONVERSION_PERMITS {
        return Some(format!(
            "{} media conversion permits held",
            CONVERSION_PERMITS - free
        ));
    }
    let pending: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM media_uploads WHERE pending = TRUE")
            .fetch_one(&state.pool)
            .await
            .expect("count pending media claims");
    (pending > 0).then(|| format!("{pending} pending media claims"))
}
