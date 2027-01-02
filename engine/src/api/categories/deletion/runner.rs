//! Runs the category deletes that are running, one bounded batch per turn on
//! the project write gate.

use super::{after_end, step};
use crate::api::ApiError;
use crate::serve::AppState;
use sakka_db::category_deletions::{self, BatchStart, Wait, reason};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BatchResult {
    Idle,
    Progress,
    Finished,
    Stopped,
    Waiting,
}

async fn finish_batch(
    state: &Arc<AppState>,
    operation: &crate::api::mutation::Operation,
    tx: sakka_db::WriteTransaction,
    id: i64,
    now: i64,
) -> Result<bool, ApiError> {
    let commit = tx.commit().await;
    let commit_error = commit.as_ref().err().map(ToString::to_string);
    #[cfg(test)]
    if commit.is_ok() && step::test_exit_due(&state.project_dir) {
        std::process::exit(92);
    }
    match operation.finish(commit).await {
        Ok(()) => Ok(true),
        Err(error) => {
            let Some(commit_error) = commit_error else {
                return Err(error);
            };
            tracing::error!(
                deletion = id,
                error = %commit_error,
                "Category delete batch failed"
            );
            category_deletions::record_stop(&state.pool, id, reason::SERVER_ERROR, None, now)
                .await?;
            Ok(false)
        }
    }
}

pub(crate) async fn run_batch(
    state: Arc<AppState>,
    id: i64,
    now: i64,
) -> Result<BatchResult, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let batch = category_deletions::begin_batch(&state.pool, id).await?;
        match batch {
            BatchStart::Idle => Ok(BatchResult::Idle),
            BatchStart::LostAccess(job) => {
                category_deletions::record_stop(
                    &state.pool,
                    id,
                    reason::LOST_ACCESS,
                    Some(job.acting_name.as_str()),
                    now,
                )
                .await?;
                Ok(BatchResult::Stopped)
            }
            BatchStart::TargetMissing(job) => {
                category_deletions::record_stop(
                    &state.pool,
                    id,
                    reason::TARGET_MISSING,
                    job.target_category.as_deref(),
                    now,
                )
                .await?;
                Ok(BatchResult::Stopped)
            }
            BatchStart::Granted(mut tx, job) => {
                let result = step::run(
                    &state,
                    &operation,
                    &mut tx,
                    &job,
                    step::limits(&state.project_dir),
                    now,
                )
                .await;
                match result {
                    Ok(step::StepDone::Continue) => {
                        if !finish_batch(&state, &operation, tx, id, now).await? {
                            Ok(BatchResult::Stopped)
                        } else {
                            Ok(BatchResult::Progress)
                        }
                    }
                    Ok(step::StepDone::Finished {
                        moved_to_general,
                        moved_to_target,
                    }) => {
                        if !finish_batch(&state, &operation, tx, id, now).await? {
                            Ok(BatchResult::Stopped)
                        } else {
                            after_end(&state, &job, moved_to_general, moved_to_target, false)
                                .await;
                            Ok(BatchResult::Finished)
                        }
                    }
                    Err(step::StepError::Stop(step::StopReason::Publishing)) => {
                        tx.rollback().await?;
                        // A queued publication can be left without a build.
                        state.build_queue.build_background();
                        match category_deletions::record_wait(&state.pool, id, now, 300).await? {
                            Wait::Waiting => Ok(BatchResult::Waiting),
                            Wait::TimedOut => Ok(BatchResult::Stopped),
                        }
                    }
                    Err(step::StepError::Stop(reason)) => {
                        tx.rollback().await?;
                        category_deletions::record_stop(
                            &state.pool,
                            id,
                            reason.code(),
                            reason.detail(),
                            now,
                        )
                        .await?;
                        Ok(BatchResult::Stopped)
                    }
                    Err(step::StepError::Fault(error)) => {
                        tx.rollback().await?;
                        tracing::error!(deletion = id, error = ?error, "Category delete batch failed");
                        category_deletions::record_stop(
                            &state.pool,
                            id,
                            reason::SERVER_ERROR,
                            None,
                            now,
                        )
                        .await?;
                        Ok(BatchResult::Stopped)
                    }
                }
            }
        }
    })
    .await
}

pub(crate) async fn run_once(state: &Arc<AppState>, now: i64) -> Result<bool, ApiError> {
    let ids = category_deletions::runnable(&state.pool, now).await?;
    let had_jobs = !ids.is_empty();
    for id in ids {
        run_batch(state.clone(), id, now).await?;
    }
    Ok(had_jobs)
}

pub(crate) async fn drive(state: Arc<AppState>, pause: Duration, idle: Duration) {
    loop {
        match run_once(&state, sakka_content::dates::now_seconds()).await {
            Ok(true) => tokio::time::sleep(pause).await,
            Ok(false) => tokio::time::sleep(idle).await,
            Err(error) => {
                tracing::error!(error = ?error, "Category delete runner failed");
                tokio::time::sleep(idle).await;
            }
        }
    }
}

#[cfg(test)]
pub(crate) async fn run_deletions_to_end(state: &Arc<AppState>) {
    for _ in 0..10_000 {
        match run_once(state, sakka_content::dates::now_seconds()).await {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => panic!("category delete runner failed: {error:?}"),
        }
    }
    panic!("category delete runner did not finish within 10,000 rounds");
}
