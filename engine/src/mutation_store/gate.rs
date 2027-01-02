//! Project coordination independent of the data connection and transaction.

use crate::mutation_store::paths;
use anyhow::Result;
use fs2::FileExt;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

pub(crate) struct WriteGate {
    #[cfg(test)]
    _counted: observe::Counted,
    // Close the OS lock before releasing the local queue to its next owner.
    _file: File,
    _local: OwnedRwLockWriteGuard<()>,
    project: PathBuf,
}

pub(crate) struct ReadGate {
    #[cfg(test)]
    _counted: observe::Counted,
    _file: File,
    _local: OwnedRwLockReadGuard<()>,
    project: PathBuf,
}

impl WriteGate {
    pub(crate) fn project(&self) -> &Path {
        &self.project
    }
}

impl ReadGate {
    pub(crate) fn project(&self) -> &Path {
        &self.project
    }
}

type Queues = Mutex<HashMap<PathBuf, Weak<RwLock<()>>>>;
static QUEUES: LazyLock<Queues> = LazyLock::new(Queues::default);

fn queue(project: &Path) -> Arc<RwLock<()>> {
    let mut queues = QUEUES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(queue) = queues.get(project).and_then(Weak::upgrade) {
        return queue;
    }
    queues.retain(|_, queue| queue.strong_count() > 0);
    let queue = Arc::new(RwLock::new(()));
    queues.insert(project.to_owned(), Arc::downgrade(&queue));
    queue
}

async fn project(path: &Path) -> Result<PathBuf> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let project = path.canonicalize()?;
        paths::lock_directory(&project)?;
        Ok(project)
    })
    .await?
}

async fn open(project: &Path) -> Result<File> {
    let project = project.to_owned();
    tokio::task::spawn_blocking(move || crate::project_lock::open(&project)).await?
}

async fn wait(mut file: File, exclusive: bool) -> Result<File> {
    loop {
        let (returned, result) = tokio::task::spawn_blocking(move || {
            let result = if exclusive {
                FileExt::try_lock_exclusive(&file)
            } else {
                FileExt::try_lock_shared(&file)
            };
            (file, result)
        })
        .await?;
        file = returned;
        match result {
            Ok(()) => return Ok(file),
            Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                tokio::time::sleep(crate::project_lock::LOCK_POLL).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

pub(crate) async fn exclusive(path: &Path) -> Result<WriteGate> {
    let project = project(path).await?;
    #[cfg(test)]
    let waiting = observe::Counted::exclusive_waiting(&project);
    let local = queue(&project).write_owned().await;
    let file = wait(open(&project).await?, true).await?;
    // Initialization keeps the OS owner in its blocking task even if its
    // awaiting caller is cancelled, so another process cannot overtake it.
    let file = tokio::task::spawn_blocking({
        let project = project.clone();
        move || -> Result<File> {
            paths::store(&project)?;
            Ok(file)
        }
    })
    .await??;
    #[cfg(test)]
    drop(waiting);
    Ok(WriteGate {
        #[cfg(test)]
        _counted: observe::Counted::exclusive_held(&project),
        _file: file,
        _local: local,
        project,
    })
}

pub(crate) async fn shared(path: &Path) -> Result<ReadGate> {
    let project = project(path).await?;
    #[cfg(test)]
    let waiting = observe::Counted::shared_waiting(&project);
    let local = queue(&project).read_owned().await;
    #[cfg(test)]
    drop(waiting);
    let file = wait(open(&project).await?, false).await?;
    Ok(ReadGate {
        #[cfg(test)]
        _counted: observe::Counted::shared_held(&project),
        _file: file,
        _local: local,
        project,
    })
}

#[cfg(test)]
pub(crate) mod observe;
#[cfg(test)]
mod tests;
