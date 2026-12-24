//! Stable project locking shared by runtime writers and synchronous CLI work.
//! Locks coordinate source access; they neither authorize actors nor settle SQL.

use anyhow::{Context, Result, ensure};
use std::fs::{self, File, Metadata, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(all(feature = "serve", target_os = "linux"))]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;

pub(crate) const STORE: &str = ".sakka-mutations";
pub(crate) const FORMAT: &[u8] = b"sakka-mutations-v1\n";
/// How often a process waiting for another process's project lock tries it again.
pub(crate) const LOCK_POLL: Duration = Duration::from_millis(25);
/// How long a CLI command waits for a server's project write to end.
const SOURCE_LOCK_WAIT: Duration = Duration::from_secs(10);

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

fn check_private_directory(path: &Path, metadata: &Metadata) -> Result<()> {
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

fn source_within(project: &Path, wait: Duration) -> Result<File> {
    let project = project.canonicalize()?;
    let file = open(&project)?;
    let started = Instant::now();
    loop {
        match fs2::FileExt::try_lock_exclusive(&file) {
            Ok(()) => break,
            Err(error)
                if error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
                    && started.elapsed() < wait =>
            {
                std::thread::sleep(LOCK_POLL);
            }
            Err(error) => {
                return Err(error)
                    .context("A project write or recovery is active. Retry when it finishes.");
            }
        }
    }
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
    Ok(file)
}

/// Source-only CLI work refuses recovery instead of guessing a SQL outcome.
/// Waits up to 10 seconds for a server's project write to end.
pub(crate) fn source(project: &Path) -> Result<File> {
    source_within(project, SOURCE_LOCK_WAIT)
}

#[cfg(test)]
mod tests;
