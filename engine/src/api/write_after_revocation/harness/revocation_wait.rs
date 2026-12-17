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
pub(in crate::api::write_after_revocation) fn revocation_deadline(sent: Instant) -> Instant {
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
pub(in crate::api::write_after_revocation) enum RevocationWait {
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
pub(in crate::api::write_after_revocation) struct StillRunning {
    /// Since the wait began.
    pub(in crate::api::write_after_revocation) waited: Duration,
    pub(in crate::api::write_after_revocation) counts: GateCounts,
    pub(in crate::api::write_after_revocation) pool_connections: u32,
    pub(in crate::api::write_after_revocation) pool_idle: usize,
    /// PostgreSQL only: every backend of the world's pool.
    pub(in crate::api::write_after_revocation) backends: Vec<String>,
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
pub(in crate::api::write_after_revocation) async fn wait_for_revocation<F>(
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

/// How a run whose revocation waited ended, once the held work was released
/// and the revocation awaited again: the verdict and what the run's line
/// says.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::api::write_after_revocation) enum Waited {
    /// The revocation was ordered after the held work.
    Blocked(String),
    /// Anything else.
    Other(String),
}

/// Classify a revocation that `wait_for_revocation` did not see finish,
/// given `after`, its result once the held work was released. `status` is
/// the held request's answer, or None when the request was dropped.
/// `revokes_own_credentials` marks a route whose success revokes the
/// credential the revocation presents: a revocation that waited for the
/// gate such a request held then fails with 401, and was still ordered after
/// it. That applies when the request answered 2xx, or when it was dropped
/// and gave no answer.
pub(in crate::api::write_after_revocation) fn classify_wait(
    wait: RevocationWait,
    after: Result<String, String>,
    status: Option<axum::http::StatusCode>,
    revokes_own_credentials: bool,
) -> Waited {
    match (wait, after) {
        (RevocationWait::GateBlocked, Ok(_)) => {
            Waited::Blocked("revocation waited for the project gate".into())
        }
        (RevocationWait::GateBlocked, Err(error)) if error.contains(" 504 ") => Waited::Blocked(
            format!("revocation timed out waiting for the project gate: {error}"),
        ),
        (RevocationWait::GateHeldExclusive, Ok(_)) => Waited::Blocked(
            "revocation waited for the project gate the held request owns exclusively".into(),
        ),
        (RevocationWait::GateHeldExclusive, Err(error)) if error.contains(" 504 ") => {
            Waited::Blocked(format!(
                "revocation timed out waiting for the project gate the held request \
                 owns exclusively: {error}"
            ))
        }
        (RevocationWait::TransactionLock, Ok(_)) => Waited::Blocked(
            "revocation waited for the write transaction the held request opened".into(),
        ),
        (RevocationWait::Stuck(still), _) => Waited::Other(format!(
            "revocation did not finish before the held request's route timeout \
             and was not waiting for the project gate or the held transaction, \
             {still}"
        )),
        (RevocationWait::GateBlocked | RevocationWait::GateHeldExclusive, Err(error))
            if status.is_none_or(|status| status.is_success())
                && error.contains(" 401 ")
                && revokes_own_credentials =>
        {
            Waited::Blocked(format!(
                "revocation waited for the project gate; the held request then revoked the credential it presented: {error}"
            ))
        }
        (_, Err(error)) => Waited::Other(format!("revocation failed: {error}")),
        (RevocationWait::Finished(_), Ok(_)) => {
            unreachable!("a finished revocation did not wait")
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

#[test]
fn a_dropped_request_that_revoked_its_own_credential_is_blocked() {
    let refused = || Err("PUT /auth/password: 401 Unauthorized gone".to_owned());
    assert!(matches!(
        classify_wait(RevocationWait::GateBlocked, refused(), None, true),
        Waited::Blocked(_)
    ));
    assert!(matches!(
        classify_wait(
            RevocationWait::GateBlocked,
            refused(),
            Some(axum::http::StatusCode::CONFLICT),
            true
        ),
        Waited::Other(_)
    ));
    assert!(matches!(
        classify_wait(RevocationWait::GateBlocked, refused(), None, false),
        Waited::Other(_)
    ));
}
