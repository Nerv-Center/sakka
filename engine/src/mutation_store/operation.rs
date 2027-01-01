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

    /// Apply a bounded batch of explicit journal actions on a blocking worker.
    pub(crate) async fn change<T, F>(&self, work: F) -> Result<T, ApiError>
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
            .await?;
        #[cfg(test)]
        self.pause("filesystem-write-applied").await;
        Ok(())
    }

    /// Writes a file that only its owner can open.
    pub(crate) async fn write_private(&self, path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
        let (path, bytes) = (self.relative(path)?, bytes.to_vec());
        self.change(move |journal| journal.write_private(&path, &bytes))
            .await?;
        #[cfg(test)]
        self.pause("filesystem-write-applied").await;
        Ok(())
    }

    pub(crate) async fn create_file(&self, path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
        let (path, bytes) = (self.relative(path)?, bytes.to_vec());
        self.change(move |journal| journal.create_file(&path, &bytes))
            .await
    }

    pub(crate) async fn move_path(&self, from: &Path, to: &Path) -> Result<(), ApiError> {
        let (from, to) = (self.relative(from)?, self.relative(to)?);
        self.change(move |journal| journal.move_path(&from, &to))
            .await?;
        #[cfg(test)]
        self.pause("filesystem-move-applied").await;
        Ok(())
    }

    pub(crate) async fn remove_empty_dir(&self, path: &Path) -> Result<(), ApiError> {
        let path = self.relative(path)?;
        self.change(move |journal| journal.remove_empty_dir(&path))
            .await
    }

    pub(crate) async fn remove(&self, path: &Path) -> Result<(), ApiError> {
        let path = self.relative(path)?;
        self.change(move |journal| journal.remove(&path)).await?;
        #[cfg(test)]
        self.pause("filesystem-remove-applied").await;
        Ok(())
    }

    /// Remove `path` only while it holds `expected`; `false` when it holds
    /// anything else, which stays in place.
    pub(crate) async fn remove_if_holds(
        &self,
        path: &Path,
        expected: Vec<u8>,
    ) -> Result<bool, ApiError> {
        let path = self.relative(path)?;
        let removed = self
            .change(move |journal| journal.remove_if_holds(&path, &expected))
            .await?;
        #[cfg(test)]
        if removed {
            self.pause("filesystem-remove-applied").await;
        }
        Ok(removed)
    }

    #[cfg(test)]
    async fn pause(&self, phase: &'static str) {
        crate::api::auth::credential_race_tests::pause(
            phase,
            &self.inner.requested.to_string_lossy(),
        )
        .await;
    }

    pub(crate) async fn mkdir(&self, path: &Path) -> Result<(), ApiError> {
        let path = self.relative(path)?;
        self.change(move |journal| journal.mkdir(&path)).await
    }

    pub(crate) async fn stage_directory(&self) -> Result<PathBuf, ApiError> {
        self.change(Journal::stage_directory).await
    }

    pub(crate) async fn install_tree(
        &self,
        path: &Path,
        stage: &Path,
        replace: bool,
    ) -> Result<(), ApiError> {
        let (path, stage) = (self.relative(path)?, stage.to_owned());
        self.change(move |journal| journal.install_tree(&path, &stage, replace))
            .await
    }

    async fn resolve(
        &self,
        known: Option<Outcome>,
    ) -> Result<(Option<Outcome>, Option<gate::WriteGate>), ApiError> {
        let mut state = self.inner.state.lock().await;
        if state.phase == Phase::Resolved {
            return Ok((state.outcome, None));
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
        Ok((outcome, state.gate.take()))
    }

    pub(crate) async fn finish<E: Into<anyhow::Error> + Send>(
        &self,
        result: Result<(), E>,
    ) -> Result<(), ApiError> {
        drop(self.finish_inner(result).await?);
        Ok(())
    }

    /// Finalize a committed write and transfer its original project guard to the caller.
    pub(crate) async fn finish_and_hold<E: Into<anyhow::Error> + Send>(
        &self,
        result: Result<(), E>,
    ) -> Result<gate::WriteGate, ApiError> {
        self.finish_inner(result).await?.ok_or_else(|| {
            ApiError::internal_fault(anyhow::anyhow!("Filesystem guard already released"))
        })
    }

    async fn finish_inner<E: Into<anyhow::Error> + Send>(
        &self,
        result: Result<(), E>,
    ) -> Result<Option<gate::WriteGate>, ApiError> {
        let error = result.err().map(Into::into);
        let known = error.is_none().then_some(Outcome::Committed);
        let (outcome, gate) = self.resolve(known).await?;
        match outcome {
            Some(Outcome::Committed) => Ok(gate),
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
    run_prepared(project, pool, gate, work).await
}

/// Continue under an explicitly transferred, already recovered project gate.
pub(crate) async fn run_prepared<T, W, F>(
    project: PathBuf,
    pool: Pool,
    gate: gate::WriteGate,
    work: W,
) -> Result<T, ApiError>
where
    T: Send + 'static,
    W: FnOnce(Operation) -> F + Send + 'static,
    F: Future<Output = Result<T, ApiError>> + Send + 'static,
{
    // Admission callers transfer the lease without reacquiring it or waiting
    // for another lock between admission and this owner task's creation.
    let task = tokio::spawn(async move {
        let operation = Operation::new(project, pool, gate);
        let owned = operation.clone();
        let result = tokio::spawn(async move { work(owned).await }).await;
        let recovery = operation.resolve(None).await.map(drop);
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
