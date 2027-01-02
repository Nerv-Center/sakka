//! Test-only counters of who holds or waits for each project gate.
//!
//! The write-after-revocation harness reads them to tell a revocation that
//! waits for the exclusive gate while a held request owns it shared from a
//! revocation that waits on anything else. Counts are keyed by the
//! canonical project directory, the same key the gate queues use.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

/// Holders and waiters of one project's gate at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GateCounts {
    /// Owners of the shared side.
    pub(crate) shared_held: usize,
    /// Owners of the exclusive side.
    pub(crate) exclusive_held: usize,
    /// Callers waiting to own the exclusive side.
    pub(crate) exclusive_waiting: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct ObservedGate {
    counts: GateCounts,
    shared_waiting: usize,
}

static COUNTS: LazyLock<Mutex<HashMap<PathBuf, ObservedGate>>> = LazyLock::new(Mutex::default);

#[derive(Clone, Copy)]
enum Side {
    SharedHeld,
    SharedWaiting,
    ExclusiveHeld,
    ExclusiveWaiting,
}

/// One counted holder or waiter; dropping it uncounts it.
pub(super) struct Counted {
    project: PathBuf,
    side: Side,
}

fn update(project: &Path, side: Side, change: impl FnOnce(&mut usize)) {
    let mut counts = COUNTS.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = counts.entry(project.to_owned()).or_default();
    change(match side {
        Side::SharedHeld => &mut entry.counts.shared_held,
        Side::SharedWaiting => &mut entry.shared_waiting,
        Side::ExclusiveHeld => &mut entry.counts.exclusive_held,
        Side::ExclusiveWaiting => &mut entry.counts.exclusive_waiting,
    });
    if *entry == ObservedGate::default() {
        counts.remove(project);
    }
}

impl Counted {
    fn new(project: &Path, side: Side) -> Self {
        update(project, side, |count| *count += 1);
        Self {
            project: project.to_owned(),
            side,
        }
    }

    /// Count an owner of the shared side of the canonical `project`.
    pub(super) fn shared_held(project: &Path) -> Self {
        Self::new(project, Side::SharedHeld)
    }

    /// Count a caller joining the local shared queue of the canonical `project`.
    pub(super) fn shared_waiting(project: &Path) -> Self {
        Self::new(project, Side::SharedWaiting)
    }

    /// Count an owner of the exclusive side of the canonical `project`.
    pub(super) fn exclusive_held(project: &Path) -> Self {
        Self::new(project, Side::ExclusiveHeld)
    }

    /// Count a caller waiting for the exclusive side of the canonical `project`.
    pub(super) fn exclusive_waiting(project: &Path) -> Self {
        Self::new(project, Side::ExclusiveWaiting)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        update(&self.project, self.side, |count| *count -= 1);
    }
}

/// Current counts for the project at `path`. A path that cannot be
/// canonicalized has no gate and reports zero.
pub(crate) fn counts(path: &Path) -> GateCounts {
    observed(path).counts
}

/// Current waiters in the project's local shared queue.
pub(crate) fn shared_waiting(path: &Path) -> usize {
    observed(path).shared_waiting
}

fn observed(path: &Path) -> ObservedGate {
    let Ok(project) = path.canonicalize() else {
        return ObservedGate::default();
    };
    COUNTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&project)
        .copied()
        .unwrap_or_default()
}
