//! Supply recovered project ownership to Git's background source capture.
//! Git retains its own object/head protocol and never authorizes source writes.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) fn queue(
    project: PathBuf,
    pool: sakka_db::Pool,
    delay: Duration,
) -> sakka_git::CommitQueue {
    let sources = project.clone();
    sakka_git::CommitQueue::spawn(project, delay, move || {
        let (project, pool) = (sources.clone(), pool.clone());
        async move {
            crate::mutation_store::recovery::acquire(&project, &pool)
                .await
                .map_err(|error| anyhow::anyhow!("Cannot capture Git sources ({})", error.status()))
        }
    })
}

pub(crate) async fn commit(
    project: &Path,
    pool: &sakka_db::Pool,
    message: String,
) -> anyhow::Result<()> {
    let sources = crate::mutation_store::recovery::acquire(project, pool)
        .await
        .map_err(|error| anyhow::anyhow!("Cannot capture Git sources ({})", error.status()))?;
    let project = project.to_owned();
    tokio::task::spawn_blocking(move || {
        let _sources = sources;
        sakka_git::try_commit(&project, &message);
    })
    .await?;
    Ok(())
}
