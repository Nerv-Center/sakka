//! How a revocation sent while a request is held ends: finished, waiting
//! for the project gate the held request owns, waiting on a lock of the held
//! request's write transaction (PostgreSQL), or none of these by its limit.

use crate::mutation_store::gate_observe::{self, GateCounts};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// Longest wait for a revocation that neither the gate counters nor the lock
/// watch explain. It covers a revocation that first waits for a pool
/// connection, which sqlx gives up on after 30 seconds.
pub(super) const REVOCATION_WAIT: Duration = Duration::from_secs(40);
/// How often the gate counters are read while a revocation runs.
const GATE_POLL: Duration = Duration::from_millis(10);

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
    /// Still running after the wait's limit with the gate counters at this.
    Stuck(GateCounts),
}

/// Wait for `revocation` while the request is held. `held` is the PostgreSQL
/// backend of the request's write transaction when the request is held
/// inside it. `limit` bounds a wait that neither the gate counters nor the
/// lock watch explain.
pub(super) async fn wait_for_revocation<F>(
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
        Some(crate::api::write_after_revocation::lock_watch::LockWatch::open(pool, held).await)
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

#[cfg(feature = "postgres")]
mod lock_wait_tests;
