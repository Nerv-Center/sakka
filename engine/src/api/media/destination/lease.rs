//! Coordinate media writers and backend changes across server processes.
//! The caller validates the destination under the project gate before writing.

use crate::api::ApiError;
use crate::project_lock::{ordinary, private_directory};
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::Arc;

#[cfg(test)]
mod tests;

pub(crate) const LOCK_DIRECTORY: &str = ".sakka-media-locks";

/// The last owner releases the lock. Never unlink the lock file, as another
/// process may already have it open.
#[derive(Clone, Debug)]
pub(crate) struct DestinationLease {
    _lock: Arc<DestinationLock>,
}

#[derive(Debug)]
struct DestinationLock {
    _file: File,
}

#[cfg(unix)]
impl Drop for DestinationLock {
    fn drop(&mut self) {
        // A child can still hold an inherited descriptor before exec.
        let _ = fs2::FileExt::unlock(&self._file);
    }
}

impl DestinationLease {
    pub(crate) async fn shared(project: &Path, name: &str) -> Result<Self, ApiError> {
        Self::acquire(project, name, false).await
    }

    pub(crate) async fn exclusive(project: &Path, name: &str) -> Result<Self, ApiError> {
        Self::acquire(project, name, true).await
    }

    async fn acquire(project: &Path, name: &str, exclusive: bool) -> Result<Self, ApiError> {
        let directory = project.join(LOCK_DIRECTORY);
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || {
            private_directory(&directory)?;
            let path = directory.join(sakka_auth::sha256_hex(&name));
            if ordinary(&path)?.is_some_and(|meta| !meta.is_file()) {
                return Err(ApiError::internal_fault("Invalid media lock file"));
            }
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path)
                .map_err(ApiError::internal_fault)?;
            let result = if exclusive {
                fs2::FileExt::try_lock_exclusive(&file)
            } else {
                fs2::FileExt::try_lock_shared(&file)
            };
            match result {
                Ok(()) => Ok(Self {
                    _lock: Arc::new(DestinationLock { _file: file }),
                }),
                Err(error)
                    if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() =>
                {
                    Err(ApiError::conflict(format!(
                        "Storage '{name}' is busy. Try again when writes finish."
                    )))
                }
                Err(error) => Err(ApiError::internal_fault(error)),
            }
        })
        .await
        .map_err(ApiError::internal_fault)?
    }
}
