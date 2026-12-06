//! How a revocation sent while a request is held ends: finished, waiting
//! for the project gate the held request owns, waiting on a lock of the held
//! request's write transaction (PostgreSQL), or none of these by a deadline.
//!
//! The deadline comes from the held request's route timeout, which runs from
//! when the request was sent. After that timeout the request answers 504 and
//! rolls back, so a revocation that finishes later shows nothing about what
//! it waited for. A revocation still running at the deadline is reported
//! with what the gate counters, the pool and, on PostgreSQL, the world's
//! backends showed at that moment.

use crate::api::web_config::ROUTE_TIMEOUT;
use crate::mutation_store::gate_observe::{self, GateCounts};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::time::Instant;

/// Time kept back from the held request's route timeout to release the
/// request and read its answer after a wait nothing explains.
const RELEASE_MARGIN: Duration = Duration::from_secs(5);
/// How often the gate counters are read while a revocation runs.
const GATE_POLL: Duration = Duration::from_millis(10);

/// When to stop waiting for a revocation that neither the gate counters nor
/// the lock watch explain, for a held request sent at `sent`.
pub(super) fn revocation_deadline(sent: Instant) -> Instant {
    sent + ROUTE_TIMEOUT - RELEASE_MARGIN
}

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

/// How a revocation sent while the request is held ended.
#[derive(Debug)]
pub(super) enum RevocationWait {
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
    /// Still running at the deadline.
    Stuck(StillRunning),
}

/// What a revocation still running at the deadline showed.
#[derive(Debug)]
pub(super) struct StillRunning {
    /// Since the wait began.
    pub(super) waited: Duration,
    pub(super) counts: GateCounts,
    pub(super) pool_connections: u32,
    pub(super) pool_idle: usize,
    /// PostgreSQL only: every backend of the world's pool.
    pub(super) backends: Vec<String>,
}

impl std::fmt::Display for StillRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "after {:.1} s: project gate shared holders {}, exclusive holders {}, \
             exclusive waiters {}; pool connections {}, idle {}",
            self.waited.as_secs_f64(),
            self.counts.shared_held,
            self.counts.exclusive_held,
            self.counts.exclusive_waiting,
            self.pool_connections,
            self.pool_idle,
        )?;
        if !self.backends.is_empty() {
            write!(f, "; backends: {}", self.backends.join("; "))?;
        }
        Ok(())
    }
}

/// Wait for `revocation` while the request is held. `held` is the PostgreSQL
/// backend of the request's write transaction when the request is held
/// inside it. `deadline` bounds a wait that neither the gate counters nor the
/// lock watch explain.
pub(super) async fn wait_for_revocation<F>(
    project_dir: &std::path::Path,
    pool: &sakka_db::Pool,
    mut revocation: Pin<&mut F>,
    held: Option<i32>,
    deadline: Instant,
) -> RevocationWait
where
    F: Future<Output = Result<String, String>>,
{
    let started = Instant::now();
    #[cfg(feature = "postgres")]
    let mut lock_watch = if let Some(held) = held {
        Some(crate::api::write_after_revocation::lock_watch::LockWatch::open(pool, held).await)
    } else {
        None
    };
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
                if Instant::now() >= deadline {
                    return RevocationWait::Stuck(
                        still_running(pool, held, counts, started.elapsed()).await,
                    );
                }
            }
        }
    }
}

async fn still_running(
    pool: &sakka_db::Pool,
    held: Option<i32>,
    counts: GateCounts,
    waited: Duration,
) -> StillRunning {
    #[cfg(feature = "postgres")]
    let backends = crate::api::write_after_revocation::lock_watch::world_backends(pool, held).await;
    #[cfg(not(feature = "postgres"))]
    let backends = {
        let _ = held;
        Vec::new()
    };
    StillRunning {
        waited,
        counts,
        pool_connections: pool.size(),
        pool_idle: pool.num_idle(),
        backends,
    }
}

#[cfg(feature = "postgres")]
mod lock_wait_tests;
