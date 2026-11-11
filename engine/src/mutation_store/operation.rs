//! Own an admitted filesystem mutation and resolve its SQL receipt before
//! releasing project coordination. Waiting for admission remains cancellable.

use crate::api::ApiError;
use crate::mutation_store::{gate, journal::Journal, paths, recovery};
use sakka_db::Pool;
use sakka_db::filesystem_mutations::{Outcome, Receipt};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Active,
    Failed,
    Resolved,
}

struct State {
    journal: Option<Journal>,
    gate: Option<gate::WriteGate>,
    phase: Phase,
    outcome: Option<Outcome>,
}

struct Inner {
    project: PathBuf,
    requested: PathBuf,
    pool: Pool,
    id: String,
    state: Mutex<State>,
}

#[derive(Clone)]
pub(crate) struct Operation {
    inner: Arc<Inner>,
}

impl Operation {
    fn new(requested: PathBuf, pool: Pool, gate: gate::WriteGate) -> Self {
        Self {
            inner: Arc::new(Inner {
                project: gate.project().to_owned(),
                requested,
                pool,
                id: uuid::Uuid::new_v4().to_string(),
                state: Mutex::new(State {
                    journal: None,
                    gate: Some(gate),
                    phase: Phase::Active,
                    outcome: None,
                }),
            }),
        }
    }

    pub(crate) fn id(&self) -> &str {
        &self.inner.id
    }

    pub(crate) async fn enlist(&self, receipt: Receipt) -> Result<(), ApiError> {
        if receipt.operation_id() != self.id() {
            return Err(ApiError::internal_fault(anyhow::anyhow!(
                "Filesystem receipt belongs to another operation"
            )));
        }
        let mut state = self.inner.state.lock().await;
        if state.phase != Phase::Active || state.journal.is_some() || state.gate.is_none() {
            return Err(ApiError::internal_fault(anyhow::anyhow!(
                "Filesystem operation cannot be enlisted twice"
            )));
        }
        let (project, id) = (self.inner.project.clone(), self.inner.id.clone());
        match tokio::task::spawn_blocking(move || Journal::create(&project, &id)).await {
            Ok(Ok(journal)) => {
                state.journal = Some(journal);
                Ok(())
            }
            Ok(Err(error)) => {
                state.phase = Phase::Failed;
                Err(ApiError::internal_fault(error))
            }
            Err(error) => {
                state.phase = Phase::Failed;
                Err(ApiError::internal_fault(error))
            }
        }
    }

    fn relative(&self, path: &Path) -> Result<PathBuf, ApiError> {
        let relative = if path.is_absolute() {
            path.strip_prefix(&self.inner.requested)
                .or_else(|_| path.strip_prefix(&self.inner.project))
                .map_err(ApiError::internal_fault)?
        } else if !self.inner.requested.is_absolute() {
            path.strip_prefix(&self.inner.requested).unwrap_or(path)
        } else {
            path
        };
        Ok(PathBuf::from(
            paths::relative(relative).map_err(ApiError::internal_fault)?,
        ))
    }

    async fn change<T, F>(&self, work: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Journal) -> anyhow::Result<T> + Send + 'static,
    {
        let mut state = self.inner.state.lock().await;
        if state.phase != Phase::Active || state.gate.is_none() {
            return Err(ApiError::internal_fault(anyhow::anyhow!(
                "Filesystem operation no longer accepts changes"
            )));
        }
        let Some(mut journal) = state.journal.take() else {
            return Err(ApiError::internal_fault(anyhow::anyhow!(
                "Filesystem operation needs a transaction receipt"
            )));
        };
        match tokio::task::spawn_blocking(move || {
            let result = work(&mut journal);
            (journal, result)
        })
        .await
        {
            Ok((journal, result)) => {
                state.journal = Some(journal);
                if result.is_err() {
                    state.phase = Phase::Failed;
                }
                result.map_err(ApiError::internal_fault)
            }
            Err(error) => {
                state.phase = Phase::Failed;
                Err(ApiError::internal_fault(error))
            }
        }
    }

    pub(crate) async fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
        let (path, bytes) = (self.relative(path)?, bytes.to_vec());
        self.change(move |journal| journal.write(&path, &bytes))
            .await
    }

    async fn resolve(&self, known: Option<Outcome>) -> Result<Option<Outcome>, ApiError> {
        let mut state = self.inner.state.lock().await;
        if state.phase == Phase::Resolved {
            return Ok(state.outcome);
        }
        // An enlistment may have failed after creating only part of its header.
        // Reloading from disk also handles a panicking worker that owned Journal.
        state.journal = None;
        let ids = recovery::pending(&self.inner.project).await?;
        if ids.iter().any(|id| id != self.id()) {
            state.phase = Phase::Failed;
            return Err(ApiError::internal_fault(anyhow::anyhow!(
                "Unexpected concurrent filesystem journal"
            )));
        }
        let outcome = if ids.iter().any(|id| id == self.id()) {
            let outcome = match known {
                Some(outcome) => outcome,
                None => recovery::settle_owned(&self.inner.pool, self.id()).await,
            };
            #[cfg(test)]
            crate::api::auth::credential_race_tests::pause(
                "filesystem-recovery",
                &self.inner.project.to_string_lossy(),
            )
            .await;
            recovery::finish(&self.inner.project, &self.inner.pool, self.id(), outcome).await?;
            Some(outcome)
        } else {
            None
        };
        state.phase = Phase::Resolved;
        state.outcome = outcome;
        state.gate = None;
        Ok(outcome)
    }

    pub(crate) async fn finish<E: Into<anyhow::Error> + Send>(
        &self,
        result: Result<(), E>,
    ) -> Result<(), ApiError> {
        let error = result.err().map(Into::into);
        let known = error.is_none().then_some(Outcome::Committed);
        match self.resolve(known).await? {
            Some(Outcome::Committed) => Ok(()),
            Some(Outcome::Aborted) => Err(error
                .unwrap_or_else(|| anyhow::anyhow!("Filesystem transaction unexpectedly aborted"))
                .into()),
            None => Err(ApiError::internal_fault(anyhow::anyhow!(
                "Filesystem commit had no journal"
            ))),
        }
    }
}

pub(crate) async fn run<T, W, F>(project: PathBuf, pool: Pool, work: W) -> Result<T, ApiError>
where
    T: Send + 'static,
    W: FnOnce(Operation) -> F + Send + 'static,
    F: Future<Output = Result<T, ApiError>> + Send + 'static,
{
    // Cancellation while queued drops the complete request body. Once acquired,
    // ownership transfers to the task without another cancellation point.
    let gate = recovery::acquire(&project, &pool).await?;
    let task = tokio::spawn(async move {
        let operation = Operation::new(project, pool, gate);
        let owned = operation.clone();
        let result = tokio::spawn(async move { work(owned).await }).await;
        let recovery = operation.resolve(None).await;
        match result {
            Err(error) if error.is_panic() => {
                if recovery.is_err() {
                    tracing::error!("Panicked filesystem operation still needs recovery");
                }
                std::panic::resume_unwind(error.into_panic())
            }
            Err(error) => {
                recovery?;
                Err(ApiError::internal_fault(error))
            }
            Ok(result) => {
                recovery?;
                if let Err(error) = &result
                    && error.status().is_server_error()
                {
                    tracing::error!(
                        status = error.status().as_u16(),
                        "Filesystem mutation failed"
                    );
                }
                result
            }
        }
    });
    match task.await {
        Ok(result) => result,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => Err(ApiError::internal_fault(error)),
    }
}

#[cfg(test)]
mod tests;
