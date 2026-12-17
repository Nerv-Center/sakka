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
//! armed only after its commit uses [`build_after_failed_write`] when it fails.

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

/// Request a build after a write that changes public output failed, if one is
/// owed: the publication gate is closed or a publication is queued. A write
/// that rolled back left both as they were, but a commit whose reply was lost
/// (the database connection dropped during COMMIT) may have landed, and only
/// a build opens the gate or runs the publication. A state that cannot be
/// read counts as owing a build.
pub(crate) async fn build_after_failed_write(queue: &Arc<BuildQueue>, pool: &sakka_db::Pool) {
    let ready = sakka_db::build_revision::public_pages_ready(pool).await;
    let queued = sakka_db::publications::next_queued_id(pool).await;
    if !matches!((ready, queued), (Ok(true), Ok(None))) {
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
