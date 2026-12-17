//! A guard that requests a site build for a write once its commit is sent.
//!
//! A handler that requests the build after awaiting its commit loses the
//! request when the handler future is dropped in between (a route timeout or
//! a client disconnect), and the change stays unbuilt until some other write
//! requests a build. Arm the guard with [`RebuildOnChange::changed`] before
//! the commit is sent and drop it where the build used to be requested: a
//! dropped handler then requests the build from `Drop`. A build after a commit
//! that failed is harmless, and a build that reads the database before the
//! commit lands sees the revision move and builds again.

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

    /// Call before a commit that changes built output is sent.
    pub(crate) fn changed(&mut self) {
        self.changed = true;
    }

    /// The commit finished and left nothing to build.
    pub(crate) fn unchanged(&mut self) {
        self.changed = false;
    }

    /// Request the build now and return the operation to report; the guard
    /// requests nothing more when dropped.
    pub(crate) fn request_tracked(mut self) -> Option<crate::builder::BuildOperation> {
        self.changed = false;
        self.queue.build_background_tracked()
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
