//! Settle prior operations before new work, and keep an active owner while
//! its commit outcome is unavailable. Error logs contain no source contents.

use crate::api::ApiError;
use crate::mutation_store::{
    gate::{self, WriteGate},
    journal,
};
use sakka_db::Pool;
use sakka_db::filesystem_mutations::{self, Outcome};
use std::path::Path;
use std::time::Duration;

pub(crate) async fn recover(project: &Path, pool: &Pool) -> Result<(), ApiError> {
    drop(acquire(project, pool).await?);
    Ok(())
}

pub(crate) async fn acquire(project: &Path, pool: &Pool) -> Result<WriteGate, ApiError> {
    let gate = gate::exclusive(project)
        .await
        .map_err(|error| ApiError::internal_fault(format!("{error:#}")))?;
    let pool = pool.clone();
    // Transfer ownership before any compensating worker starts. Cancelling a
    // startup/read waiter cannot release the worker's independent file lock.
    match tokio::spawn(async move {
        before_admission(&gate, &pool).await?;
        Ok(gate)
    })
    .await
    {
        Ok(result) => result,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => Err(ApiError::internal_fault(error)),
    }
}

pub(crate) async fn read(
    project: &Path,
    pool: &Pool,
) -> Result<crate::mutation_store::gate::ReadGate, ApiError> {
    loop {
        let gate = gate::shared(project)
            .await
            .map_err(|error| ApiError::internal_fault(format!("{error:#}")))?;
        if pending(gate.project()).await?.is_empty() {
            return Ok(gate);
        }
        drop(gate);
        recover(project, pool).await?;
    }
}

pub(crate) async fn pending(project: &Path) -> Result<Vec<String>, ApiError> {
    let project = project.to_owned();
    tokio::task::spawn_blocking(move || journal::pending(&project))
        .await
        .map_err(ApiError::internal_fault)?
        .map_err(ApiError::internal_fault)
}

pub(crate) async fn finish(
    project: &Path,
    pool: &Pool,
    id: &str,
    outcome: Outcome,
) -> Result<(), ApiError> {
    let (project, operation_id) = (project.to_owned(), id.to_owned());
    tokio::task::spawn_blocking(move || {
        journal::Journal::open(&project, &operation_id)?.resolve(outcome)
    })
    .await
    .map_err(ApiError::internal_fault)?
    .map_err(ApiError::internal_fault)?;
    if filesystem_mutations::forget(pool, id).await.is_err() {
        tracing::warn!(
            operation_id = id,
            "Resolved filesystem receipt cleanup failed"
        );
    }
    Ok(())
}

pub(crate) async fn settle_owned(pool: &Pool, id: &str) -> Outcome {
    let mut delay = Duration::from_millis(25);
    let mut attempts = 0_u64;
    loop {
        match filesystem_mutations::settle(pool, id).await {
            Ok(outcome) => return outcome,
            Err(_) => {
                attempts = attempts.saturating_add(1);
                if attempts.is_power_of_two() {
                    tracing::warn!(
                        operation_id = id,
                        "Filesystem commit outcome unavailable; retaining recovery ownership"
                    );
                }
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(5));
            }
        }
    }
}

pub(crate) async fn before_admission(gate: &WriteGate, pool: &Pool) -> Result<(), ApiError> {
    for id in pending(gate.project()).await? {
        let outcome = filesystem_mutations::settle(pool, &id).await.map_err(|_| {
            tracing::warn!(
                operation_id = id,
                "Prior filesystem write requires recovery"
            );
            ApiError::service_unavailable("A previous write needs recovery. Try again later.")
        })?;
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "filesystem-recovery",
            &gate.project().to_string_lossy(),
        )
        .await;
        finish(gate.project(), pool, &id, outcome).await?;
    }
    // No owner can enlist a new receipt while this exclusive gate is held.
    // Recovering journals above completed before orphan receipt removal.
    if filesystem_mutations::prune_resolved(pool).await.is_err() {
        tracing::warn!("Resolved filesystem receipt cleanup will be retried");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
