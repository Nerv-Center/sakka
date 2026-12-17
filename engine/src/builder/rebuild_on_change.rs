//! A guard that requests a site build for a write once its commit may have
//! landed.
//!
//! A handler that requests the build after awaiting its commit loses the
//! request when the handler future is dropped in between (a route timeout or
//! a client disconnect), and the change stays unbuilt until some other write
//! requests a build. Arm the guard with [`RebuildOnChange::changed`] either
//! just before a commit that is the write's last await, or after the commit
//! inside [`crate::api::mutation::run_owned`], and drop it where the build
//! used to be requested: a dropped handler then requests the build from
//! `Drop`. Armed before the write's other awaits, it would request a build
//! for a write that was dropped or refused before its commit. A build after
//! a commit that failed is harmless, and a build that reads the database
//! before the commit lands sees the revision move and builds again. A write
//! armed only after its commit uses [`build_if_changed_since`] when it fails.

use crate::builder::BuildQueue;
use std::sync::Arc;

/// Requests one build when dropped after [`changed`](Self::changed). Keep it
/// through all follow-up writes so the build sees their committed state.
pub(crate) struct RebuildOnChange {
    queue: Arc<BuildQueue>,
    changed: bool,
}

impl RebuildOnChange {
    pub(crate) fn new(queue: &Arc<BuildQueue>) -> Self {
        Self {
            queue: queue.clone(),
            changed: false,
        }
    }

    /// Call just before a commit that changes built output, with no other
    /// await of the write left, or once that commit has landed.
    pub(crate) fn changed(&mut self) {
        self.changed = true;
    }

    /// Request the build now and return the operation to report; the guard
    /// requests nothing more when dropped.
    pub(crate) fn request_tracked(mut self) -> Option<crate::builder::BuildOperation> {
        self.changed = false;
        self.queue.build_background_tracked()
    }
}

/// The public change counters a write starts from, read before it opens its
/// transaction; `None` when they cannot be read. See
/// [`build_if_changed_since`].
pub(crate) async fn change_counters(pool: &sakka_db::Pool) -> Option<(i64, i64)> {
    sakka_db::build_revision::change_counters(pool).await.ok()
}

/// Request a build after a write that changes public output failed, if the
/// public change counters moved since `before`. A commit whose reply was
/// lost (the database connection dropped during COMMIT) may have landed,
/// and only a build opens the publication gate or runs a queued
/// publication. A write that rolled back moved nothing, so it builds
/// nothing, whatever state the site was in. Counters that cannot be read
/// count as moved.
pub(crate) async fn build_if_changed_since(
    queue: &Arc<BuildQueue>,
    pool: &sakka_db::Pool,
    before: Option<(i64, i64)>,
) {
    if before.is_none() || change_counters(pool).await != before {
        queue.build_background();
    }
}

impl Drop for RebuildOnChange {
    fn drop(&mut self) {
        if self.changed {
            self.queue.build_background_from_drop();
        }
    }
}

#[cfg(test)]
mod tests;
