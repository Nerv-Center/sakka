//! Stable project locking shared by runtime writers and synchronous CLI work.
//! Locks coordinate source access; they neither authorize actors nor settle SQL.

use anyhow::{Context, Result, ensure};
use std::fs::{self, File, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(all(feature = "serve", target_os = "linux"))]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;

pub(crate) mod permissions;

pub(crate) const STORE: &str = sakka_content::private_file::STORE;
const WRITER_LOCK: &str = sakka_content::private_file::WRITER_LOCK;
pub(crate) const MEDIA_LOCKS: &str = ".sakka-media-locks";
pub(crate) const FORMAT: &[u8] = b"sakka-mutations-v1\n";
/// How often a process waiting for another process's project lock tries it again.
pub(crate) const LOCK_POLL: Duration = Duration::from_millis(25);
/// How long a CLI command waits for a server's project write to end.
const SOURCE_LOCK_WAIT: Duration = Duration::from_secs(10);

/// Which accounts can open a file that takes the place of another.
#[cfg(feature = "serve")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    /// Those that could open the old file or, without one, those that can open
    /// any new file in the folder.
    Kept,
    /// Its owner. On Windows the same as [`Access::Kept`].
    OwnerOnly,
}

pub(crate) fn ordinary(path: &Path) -> Result<Option<Metadata>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        !metadata.file_type().is_symlink(),
        "{} is a symbolic link",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "{} is a reparse point",
            path.display()
        );
    }
    ensure!(
        metadata.is_file() || metadata.is_dir(),
        "{} is not an ordinary file or directory",
        path.display()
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
    let created = windows::private_directory(path).map_err(io_error);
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

#[cfg(windows)]
fn io_error(error: anyhow::Error) -> std::io::Error {
    error
        .downcast::<std::io::Error>()
        .unwrap_or_else(std::io::Error::other)
}

/// Creates a new file that other users of the machine cannot open, also in a
/// folder they can. A file system without permissions ignores that.
#[cfg(feature = "serve")]
pub(crate) fn private_file(path: &Path) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        windows::private_file(path).map_err(io_error)
    }
    #[cfg(not(windows))]
    {
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)
    }
}

pub(crate) fn check_private_directory(path: &Path, metadata: &Metadata) -> Result<()> {
    ensure!(metadata.is_dir(), "{} is not a directory", path.display());
    ensure!(
        is_private(path, metadata)?,
        "The permissions of {} changed. Stop Sakka and start it again.",
        path.display()
    );
    Ok(())
}

/// Whether only the account that created the folder can open it.
fn is_private(path: &Path, metadata: &Metadata) -> Result<bool> {
    #[cfg(windows)]
    {
        let _ = metadata;
        windows::is_private(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = path;
        Ok(metadata.permissions().mode() & 0o077 == 0)
    }
}

/// Closes a file or folder to other accounts. What is in a folder keeps its permissions.
fn make_private(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        windows::make_private(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let found = ordinary(path)?.context("it is missing")?;
        let file = File::open(path)?;
        let opened = file.metadata()?;
        ensure!(
            (found.dev(), found.ino()) == (opened.dev(), opened.ino()),
            "it was replaced"
        );
        file.set_permissions(fs::Permissions::from_mode(opened.mode() & 0o7700))?;
        Ok(())
    }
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
    lock_file(&lock_directory(project)?.join(WRITER_LOCK))
}

/// Opens the lock file at `path`, and makes it if there is none. Never remove a
/// lock file: a process that has it open would lock another file than the next.
pub(crate) fn lock_file(path: &Path) -> Result<File> {
    ensure!(
        ordinary(path)?.is_none_or(|m| m.is_file()),
        "{} is not an ordinary file",
        path.display()
    );
    sakka_content::private_file::open(path)
        .with_context(|| format!("Failed to open {}", path.display()))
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

fn source_within(project: &Path, wait: Duration) -> Result<SourceLease> {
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

/// Source-only CLI work refuses recovery instead of guessing a SQL outcome.
/// Waits up to 10 seconds for a server's project write to end.
pub(crate) fn source(project: &Path) -> Result<SourceLease> {
    permissions::restore(project)?;
    source_within(project, SOURCE_LOCK_WAIT)
}

#[cfg(test)]
mod tests;
