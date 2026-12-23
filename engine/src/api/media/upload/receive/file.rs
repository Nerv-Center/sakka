//! The temporary file an upload is received into.
//! It lives in a folder of the project, closed to other users of the machine
//! where the disk has permissions. It holds a lock while its upload runs, and
//! is removed when dropped. [`remove_leftovers`] removes the files of a server
//! that ended without dropping them.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};

use anyhow::Context;
use axum::body::Bytes;
use tempfile::NamedTempFile;

use crate::api::ApiError;
use crate::api::media::upload::limits::disk_too_full;
use crate::project_lock::{ordinary, private_directory, private_file};

const PREFIX: &str = ".tmp-";

#[cfg(test)]
mod tests;

/// Outside the media folder, which is served, counted and shared with other
/// programs. `sakka_git` keeps the name out of commits.
fn directory(project: &Path) -> PathBuf {
    project.join(".sakka-receiving")
}

fn is_folder(path: &Path) -> anyhow::Result<bool> {
    Ok(ordinary(path)?.is_some_and(|metadata| metadata.is_dir()))
}

/// A folder that exists is used whatever its permissions are, because each
/// file in it is private itself.
fn create_missing(directory: &Path) -> anyhow::Result<()> {
    if is_folder(directory)? {
        return Ok(());
    }
    match private_directory(directory) {
        // Two uploads can create it at once.
        Err(error) if !is_folder(directory)? => Err(error),
        _ => Ok(()),
    }
}

fn open_directory(project: &Path) -> anyhow::Result<PathBuf> {
    let directory = directory(project);
    create_missing(&directory)
        .with_context(|| format!("cannot use the upload folder {}", directory.display()))?;
    Ok(directory)
}

pub(in crate::api::media::upload) struct ReceivedFile {
    temporary: NamedTempFile<File>,
    name: String,
    /// The free space the disk must keep, or 0 for no limit.
    floor: u64,
    len: usize,
}

impl ReceivedFile {
    pub(in crate::api::media::upload) async fn create(
        project: &Path,
        name: &str,
        floor: u64,
    ) -> Result<Self, ApiError> {
        let project = project.to_owned();
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || {
            let directory = open_directory(&project)?;
            let temporary = tempfile::Builder::new()
                .prefix(PREFIX)
                .make_in(&directory, create_locked)
                .with_context(|| {
                    format!(
                        "cannot create a file in the upload folder {}",
                        directory.display()
                    )
                })?;
            Ok(Self {
                temporary,
                name,
                floor,
                len: 0,
            })
        })
        .await?
    }

    pub(in crate::api::media::upload) fn name(&self) -> &str {
        &self.name
    }

    pub(in crate::api::media::upload) fn len(&self) -> usize {
        self.len
    }

    /// Owns the file while it writes, so a cancelled upload removes it when
    /// the write ends.
    pub(in crate::api::media::upload) async fn append(
        mut self,
        bytes: Vec<u8>,
    ) -> Result<Self, ApiError> {
        tokio::task::spawn_blocking(move || {
            let directory = self
                .temporary
                .path()
                .parent()
                .context("temporary file has no parent")?;
            check_space(directory, &self.name, bytes.len() as u64, self.floor)?;
            self.temporary.write_all(&bytes)?;
            self.len += bytes.len();
            Ok(self)
        })
        .await?
    }

    /// The whole file, which is removed from disk. Blocks.
    pub(in crate::api::media::upload) fn into_bytes(mut self) -> std::io::Result<Bytes> {
        let mut bytes = Vec::with_capacity(self.len);
        self.temporary.rewind()?;
        self.temporary.read_to_end(&mut bytes)?;
        Ok(bytes.into())
    }
}

/// Locks the file it creates. A starting server that opened it between the
/// two steps holds the lock and removes it, so another name is tried.
fn create_locked(path: &Path) -> std::io::Result<File> {
    let file = private_file(path)?;
    let Err(error) = fs2::FileExt::try_lock_exclusive(&file) else {
        return Ok(file);
    };
    drop(file);
    let _ = std::fs::remove_file(path);
    if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() {
        Err(ErrorKind::AlreadyExists.into())
    } else {
        Err(error)
    }
}

fn check_space(directory: &Path, name: &str, incoming: u64, floor: u64) -> Result<(), ApiError> {
    if floor == 0 {
        return Ok(());
    }
    // An unreadable figure does not refuse uploads, as in `limits::check_floor`.
    let Ok(free) = fs2::available_space(directory) else {
        return Ok(());
    };
    if free.saturating_sub(incoming) >= floor {
        return Ok(());
    }
    tracing::warn!(
        free,
        floor,
        incoming,
        "upload refused by the free-space floor"
    );
    Err(disk_too_full(name))
}

/// Removes the temporary files of uploads whose server is gone. A file whose
/// upload still runs in another server on this project is locked and stays.
pub(crate) fn remove_leftovers(project: &Path) -> anyhow::Result<()> {
    let directory = directory(project);
    if !is_folder(&directory)? {
        return Ok(());
    }
    let entries = std::fs::read_dir(&directory)
        .with_context(|| format!("cannot read the upload folder {}", directory.display()))?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let named = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(PREFIX));
        if !named || !matches!(ordinary(&path), Ok(Some(metadata)) if metadata.is_file()) {
            continue;
        }
        let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        if fs2::FileExt::try_lock_exclusive(&file).is_ok()
            && let Err(error) = std::fs::remove_file(&path)
        {
            tracing::warn!(path = %path.display(), %error, "could not remove an unfinished upload");
        }
    }
    Ok(())
}
