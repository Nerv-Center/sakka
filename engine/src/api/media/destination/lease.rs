//! Coordinate media writers and backend changes across server processes.
//! The caller validates the destination under the project gate before writing.

use crate::api::ApiError;
use crate::project_lock::{check_private_directory, ordinary, private_directory};
use axum::http::StatusCode;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
mod tests;

pub(crate) const LOCK_DIRECTORY: &str = crate::project_lock::MEDIA_LOCKS;

/// Waits between a writer's attempts. A settings request tests the lock for
/// a moment even when it changes nothing, and that must not refuse a writer.
const SHARED_RETRY_DELAYS: [Duration; 4] = [
    Duration::from_millis(5),
    Duration::from_millis(15),
    Duration::from_millis(30),
    Duration::from_millis(50),
];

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
        for delay in SHARED_RETRY_DELAYS {
            match Self::acquire_creating(project, name, false).await {
                Err(error) if error.status() == StatusCode::CONFLICT => {
                    tokio::time::sleep(delay).await;
                }
                result => return result,
            }
        }
        Self::acquire_creating(project, name, false).await
    }

    #[cfg(test)]
    pub(crate) async fn exclusive(project: &Path, name: &str) -> Result<Self, ApiError> {
        Self::acquire_creating(project, name, true).await
    }

    /// Settings must check again under the project gate before changing a destination.
    pub(crate) async fn exclusive_if_present(
        project: &Path,
        name: &str,
    ) -> Result<Option<Self>, ApiError> {
        Self::acquire(project, name, true, false).await
    }

    async fn acquire_creating(
        project: &Path,
        name: &str,
        exclusive: bool,
    ) -> Result<Self, ApiError> {
        Self::acquire(project, name, exclusive, true)
            .await?
            .ok_or_else(|| ApiError::internal_fault("Media lock was not created"))
    }

    async fn acquire(
        project: &Path,
        name: &str,
        exclusive: bool,
        create: bool,
    ) -> Result<Option<Self>, ApiError> {
        let directory = project.join(LOCK_DIRECTORY);
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || {
            if create {
                private_directory(&directory)?;
            } else {
                let Some(metadata) = ordinary(&directory)? else {
                    return Ok(None);
                };
                check_private_directory(&directory, &metadata)?;
            }
            let path = directory.join(sakka_auth::sha256_hex(&name));
            match ordinary(&path)? {
                Some(metadata) if !metadata.is_file() => {
                    return Err(ApiError::internal_fault("Invalid media lock file"));
                }
                None if !create => return Ok(None),
                _ => {}
            }
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(create)
                .truncate(false)
                .open(path)
                .map_err(ApiError::internal_fault)?;
            let result = if exclusive {
                fs2::FileExt::try_lock_exclusive(&file)
            } else {
                fs2::FileExt::try_lock_shared(&file)
            };
            match result {
                Ok(()) => Ok(Some(Self {
                    _lock: Arc::new(DestinationLock { _file: file }),
                })),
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
