//! Stable project locking shared by runtime writers and synchronous CLI work.
//! Locks coordinate source access; they neither authorize actors nor settle SQL.

use anyhow::{Context, Result, ensure};
use std::fs::{self, File, Metadata, OpenOptions};
use std::path::{Path, PathBuf};

#[cfg(all(feature = "serve", target_os = "linux"))]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;

pub(crate) const STORE: &str = ".sakka-mutations";
pub(crate) const FORMAT: &[u8] = b"sakka-mutations-v1\n";

pub(crate) fn ordinary(path: &Path) -> Result<Option<Metadata>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        !metadata.file_type().is_symlink(),
        "Journal path is a symbolic link"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Journal path is a reparse point"
        );
    }
    ensure!(
        metadata.is_file() || metadata.is_dir(),
        "Journal path is not an ordinary file or directory"
    );
    Ok(Some(metadata))
}

pub(crate) fn private_directory(path: &Path) -> Result<()> {
    if let Some(metadata) = ordinary(path)? {
        return check_private_directory(path, &metadata);
    }
    #[cfg(not(windows))]
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    #[cfg(windows)]
    let created = windows::private_directory(path).map_err(|error| {
        error
            .downcast::<std::io::Error>()
            .unwrap_or_else(std::io::Error::other)
    });
    #[cfg(not(windows))]
    let created = builder.create(path);
    match created {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = ordinary(path)?.ok_or_else(|| {
                anyhow::anyhow!("Journal directory creation raced another object")
            })?;
            check_private_directory(path, &metadata)?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub(crate) fn check_private_directory(path: &Path, metadata: &Metadata) -> Result<()> {
    ensure!(
        metadata.is_dir(),
        "Journal metadata path is not a directory"
    );
    #[cfg(windows)]
    windows::check_private_directory(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = path;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            "Journal directory permissions changed; refusing to expose recovery data"
        );
    }
    Ok(())
}

/// Create only the lock's parent; the caller initializes metadata under its gate.
pub(crate) fn lock_directory(project: &Path) -> Result<PathBuf> {
    let project = project.canonicalize()?;
    ensure!(
        ordinary(&project)?.is_some_and(|m| m.is_dir()),
        "Project is not a directory"
    );
    let root = project.join(STORE);
    private_directory(&root)?;
    Ok(root)
}

/// Open the stable lock without initializing an operation journal.
pub(crate) fn open(project: &Path) -> Result<File> {
    let path = lock_directory(project)?.join("writer.lock");
    ensure!(
        ordinary(&path)?.is_none_or(|m| m.is_file()),
        "Project lock is not an ordinary file"
    );
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?)
}

pub(crate) struct SourceLease {
    _file: File,
}

#[cfg(unix)]
impl Drop for SourceLease {
    fn drop(&mut self) {
        // A child can retain this open file description between fork and exec.
        // Unlock explicitly so its descriptor cannot extend the source lease.
        let _ = fs2::FileExt::unlock(&self._file);
    }
}

#[cfg(all(test, target_os = "linux"))]
impl SourceLease {
    pub(crate) fn try_clone_file(&self) -> std::io::Result<File> {
        self._file.try_clone()
    }
}

/// Source-only CLI work refuses recovery instead of guessing a SQL outcome.
pub(crate) fn source(project: &Path) -> Result<SourceLease> {
    let project = project.canonicalize()?;
    let file = open(&project)?;
    fs2::FileExt::try_lock_exclusive(&file)
        .context("A project write or recovery is active. Retry when it finishes.")?;
    let lease = SourceLease { _file: file };
    let root = project.join(STORE);
    let operations = root.join("operations");
    let has_operations = if let Some(metadata) = ordinary(&operations)? {
        ensure!(
            metadata.is_dir(),
            "Invalid recovery metadata. Start the server to recover the project."
        );
        ensure!(
            fs::read_dir(&operations)?.next().is_none(),
            "Filesystem recovery is pending. Start the server to recover the project."
        );
        true
    } else {
        false
    };
    let format = root.join("format");
    let bytes = if let Some(metadata) = ordinary(&format)? {
        ensure!(
            metadata.is_file() && metadata.len() <= FORMAT.len() as u64,
            "Invalid recovery format"
        );
        Some(fs::read(format)?)
    } else {
        None
    };
    ensure!(
        bytes.as_ref().is_none_or(|bytes| FORMAT.starts_with(bytes))
            && (!has_operations || bytes.as_deref() == Some(FORMAT)),
        "Invalid recovery metadata. Start the server to recover the project."
    );
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        ensure!(
            matches!(
                entry.file_name().to_str(),
                Some("writer.lock" | "format" | "operations")
            ),
            "Unrecognized recovery metadata. Start the server to recover the project."
        );
    }
    Ok(lease)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn source_releases_lock_with_inherited_descriptor_open() {
        let project = tempfile::tempdir().unwrap();
        let writer = source(project.path()).unwrap();
        let inherited = writer.try_clone_file().unwrap();

        let Err(competing_writer) = source(project.path()) else {
            panic!("writer holds lock");
        };
        assert_eq!(
            competing_writer
                .downcast_ref::<std::io::Error>()
                .unwrap()
                .kind(),
            std::io::ErrorKind::WouldBlock
        );

        drop(writer);
        let _next_writer = source(project.path()).expect("dropped writer released lock");
        drop(inherited);
    }
}
